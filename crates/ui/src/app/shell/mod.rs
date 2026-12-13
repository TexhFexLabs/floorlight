//! The platform-neutral shell around [`AppState`]: egui composition, the editor, the
//! touch lock, imports, saves and the frame scheduling (P3.3.1).
//!
//! A frame is requested only when
//! - server messages changed something visible,
//! - a gesture moved the camera,
//! - the previous frame is still animating (inertia), or
//! - the window was resized, exposed or its surface had to be recovered.
//!
//! Otherwise the host sleeps until [`Shell::next_wake_ms`] (or forever), so idle means
//! zero frames. The clock is injected: every entry point takes `now_ms`, the
//! milliseconds since the host started. Nothing here reads the OS clock.

mod screensaver;
mod underlay;

use core::time::Duration;

use floorlight_core::{ClientEnd, FrameStats};
use floorlight_house::import::Import;
use floorlight_house::{GeometryCache, House, HouseGeometry};
use floorlight_protocol::{ClientMsg, ConnectionState, PROTOCOL_VERSION, SaveOutcome};
use floorlight_render::{GpuContext, Palette, Renderer, fit_surface, object_instances};
use glam::Vec2;

use super::host::{DevicePrefs, Host, SetPinError};
use super::page::{NavTarget, Page};
use super::state::{
    AcquireAction, AcquireStatus, AppState, SurfaceAction, acquire_action, next_wake_ms,
    surface_action,
};
use super::touch_lock::{TouchLock, Unlock};
use super::touch_ui::TouchRequest;
use crate::editor::tools::Tool;
use crate::editor::{Editor, EditorScope, EditorView};
use crate::overlay::{
    OVERLAY_MAX_DIST_M, OverlayCtx, OverlayId, OverlayMemory, OverlaySet, OverlayView,
    draw_overlays,
};
use crate::{
    DebugHud, Gesture, GestureRecognizer, I18n, PanelLayout, PanelOutput, PanelTarget, PointerEvent,
};

mod editing;
mod frame;
mod input;
mod nav;
mod settings;
mod ui_pass;

use ui_pass::*;

/// The house the shell shows, already turned into geometry.
pub struct Scene {
    pub house: House,
    pub geometry: HouseGeometry,
    /// The core host's revision of `house` (0: not known yet).
    pub rev: u64,
}

/// The GPU side: surface, 3D renderer and the egui renderer.
struct Gfx {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: GpuContext,
    renderer: Renderer,
    egui: egui_wgpu::Renderer,
    /// Registered egui texture for the blurred backdrop (`None` below quality High, P8.2.2).
    backdrop: Option<egui::TextureId>,
    backdrop_rev: u64,
    /// This frame's glass rects and the regions the blur covers (reused, preview 5).
    glass: Vec<egui::Rect>,
    blur_regions: floorlight_render::BlurRegions,
}

/// What the 2D layer shows; owned by the shell, read by the egui pass.
pub struct UiState {
    pub i18n: I18n,
    /// The safe-area insets (the web client on a phone, D23).
    pub insets: Insets,
    /// The floors and rooms this device hides (P10.6.3), resolved for the current house.
    pub hidden: crate::hidden::Hidden,
    /// The house without what [`UiState::hidden`] hides (`None`: nothing is hidden): what
    /// the 3D view, overlays and the object list show.
    pub shown_house: Option<floorlight_house::House>,
    /// Active top-level page (P8.3.1, D9).
    pub page: Page,
    /// Page navigation requested by the rail, header, or tab bar this frame.
    pub page_request: Option<Page>,
    /// The back stack (ADR 0061); [`UiState::set_page`] keeps it in step with `page`.
    pub router: crate::app::router::Router,
    /// Target page waiting for the user's answer on unsaved editor changes (P8.3.1).
    pub leave_editor_prompt: Option<Page>,
    /// Where the user wants to go while a settings form has unsaved changes: the
    /// save-or-discard question is open (P8.6.3, P10.5.1).
    pub leave_prompt: Option<LeaveTarget>,
    /// What the user answered in the save-or-discard question this frame.
    pub leave_action: Option<LeaveAction>,
    /// An admin asked this device to identify itself (P10.5.4): its name shows full screen
    /// until this time (ms, the shell's clock).
    pub identify_until: Option<u64>,
    pub identify_name: String,
    /// The save-or-discard question allowed quitting: the host closes the window.
    pub quit_request: bool,
    /// The unsaved-changes state last told to the host (`beforeunload`; P10.5.1).
    unsaved_reported: bool,
    /// What the user chose in the leave-editor prompt this frame.
    pub leave_editor_action: Option<LeaveEditorAction>,
    /// Whether the rail's theme switcher popover is open.
    pub theme_popover_open: bool,
    /// The connection dot's popover (P8.12.3).
    pub conn_popover_open: bool,
    /// Theme name picked from the rail popover this frame (applied live).
    pub theme_pick_request: Option<String>,
    /// Whether the header's house picker popover is open.
    pub house_popover_open: bool,
    /// Active theme's display name (for highlighting in the theme popover).
    pub active_theme_name: Option<String>,
    /// Cached built-in palettes for theme swatches and instant local preview.
    pub builtin_palettes: Vec<floorlight_protocol::theme::ThemePalette>,
    /// Custom device name from device settings (for the header identity block, P8.3.3).
    pub device_name_setting: Option<String>,
    /// Window-system chrome inside the content area (the macOS traffic lights, P8.12.2).
    pub window_chrome: crate::app::host::ChromeInsets,
    /// Last frame's header widgets (the window drag area, P8.12.2).
    header_out: crate::ds::nav::HeaderOut,
    /// Last frame's rail/tab-bar item rects (popover anchoring and tests).
    nav_rects: Vec<(NavTarget, egui::Rect)>,
    /// Last frame's navigation rail rect (`None` on Phone).
    pub rail_rect: Option<egui::Rect>,
    /// Last frame's phone bottom tab-bar rect (`Some` on Phone only).
    pub tab_bar_rect: Option<egui::Rect>,
    /// Last frame's header bar rect.
    pub header_rect: Option<egui::Rect>,
    /// Last frame's theme popover row rects (tests).
    theme_popover_rects: Vec<(String, egui::Rect)>,
    /// The open detail panel, if any.
    pub panel: Option<crate::DetailPanel>,
    /// The open room sheet (1.3 room control); the detail panel wins when both are set.
    pub room: Option<crate::features::room_view::RoomSheet>,
    /// Camera snapshots and when to ask for the next one (1.3).
    pub cameras: crate::features::camera::CameraFeed,
    /// The camera whose panel is open now (1.3).
    pub open_camera: Option<floorlight_protocol::EntityRef>,
    /// The 1.3 dynamic scene layer: camera fields of view, people, badges.
    pub layer: crate::features::layer::FeatureLayer,
    /// The floating info card at the top right of the 3D stage (P8.4.4).
    pub info_card: Option<crate::info_card::InfoTarget>,
    /// Where the info card was drawn last frame.
    pub info_card_rect: Option<egui::Rect>,
    /// Where the detail panel was drawn last frame (P8.4.1).
    pub panel_rect: Option<egui::Rect>,
    /// How the camera maps its view into the free stage (design §5.2, preview 6).
    pub stage: [f32; 3],
    /// The panel's next button last frame (tests).
    pub panel_next_rect: Option<egui::Rect>,
    /// "Disconnected" hint at this logical position, until this time (ms).
    pub blocked_hint: Option<(Vec2, u64)>,
    /// A tap that asks first (locks, garage doors; P7.1.1, P7.1.3): the prompt is open.
    pub confirm: Option<floorlight_house::ObjectId>,
    /// The prompt was confirmed this frame.
    pub confirm_done: Option<floorlight_house::ObjectId>,
    /// A trigger bar button was clicked this frame (P7.1.4).
    pub trigger_request: Option<floorlight_protocol::EntityRef>,
    /// A floor chosen in the switcher this frame (`Some(None)` = all floors).
    pub floor_request: Option<Option<usize>>,
    /// Offer the PIN-protected touch editor (`--touch-editor`; native only).
    pub touch_editor: bool,
    /// The PIN pad is open with these digits.
    pub pin_entry: Option<String>,
    /// The PIN setup dialog is open with this text.
    pub pin_setup: Option<String>,
    /// What the touch widgets asked for this frame.
    pub touch_request: Option<TouchRequest>,
    /// A short message (Fluent key) shown until the given time (ms).
    pub notice: Option<(&'static str, u64)>,
    /// The viewer's cutaway toggle.
    pub wall_mode: floorlight_render::views::WallMode,
    /// The viewer's exploded view toggle.
    pub exploded: bool,
    /// A saved view picked in the viewer this frame.
    pub view_choice: Option<usize>,
    /// The layers menu switched the media pill on or off (owner E7).
    pub media_show_request: Option<bool>,
    /// Back was pressed while an untracked layer was open: the next egui pass gets an
    /// Esc, so that layer closes itself (ADR 0061).
    pub inject_escape: bool,
    /// The heatmap menu changed [`DevicePrefs::heat_extra`](crate::app::DevicePrefs).
    pub heat_extra_changed: bool,
    /// Kiosk mode: no full editor; an imported house is saved at once.
    pub kiosk: bool,
    /// Open the editor at start (the house was just imported and is not saved yet).
    pub start_in_editor: bool,
    /// "Import …" was clicked this frame.
    pub import_request: bool,
    /// A short message with text, shown until the given time (ms).
    pub notice_text: Option<(String, u64)>,
    /// The open toasts (design system v2): every notice ends up here.
    pub toasts: crate::ds::surfaces::Toasts,
    /// The "save view" prompt: name and whether it becomes the floor's home view.
    pub view_save: Option<(String, bool)>,
    /// The prompt was confirmed this frame.
    pub view_save_done: Option<(String, bool)>,
    /// This device may manage the hub: the editor offers the devices and settings panels.
    pub hub: bool,
    pub devices: crate::panels::devices::DevicesPanel,
    /// What the devices panel asked for this frame.
    pub devices_action: Option<crate::panels::devices::DevicesAction>,
    pub hub_settings: crate::panels::hub_settings::HubSettingsPanel,
    pub hub_settings_action: Option<crate::panels::hub_settings::HubSettingsAction>,
    /// Server dashboards page (P4.4.3).
    pub dashboard: crate::dashboard::DashboardPage,
    pub dashboard_setup: crate::dashboard::setup::DashboardSetup,
    pub dashboard_setup_action: Option<crate::dashboard::setup::DashboardSetupAction>,
    pub hud: DebugHud,
    /// `--gallery` / `?gallery=1` (P8.1.9): the component gallery replaces the UI.
    pub gallery: Option<crate::ds::gallery::Gallery>,
    /// Places the screen furniture (phase 6 plan, Task 5.F.1).
    pub chrome: crate::chrome::Chrome,
    /// 3D view chrome state (title block, tool column, layers popover, bottom bar; P8.3.2).
    pub scene_chrome: crate::scene_chrome::SceneChromeState,
    /// The editor shell's last-frame rects (P8.7.1).
    pub editor_chrome: crate::editor::chrome::EditorChromeState,
    /// Undo (`false`) or redo (`true`) asked for by the editor's context bar.
    pub editor_undo: Option<bool>,
    /// Save asked for by the editor's context bar.
    pub editor_save: bool,
    /// Camera action requested by the 3D tool column this frame (P8.3.2).
    pub camera_action: Option<crate::scene_chrome::CameraAction>,
    /// The settings window (P6.1.1).
    pub settings: crate::panels::settings::SettingsPanel,
    /// What the settings window asked for this frame.
    pub settings_action: Option<crate::panels::settings::SettingsAction>,
    /// Open the settings on this tab after the frame.
    pub settings_request: Option<crate::panels::settings::Tab>,
    /// What the host said about this process (first frame on).
    pub process: crate::app::settings::ProcessInfo,
    /// The kiosk's software dimming (P6.3.2): a black overlay of this opacity; 0: none.
    pub dim_alpha: f32,
    /// The on-screen keyboard (P6.3.1).
    pub osk: crate::osk::Osk,
    /// This device's keyboard preference (from its settings).
    pub osk_mode: crate::app::settings::OskMode,
    /// The media pill at the bottom of the stage (P8.11.1).
    pub media_bar: crate::media_bar::MediaBar,
    /// The quick access pill (P8.11.2).
    pub quick_bar: crate::quick_bar::QuickBar,
    /// The last pointer input was a touch (D9).
    pub last_touch: bool,
    /// The host draws its own setup screen (the iOS app's first run, ADR 0071): no
    /// welcome card and no connection banner under it.
    pub host_setup: bool,
    /// The object list on the left (P5.F.5).
    pub objects: crate::lists::ObjectList,
    /// What the object list asked for this frame.
    pub list_action: Option<crate::lists::ListAction>,
    /// The bell's list and the alerts hidden on this device (P8.5.2).
    pub alerts: crate::alerts_ui::AlertsUi,
    /// Where the bell was drawn last frame.
    pub bell_rect: Option<egui::Rect>,
    /// A clicked alert, handled after the frame.
    pub alert_action: Option<crate::alerts_ui::AlertAction>,
    /// The command palette (P8.5.3), its index and the result the user ran.
    pub palette: crate::ds::nav::palette::PaletteState,
    pub search: crate::search::SearchIndex,
    pub palette_pick: Option<crate::search::Target>,
    /// The root UI's rect left free by panels in the last frame (the 3D view's part).
    pub egui_free_rect: Option<egui::Rect>,
    pub stats: FrameStats,
    /// Frames per window of the HUD's numbers (`None`: since the start). The web
    /// client's `?stats=1` uses 300 (P3.3.4).
    pub stats_window: Option<u64>,
    /// The last full window.
    pub stats_prev: FrameStats,
}

/// User choice in the unsaved-editor-changes prompt (P8.3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaveEditorAction {
    SaveAndLeave(Page),
    DiscardAndLeave(Page),
}

/// How long an identified device shows its name (design §4.5).
pub const IDENTIFY_MS: u64 = 5_000;

/// Where leaving a dirty settings form goes (P10.5.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaveTarget {
    /// Another page or settings tab.
    Page(Page),
    /// The window closes.
    Quit,
}

/// The answer to the save-or-discard question (P10.5.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaveAction {
    Save,
    Discard,
    Cancel,
}

impl UiState {
    /// Moves to `page` and records it in the back stack (ADR 0061).
    pub fn set_page(&mut self, page: Page) {
        self.page = page;
        self.router.push(page);
    }

    /// Whether a modal dialog is open (it owns Esc and back until it closes).
    pub fn modal_open(&self) -> bool {
        self.leave_prompt.is_some()
            || self.leave_editor_prompt.is_some()
            || self.confirm.is_some()
            || self.pin_entry.is_some()
            || self.pin_setup.is_some()
            || self.view_save.is_some()
            || self.dashboard.open_tile.is_some()
    }

    /// Whether a popover or menu is open.
    pub fn popover_open(&self) -> bool {
        self.theme_popover_open || self.conn_popover_open || self.house_popover_open
    }

    /// Closes every popover and menu; `true` if one was open.
    pub fn close_popovers(&mut self) -> bool {
        let open = self.popover_open();
        self.theme_popover_open = false;
        self.conn_popover_open = false;
        self.house_popover_open = false;
        open
    }

    pub fn new(i18n: I18n) -> Self {
        Self {
            i18n,
            page: Page::Scene3d,
            page_request: None,
            router: crate::app::router::Router::default(),
            leave_editor_prompt: None,
            leave_prompt: None,
            leave_action: None,
            identify_until: None,
            identify_name: String::new(),
            quit_request: false,
            unsaved_reported: false,
            leave_editor_action: None,
            theme_popover_open: false,
            conn_popover_open: false,
            theme_pick_request: None,
            house_popover_open: false,
            active_theme_name: Some("Obsidian".into()),
            builtin_palettes: crate::ds::gallery::builtin_palettes(),
            device_name_setting: None,
            window_chrome: crate::app::host::ChromeInsets::default(),
            header_out: crate::ds::nav::HeaderOut::default(),
            nav_rects: Vec::new(),
            rail_rect: None,
            tab_bar_rect: None,
            header_rect: None,
            theme_popover_rects: Vec::new(),
            panel: None,
            room: None,
            cameras: Default::default(),
            open_camera: None,
            layer: Default::default(),
            info_card: None,
            info_card_rect: None,
            panel_rect: None,
            stage: [0.0, 0.0, 1.0],
            panel_next_rect: None,
            blocked_hint: None,
            confirm: None,
            confirm_done: None,
            trigger_request: None,
            floor_request: None,
            touch_editor: false,
            pin_entry: None,
            pin_setup: None,
            touch_request: None,
            notice: None,
            wall_mode: floorlight_render::views::WallMode::Auto,
            exploded: false,
            view_choice: None,
            media_show_request: None,
            inject_escape: false,
            heat_extra_changed: false,
            kiosk: false,
            start_in_editor: false,
            import_request: false,
            hub: false,
            devices: Default::default(),
            devices_action: None,
            hub_settings: Default::default(),
            hub_settings_action: None,
            dashboard: crate::dashboard::DashboardPage::new(),
            dashboard_setup: Default::default(),
            dashboard_setup_action: None,
            notice_text: None,
            toasts: crate::ds::surfaces::Toasts::default(),
            view_save: None,
            view_save_done: None,
            hud: DebugHud::default(),
            gallery: None,
            chrome: crate::chrome::Chrome::default(),
            scene_chrome: crate::scene_chrome::SceneChromeState::default(),
            insets: Insets::default(),
            hidden: crate::hidden::Hidden::default(),
            shown_house: None,
            editor_chrome: Default::default(),
            editor_undo: None,
            editor_save: false,
            camera_action: None,
            objects: crate::lists::ObjectList::default(),
            dim_alpha: 0.0,
            osk: Default::default(),
            osk_mode: Default::default(),
            media_bar: Default::default(),
            quick_bar: Default::default(),
            last_touch: false,
            host_setup: false,
            settings: Default::default(),
            settings_action: None,
            settings_request: None,
            process: Default::default(),
            list_action: None,
            alerts: Default::default(),
            bell_rect: None,
            alert_action: None,
            palette: Default::default(),
            search: Default::default(),
            palette_pick: None,
            egui_free_rect: None,
            stats: FrameStats::new(),
            stats_window: None,
            stats_prev: FrameStats::new(),
        }
    }

    /// Records one frame time; with a window, a full window moves to `stats_prev`. No
    /// allocation (the histogram is a fixed array).
    pub fn record_frame_ms(&mut self, ms: f32) {
        if let Some(n) = self.stats_window
            && self.stats.count() >= n
        {
            self.stats_prev.clone_from(&self.stats);
            self.stats.reset();
        }
        self.stats.record_ms(ms);
    }

    /// What the HUD shows: the last full window, if there is one.
    pub fn shown_stats(&self) -> &FrameStats {
        let filling = self
            .stats_window
            .is_some_and(|n| self.stats.count() < n && self.stats_prev.count() > 0);
        if filling {
            &self.stats_prev
        } else {
            &self.stats
        }
    }

    /// Screen rect of a rail or phone tab-bar item from the last UI pass (tests & popovers).
    pub fn nav_rect(&self, target: NavTarget) -> Option<egui::Rect> {
        self.nav_rects
            .iter()
            .find(|(t, _)| *t == target)
            .map(|(_, r)| *r)
    }

    /// Screen rect of a theme row inside the rail theme popover from the last UI pass (tests).
    pub fn theme_popover_rect(&self, name: &str) -> Option<egui::Rect> {
        self.theme_popover_rects
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, r)| *r)
    }
}

/// A key press, independent of the windowing library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key<'a> {
    /// Text the key produced (`"e"`, `"Z"`, `"5"`).
    Char(&'a str),
    F3,
    Escape,
    Backspace,
    Enter,
    Tab,
    Other,
}

/// The modifier keys held down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// Cmd on macOS, the Windows key elsewhere.
    pub logo: bool,
}

/// How long the "disconnected" hint stays after a blocked tap.
const BLOCKED_HINT_MS: u64 = 2_000;
/// One frame of a spinning fan: 30 FPS keeps the blades smooth at half the cost of 60
/// (P7.1.2, phase 7 plan D2).
pub const SPIN_FRAME_MS: u64 = 33;
/// egui never repaints by itself more often than this while idle (a tooltip fade, say).
const MAX_EGUI_REPAINT_DELAY: Duration = Duration::from_secs(5);

pub struct Shell {
    pub state: AppState,
    /// The page the host last heard of ([`Host::page_changed`]).
    synced_page: Option<Page>,
    /// A deep link waiting until the house is there (ADR 0061).
    pending_link: Option<floorlight_core::deeplink::DeepLink>,
    client: ClientEnd,
    pub scene: Scene,
    gfx: Option<Gfx>,
    egui_ctx: egui::Context,
    gestures: GestureRecognizer,
    gesture_buf: Vec<Gesture>,
    /// Logical cursor position (mouse).
    cursor: Vec2,
    scale: f64,
    /// Physical window size (the surface may be smaller, see `fit_surface`).
    window_size: (u32, u32),
    /// Minimised: no surface work until a non-zero resize.
    suspended: bool,
    /// The last frame asked for another one (inertia).
    animating: bool,
    last_frame_ms: Option<u64>,
    surface_retries: u32,
    /// The quality preference the renderer was set up for (P5.3.2); `None`: apply again.
    quality_pref: Option<floorlight_render::Quality>,
    /// Auto quality's watcher (only while the preference is Auto).
    auto_quality: Option<super::quality::AutoQuality>,
    /// The dynamic resolution below Low (ADR 0065), applied with the next quality step.
    quality_resolution: f32,
    /// The level and display scale the renderer's quality was last set for: a new
    /// display scale sets it again (the DPR cap of Mobile and Low depends on it).
    quality_applied: Option<(floorlight_render::Quality, f32)>,
    /// An Auto step to store in the device prefs on the next frame (ADR 0065).
    auto_save: Option<super::quality::AutoStep>,
    /// A step down to apply in the next frame.
    quality_step: Option<floorlight_render::Quality>,
    /// Instance updates of the current frame, reused.
    changes: Vec<(u32, floorlight_render::BlockInstance)>,
    /// Slot texture updates of the current frame (cutaway, floor views), reused.
    slot_changes: Vec<(u32, floorlight_render::slots::SlotState)>,
    pub ui: UiState,
    /// egui asked for a repaint at this time (ms; animations, tooltips).
    egui_repaint_at: Option<u64>,
    /// A visible fan spins: the next spin frame (P7.1.2, 30 FPS).
    spin_wake_at: Option<u64>,
    /// The demo site's idle turn or tour (ADR 0053); `None` everywhere else.
    showcase: Option<crate::showcase::Showcase>,
    showcase_wake_at: Option<u64>,
    /// The kiosk screensaver orbit (1.3): (its idle seconds, its clock) and its next step.
    saver: Option<(u32, crate::features::screensaver::Screensaver)>,
    saver_wake_at: Option<u64>,
    /// Radar markers and occupied rooms (P7.3.1, P7.3.2).
    presence: crate::presence::Presence,
    /// The open editor (desktop: `E`), if any.
    editor: Option<Editor>,
    /// Per-floor geometry; edits rebuild only the floors they touch.
    geometry: GeometryCache,
    modifiers: Modifiers,
    touch_lock: TouchLock,
    /// A save that waits for the one in flight (an import right after saving edits).
    save_queue: Option<Box<str>>,
    /// A frame is wanted; the host is asked once per entry point.
    redraw: bool,
    route: PointerRoute,
    /// Bound sensor objects and the value kind last seen (P5.F.3).
    climate_kinds: Vec<(
        floorlight_protocol::EntityRef,
        Option<crate::overlay::format::ValueKind>,
    )>,
    /// Kiosk idle and night timers (P6.3.2); created on the first input or timer.
    idle: Option<crate::kiosk::IdleMachine>,
    idle_effects: Vec<crate::kiosk::KioskEffect>,
    /// The rest of a press that only woke the screen is dropped.
    swallow_press: bool,
    /// The power changed: one frame must show it even while the screen is off.
    power_frame: bool,
    /// The device's start view (its settings), for the kiosk's return home.
    default_view: Option<String>,
    /// The device's location room (P10.6.1): beats the start view.
    location_room: Option<String>,
    /// The floor and room ids the device hides (P10.6.3), as stored.
    hidden_ids: (Vec<String>, Vec<String>),
    /// The filter was last resolved with the editor open (which shows everything).
    hidden_in_editor: bool,
    /// The camera went to this device's home once (at start, when the house is known).
    start_view_done: bool,
    /// The user pressed or scrolled once (a late profile then keeps the camera).
    user_input: bool,
    /// The device's UI size as an egui zoom factor (P10.6.2); logical px are divided by
    /// it, so egui, gestures and overlays share one coordinate space.
    ui_zoom: f32,
    /// Safe-area and window-chrome insets as the host reported them (logical px).
    raw_insets: Insets,
    raw_chrome: crate::app::host::ChromeInsets,
    /// A picked bundle waiting for "Apply" (P6.1.2).
    pending_bundle: Option<Vec<u8>>,
    /// The object whose panel asked for history last (P5.F.2).
    history_panel: Option<floorlight_house::ObjectId>,
    /// The info card whose history was last requested (P8.4.4).
    history_card: Option<crate::info_card::InfoTarget>,
    palette: Palette,
    /// The house's overlays (P4.1.1), rebuilt with the scene.
    overlays: OverlaySet,
    overlay_memory: OverlayMemory,
    /// Commands from controls on overlays, sent after the frame.
    overlay_cmds: Vec<floorlight_protocol::Command>,
    /// This device's viewer preferences; read from the host on the first frame.
    prefs: Option<DevicePrefs>,
    /// `replica.profile_rev()` and `replica.profile_conflicts()` last handled (phase 10).
    profile_seen: u32,
    conflicts_seen: u32,
    /// A profile edit was sent and the hub has not answered yet: the next edits wait in
    /// `pending_profile` and go out on top of its answer (review M1).
    profile_in_flight: bool,
    /// Settings saved while the hub was away; sent with the next profile (ADR 0054).
    pending_profile: Option<(
        crate::app::settings::DeviceSettings,
        Option<crate::app::profile::FieldEdits>,
    )>,
    /// The heatmap (P4.1.4) and whether the house changed under it.
    heat: crate::heat::HeatState,
    /// The heatmap of an extra source (power, sensor kinds; ADR 0067), while one is picked.
    source_heat: crate::features::heat_sources::SourceHeat,
    /// The extra sources the heatmap menu offers, refreshed with the house and sensors.
    heat_entries: Vec<crate::features::heat_sources::SourceEntry>,
    heat_stale: bool,
    /// Media artwork textures (P4.2.1).
    artwork: crate::overlay::artwork::ArtworkCache,
    /// Floor-plan underlay textures and the upload in flight (1.3).
    underlays: crate::features::underlay::UnderlayCache,
    underlay_upload: crate::features::underlay::UnderlayUpload,
    /// `replica.dashboards_rev()` when `overlays` were last built (P4.4.4).
    overlays_dash_rev: u32,
    /// The cached 3D scene texture needs a fresh render (P8.2.1).
    scene_dirty: bool,
    /// The camera uniform last rendered into the scene cache (P8.2.1).
    last_camera: Option<floorlight_render::CameraUniform>,
    /// The desaturation value last rendered into the scene cache (P8.2.1).
    last_desaturation: f32,
    /// Scene render counter when running without a GPU (tests, P8.2.1).
    scene_renders_no_gfx: u64,
    /// Whether the most recent frame rendered the 3D scene (tests, P8.2.1).
    last_frame_rendered_scene: bool,
    /// When the first frame was drawn; guards the lost-device recovery (Q-RENDER-1).
    first_frame_ms: Option<u64>,
    /// The lost-device recovery was asked for once already.
    gpu_recovery_asked: bool,
}

/// How long the first frame must lie back before a lost GPU device is recovered.
const GPU_RECOVERY_AFTER_MS: u64 = 10_000;

/// Whether a lost GPU device should be recovered now: only after a stable start, so a
/// device that is lost on every start does not reload or restart in a loop.
fn gpu_recovery_due(first_frame_ms: Option<u64>, now_ms: u64) -> bool {
    first_frame_ms.is_some_and(|t| now_ms.saturating_sub(t) >= GPU_RECOVERY_AFTER_MS)
}

impl Shell {
    /// A shell without graphics yet ([`Shell::attach_gfx`] once the window exists). It
    /// greets the core host at once.
    pub fn new(state: AppState, client: ClientEnd, scene: Scene, ui: UiState) -> Self {
        let egui_ctx = egui::Context::default();
        // the UI size is a device setting (P10.6.2); Cmd/Ctrl +/- must not drift from it
        egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        crate::ds::apply(
            &egui_ctx,
            &crate::ds::Tokens::fallback(),
            egui::Visuals::dark(),
        );
        let mut shell = Self {
            state,
            synced_page: None,
            pending_link: None,
            client,
            scene,
            gfx: None,
            egui_ctx,
            gestures: GestureRecognizer::new(),
            gesture_buf: Vec::with_capacity(8),
            cursor: Vec2::ZERO,
            scale: 1.0,
            window_size: (0, 0),
            suspended: false,
            animating: false,
            last_frame_ms: None,
            quality_pref: None,
            auto_quality: None,
            quality_resolution: 1.0,
            quality_applied: None,
            auto_save: None,
            quality_step: None,
            surface_retries: 0,
            changes: Vec::with_capacity(64),
            slot_changes: Vec::with_capacity(256),
            ui,
            egui_repaint_at: None,
            spin_wake_at: None,
            showcase: None,
            showcase_wake_at: None,
            saver: None,
            saver_wake_at: None,
            presence: crate::presence::Presence::default(),
            editor: None,
            geometry: GeometryCache::new(),
            modifiers: Modifiers::default(),
            touch_lock: TouchLock::default(),
            save_queue: None,
            redraw: false,
            route: PointerRoute::default(),
            history_panel: None,
            history_card: None,
            pending_bundle: None,
            idle: None,
            idle_effects: Vec::new(),
            swallow_press: false,
            power_frame: false,
            default_view: None,
            location_room: None,
            hidden_ids: (Vec::new(), Vec::new()),
            hidden_in_editor: false,
            start_view_done: false,
            user_input: false,
            ui_zoom: 1.0,
            raw_insets: Insets::default(),
            raw_chrome: crate::app::host::ChromeInsets::default(),
            climate_kinds: Vec::new(),
            palette: Palette::blueprint_dark_placeholder(),
            overlays: OverlaySet::default(),
            overlay_memory: OverlayMemory::default(),
            overlay_cmds: Vec::new(),
            prefs: None,
            profile_seen: 0,
            conflicts_seen: 0,
            profile_in_flight: false,
            pending_profile: None,
            heat: crate::heat::HeatState::default(),
            source_heat: crate::features::heat_sources::SourceHeat::default(),
            heat_entries: Vec::new(),
            heat_stale: true,
            artwork: Default::default(),
            underlays: Default::default(),
            underlay_upload: Default::default(),
            overlays_dash_rev: 0,
            scene_dirty: true,
            last_camera: None,
            last_desaturation: -1.0,
            scene_renders_no_gfx: 0,
            first_frame_ms: None,
            gpu_recovery_asked: false,
            last_frame_rendered_scene: false,
        };
        shell.bind_scene();
        if let Err(e) = shell.client.send(ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        }) {
            tracing::warn!(error = %e, "cannot greet the core");
        }
        shell
    }

    /// Where the window system draws into the content area (P8.12.2); the rail head and
    /// the header leave that space free from the next frame on.
    pub fn set_chrome_insets(&mut self, insets: crate::app::host::ChromeInsets) {
        self.raw_chrome = insets;
        let z = self.ui_zoom;
        let scaled = crate::app::host::ChromeInsets {
            traffic_lights: insets.traffic_lights.map(|r| {
                egui::Rect::from_min_max(
                    (r.min.to_vec2() / z).to_pos2(),
                    (r.max.to_vec2() / z).to_pos2(),
                )
            }),
        };
        if self.ui.window_chrome != scaled {
            self.ui.window_chrome = scaled;
            self.ui.header_out = crate::ds::nav::HeaderOut::default();
        }
    }

    /// Whether a press at `p` (logical px) lands on the empty header, so the host should
    /// drag the window (macOS title bar, D38). Always `false` without window chrome.
    pub fn window_drag_at(&self, p: egui::Pos2) -> bool {
        let p = (p.to_vec2() / self.ui_zoom).to_pos2();
        self.ui.window_chrome.traffic_lights.is_some() && self.ui.header_out.drag_at(p)
    }

    /// The egui context (hosts build their input state from it).
    pub fn egui_ctx(&self) -> &egui::Context {
        &self.egui_ctx
    }

    /// Whether graphics are attached.
    pub fn has_gfx(&self) -> bool {
        self.gfx.is_some()
    }

    /// The editor, if it is open.
    pub fn editor(&self) -> Option<&Editor> {
        self.editor.as_ref()
    }

    /// The open editor, mutable (tests, P8.7.1).
    #[doc(hidden)]
    pub fn editor_mut_for_test(&mut self) -> Option<&mut Editor> {
        self.editor.as_mut()
    }

    /// Marks the open editor as having unsaved edits (tests, P8.3.1).
    #[doc(hidden)]
    pub fn mark_editor_dirty_for_test(&mut self) {
        if let Some(e) = &mut self.editor {
            e.dirty = true;
        }
    }

    /// How often the 3D scene was rendered (P8.2.1).
    pub fn scene_renders(&self) -> u64 {
        self.gfx
            .as_ref()
            .map_or(self.scene_renders_no_gfx, |g| g.renderer.scene_renders())
    }

    /// Whether the last frame rendered the 3D scene (rather than reusing the scene cache).
    pub fn last_frame_rendered_scene(&self) -> bool {
        self.last_frame_rendered_scene
    }

    /// The viewport in logical pixels (gestures, the camera and egui work in these); the
    /// UI size divides them too (P10.6.2).
    fn viewport(&self) -> Vec2 {
        Vec2::new(self.window_size.0 as f32, self.window_size.1 as f32) / self.scale() as f32
    }

    fn request_redraw(&mut self) {
        self.redraw = true;
    }

    /// Asks the host for a frame if one is wanted and can be drawn.
    fn flush(&mut self, host: &mut dyn Host) {
        if self.synced_page != Some(self.ui.page) {
            self.synced_page = Some(self.ui.page);
            host.page_changed(crate::app::router::page_query(self.ui.page));
        }
        // a dark kiosk screen draws nothing for live updates; the wake draws the current
        // state in its first frame (P6.3.2)
        let off = self
            .idle
            .as_ref()
            .is_some_and(|m| m.power() == crate::kiosk::Power::Off);
        if off && !std::mem::take(&mut self.power_frame) {
            return;
        }
        if std::mem::take(&mut self.redraw) && !self.suspended {
            host.request_redraw();
        }
    }

    /// Sends the camera to this device's home (P10.6.1): its location room on that
    /// room's floor, else its default view, else the floor's home view. `animate` flies
    /// there (the kiosk's return); otherwise the camera jumps (the start).
    fn go_home(&mut self, animate: bool) {
        use super::state::HomeTarget;
        let house = &self.scene.house;
        let floor = self.state.active_floor().unwrap_or(0);
        let target = super::state::home_target(
            house,
            self.location_room.as_deref(),
            self.default_view.as_deref(),
            floor,
            self.state.camera.yaw_deg,
        );
        match target {
            Some(HomeTarget::Room { floor, pose }) => {
                if house.floors.len() > 1 && self.state.active_floor() != Some(floor) {
                    self.state.set_active_floor(Some(floor));
                }
                if animate {
                    self.state.camera.animate_to(pose);
                } else {
                    self.state.camera.set_pose(pose);
                }
            }
            Some(HomeTarget::View(pose)) => {
                if animate {
                    self.state.camera.animate_home(pose);
                } else {
                    self.state.camera.set_home_pose(pose);
                }
            }
            None => {}
        }
    }

    /// The start view (P10.6.1), once: as soon as the house is known (a client waits for
    /// the hub's) and only when the device has a location room or a default view, so a
    /// plain start keeps the framing it has.
    fn start_view(&mut self) {
        if self.start_view_done || self.scene.rev == 0 {
            return;
        }
        self.start_view_done = true;
        if self.location_room.is_some() || self.default_view.is_some() {
            self.go_home(false);
            self.request_redraw();
        }
    }

    /// Resolves the hidden floors and rooms for the current house (P10.6.3); `true` when
    /// the filter changed (the scene must be bound again).
    fn refresh_hidden(&mut self) -> bool {
        // the editor shows and edits everything
        self.hidden_in_editor = self.editor.is_some();
        let h = if self.editor.is_some() {
            crate::hidden::Hidden::default()
        } else {
            crate::hidden::Hidden::resolve(
                &self.scene.house,
                &self.hidden_ids.0,
                &self.hidden_ids.1,
            )
        };
        if h == self.ui.hidden {
            return false;
        }
        self.state.set_hidden_floors(h.floor_mask());
        if let Some(a) = self.state.active_floor()
            && h.floor(a)
        {
            self.state.set_active_floor(None);
        }
        self.ui.alerts.area = h.clone();
        self.ui.quick_bar.area = h.clone();
        self.ui.hidden = h;
        true
    }

    /// The hidden ids changed in the settings: the filter and the scene follow.
    fn set_hidden_ids(&mut self, floors: &[String], rooms: &[String]) {
        if self.hidden_ids.0 == floors && self.hidden_ids.1 == rooms {
            return;
        }
        self.hidden_ids = (floors.to_vec(), rooms.to_vec());
        self.rebind_if_hidden_changed();
    }

    /// Binds and uploads the scene again when the filter changed (a setting, the editor
    /// opened or closed). A cheap comparison when nothing did.
    fn rebind_if_hidden_changed(&mut self) {
        if self.refresh_hidden() {
            let objects = self.bind_scene();
            if let Some(g) = &mut self.gfx {
                g.renderer.set_house(&g.gpu, &self.scene.geometry, &objects);
            }
            self.scene_dirty = true;
            self.request_redraw();
        }
    }

    /// The location room's entities for the quick pill; on a house or setting change.
    fn refresh_room_first(&mut self) {
        self.ui.quick_bar.room_first = self
            .location_room
            .as_deref()
            .map(|r| crate::quick_bar::room_entities(&self.scene.house, r))
            .unwrap_or_default();
    }

    /// The kiosk's idle machine, created with this device's settings on first use.
    fn idle_machine(
        &mut self,
        now_ms: u64,
        host: &mut dyn Host,
    ) -> Option<&mut crate::kiosk::IdleMachine> {
        if !self.ui.kiosk {
            return None;
        }
        if self.idle.is_none() {
            let d = host.device_settings();
            self.default_view = d.default_view.clone();
            self.location_room = d.location_room.clone();
            self.idle = Some(crate::kiosk::IdleMachine::new(
                d.kiosk,
                now_ms,
                host.local_day_ms(),
            ));
        }
        self.idle.as_mut()
    }

    /// Any input, before egui or the 3D view gets it: resets the kiosk's idle timers.
    /// Returns `true` when the event must be dropped everywhere: it woke a dimmed or dark
    /// screen, or it belongs to the gesture that did (phase 6 review C1: the host calls
    /// this before egui sees the event, so a wake touch never reaches a widget).
    pub fn kiosk_activity(&mut self, a: Activity, now_ms: u64, host: &mut dyn Host) -> bool {
        if let Activity::Press { touch } = a {
            self.ui.last_touch = touch;
        }
        if !self.ui.kiosk {
            return false;
        }
        let day = host.local_day_ms();
        let mut fx = std::mem::take(&mut self.idle_effects);
        let woke = self
            .idle_machine(now_ms, host)
            .is_some_and(|m| m.on_input(now_ms, day, &mut fx));
        self.idle_effects = fx;
        self.saver_input(now_ms);
        if woke {
            self.apply_idle_effects(host);
            self.swallow_press = matches!(a, Activity::Press { .. });
            self.flush(host);
            return true;
        }
        if self.swallow_press {
            if a == Activity::Release {
                self.swallow_press = false;
            }
            return true;
        }
        false
    }

    /// Carries out the kiosk's effects: home view, power.
    fn apply_idle_effects(&mut self, host: &mut dyn Host) {
        use crate::kiosk::{KioskEffect, Power};
        let level = self.idle.as_ref().map_or(0.2, |m| m.settings().dim_level);
        for e in std::mem::take(&mut self.idle_effects) {
            match e {
                KioskEffect::GoHome => {
                    self.ui.panel = None;
                    self.ui.info_card = None;
                    self.ui.settings.open = false;
                    self.ui.objects.open = false;
                    self.ui.set_page(Page::Scene3d);
                    self.ui.dashboard.switch_page(Page::Scene3d);
                    self.go_home(true);
                    self.request_redraw();
                }
                KioskEffect::SetPower(p) => {
                    let by_host = host.set_power(p, level);
                    self.ui.dim_alpha = match (by_host, p) {
                        (true, _) | (false, Power::Active) => 0.0,
                        (false, Power::Dim) => 1.0 - level,
                        (false, Power::Off) => 1.0,
                    };
                    self.power_frame = true;
                    self.request_redraw();
                }
            }
        }
    }

    /// The window's physical size changed.
    pub fn resize(&mut self, size: (u32, u32), host: &mut dyn Host) {
        // a framing or home view keeps the house in view when the window turns (1.1.1)
        if size.0 > 0 && size.1 > 0 {
            self.state.camera.set_aspect(size.0 as f32 / size.1 as f32);
        }
        let Some(g) = &mut self.gfx else { return };
        self.window_size = size;
        let last = (g.config.width, g.config.height);
        let max = g.gpu.device.limits().max_texture_dimension_2d;
        let now = fit_surface(size, max);
        match surface_action(now, if self.suspended { (0, 0) } else { last }) {
            SurfaceAction::Suspend => self.suspended = true,
            SurfaceAction::Keep => {}
            SurfaceAction::Reconfigure((w, h)) => {
                self.suspended = false;
                g.config.width = w;
                g.config.height = h;
                g.surface.configure(&g.gpu.device, &g.config);
                g.renderer.resize(&g.gpu, (w, h));
                self.scene_dirty = true;
                self.redraw = true;
            }
        }
        self.flush(host);
    }

    pub fn set_scale(&mut self, scale: f64) {
        self.scale = scale;
    }

    /// The screen edges the chrome keeps clear of (a phone's notch and home bar, D23).
    pub fn set_insets(&mut self, insets: Insets) {
        self.raw_insets = insets;
        let z = self.ui_zoom;
        let scaled = Insets {
            top: insets.top / z,
            right: insets.right / z,
            bottom: insets.bottom / z,
            left: insets.left / z,
        };
        if self.ui.insets != scaled {
            self.ui.insets = scaled;
            self.request_redraw();
        }
    }

    /// Sets the UI size (P10.6.2): egui's zoom factor, and the logical px the shell and
    /// the host convert pointer positions with.
    pub fn set_ui_scale(&mut self, scale: crate::app::settings::UiScale) {
        let z = scale.factor();
        if (z - self.ui_zoom).abs() < f32::EPSILON {
            return;
        }
        self.ui_zoom = z;
        self.egui_ctx.set_zoom_factor(z);
        self.set_insets(self.raw_insets);
        self.set_chrome_insets(self.raw_chrome);
        self.request_redraw();
    }

    /// The UI size as egui's zoom factor (1.0 = 100 %).
    pub fn ui_zoom(&self) -> f32 {
        self.ui_zoom
    }

    /// The window's physical size and scale before graphics exist (tests, and hosts
    /// that create the surface later).
    pub fn set_window(&mut self, size: (u32, u32), scale: f64) {
        self.window_size = size;
        self.scale = scale;
        // a framing or home view keeps the house in view on a portrait phone (1.1.1)
        if size.0 > 0 && size.1 > 0 {
            self.state.camera.set_aspect(size.0 as f32 / size.1 as f32);
        }
    }

    /// The window was exposed again.
    pub fn exposed(&mut self, host: &mut dyn Host) {
        self.request_redraw();
        self.flush(host);
    }

    /// A surface that failed to recover is worth another try (review I2).
    pub fn reset_surface_retries(&mut self) {
        self.surface_retries = 0;
    }

    /// Records the time the last presented frame took (the debug HUD).
    pub fn record_frame_ms(&mut self, ms: f32) {
        self.ui.record_frame_ms(ms);
        // Auto quality steps down after 3 s of slow interaction frames (P5.3.2, Q3)
        if let (Some(auto), Some(now)) = (&mut self.auto_quality, self.last_frame_ms)
            && let Some(step) = auto.on_frame(now, ms, self.animating)
        {
            tracing::info!(
                quality = step.level.as_str(),
                resolution = step.resolution,
                "auto quality steps"
            );
            self.quality_step = Some(step.level);
            self.quality_resolution = step.resolution;
            self.auto_save = Some(step);
            self.request_redraw();
        }
    }

    /// Sends `msg` to the core host (a full queue is logged).
    fn send(&self, msg: ClientMsg) {
        if let Err(e) = self.client.send(msg) {
            tracing::warn!(error = %e, "request could not be queued");
        }
    }

    /// Rebuilds the overlays from the house, the dashboards and the replica.
    fn rebuild_overlays(&mut self) {
        // hidden floors and rooms show no markers, badges or presence (P10.6.3)
        let shown = self.ui.shown_house.as_ref().unwrap_or(&self.scene.house);
        self.overlays = OverlaySet::from_house_with_dashboards(
            shown,
            &self.state.registry,
            self.state.replica.dashboards(),
            Some(&self.state.replica),
        );
        self.state.bind_overlays(&self.overlays);
        self.presence = crate::presence::Presence::from_house(shown);
        self.state.bind_presence(&self.presence);
        self.ui.layer = crate::features::layer::FeatureLayer::from_house(shown);
        self.state.bind_feature_layer(&self.ui.layer.entities());
    }

    /// Whether a sensor object's value kind changed (its first state arrived, or HA
    /// changed its `device_class`): room climate badges and the heatmap depend on it
    /// (P5.F.3). Allocation-free; a handful of lookups per frame.
    fn sensor_kinds_changed(&mut self) -> bool {
        let mut changed = false;
        for (e, kind) in &mut self.climate_kinds {
            let now = self
                .state
                .replica
                .view(e)
                .map(crate::overlay::format::kind_of);
            if now != *kind {
                *kind = now;
                changed = true;
            }
        }
        changed
    }

    /// Asks the core host once for the history of the server tiles whose info card just
    /// opened, for its sparkline and the change in the last hour (P8.4.4).
    fn request_card_history(&mut self) {
        if self.ui.info_card == self.history_card {
            return;
        }
        self.history_card = self.ui.info_card.clone();
        let Some(crate::info_card::InfoTarget::Server(id)) = &self.history_card else {
            return;
        };
        let entities: Vec<floorlight_protocol::EntityRef> = self
            .state
            .replica
            .dashboards()
            .and_then(|d| d.server(id))
            .map(|s| {
                s.tiles
                    .iter()
                    .flat_map(|t| t.entities.first())
                    .filter(|e| e.domain() == "sensor")
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        if !entities.is_empty()
            && let Err(err) = self.client.send(ClientMsg::GetHistory { entities })
        {
            tracing::warn!(error = %err, "history request could not be queued");
        }
    }

    /// Asks the core host once for the 24 h history of a panel that just opened: the
    /// object's own sensor (phase 6 plan, Task 5.F.2) and its room's sensors (the
    /// sparklines of "In the room", design §5.2).
    fn request_panel_history(&mut self) {
        let open = self.ui.panel.as_ref().map(|p| p.object.clone());
        if open == self.history_panel {
            return;
        }
        self.history_panel = open;
        let Some(id) = &self.history_panel else {
            return;
        };
        let entities = panel_history_entities(&self.scene.house, &self.state.replica, id);
        if !entities.is_empty()
            && let Err(err) = self.client.send(ClientMsg::GetHistory { entities })
        {
            tracing::warn!(error = %err, "history request could not be queued");
        }
    }

    /// Sends the commands of controls on overlays, opens the panel an overlay asked for
    /// and stores changed preferences.
    fn apply_overlays(
        &mut self,
        open: Option<floorlight_house::ObjectId>,
        open_dashboard: Option<Box<str>>,
        prefs: DevicePrefs,
        now_ms: u64,
        host: &mut dyn Host,
    ) {
        let mut redraw = false;
        for cmd in std::mem::take(&mut self.overlay_cmds) {
            redraw |= self.state.send_command(cmd, &self.client, now_ms);
        }
        if let Some(object) = open {
            self.ui.panel = Some(crate::DetailPanel::new(object));
            redraw = true;
        }
        if let Some(server_id) = open_dashboard
            && self
                .ui
                .dashboard
                .open_server(&server_id, self.state.replica.dashboards())
        {
            self.ui.set_page(Page::Dashboard);
            self.ui.settings.open = false;
            redraw = true;
        }
        if self.prefs.as_ref() != Some(&prefs) {
            host.set_prefs(&prefs);
            self.prefs = Some(prefs);
            redraw = true;
        }
        if redraw {
            self.request_redraw();
        }
    }

    /// Sends the panel's commands and closes it on request.
    fn apply_panel(&mut self, out: PanelOutput, now_ms: u64) {
        let mut redraw = out.close;
        if out.close {
            self.ui.panel = None;
        }
        // prev / next through the same kind (P8.4.1)
        if let (Some(dir), Some(p)) = (out.step, self.ui.panel.as_ref())
            && let Some(next) = self.state.kind_cycle(&self.scene.house, &p.object, dir)
        {
            let mut panel = crate::DetailPanel::new(next);
            panel.sheet = p.sheet;
            self.ui.panel = Some(panel);
            redraw = true;
        }
        for cmd in out.commands {
            redraw |= self.state.send_command(cmd, &self.client, now_ms);
        }
        if redraw {
            self.request_redraw();
        }
    }

    /// Starts the demo site's idle turn or tour (ADR 0053).
    pub fn set_showcase(&mut self, mode: crate::showcase::Mode, now_ms: u64) {
        let s = crate::showcase::Showcase::new(mode, now_ms);
        self.showcase_wake_at = Some(s.first_wake());
        self.showcase = Some(s);
    }

    fn showcase_input(&mut self, now_ms: u64) {
        if let Some(s) = &mut self.showcase {
            self.showcase_wake_at = s.input(now_ms);
        }
    }

    /// One step of the idle turn or tour: turn the camera, fire the tour's cues.
    fn showcase_step(&mut self, now_ms: u64, host: &mut dyn Host) {
        let Some(mut s) = self.showcase.take() else {
            self.showcase_wake_at = None;
            return;
        };
        let free = self.editor.is_none()
            && self.ui.page == Page::Scene3d
            && self.ui.panel.is_none()
            && !self.ui.palette.open
            && !self.state.camera.is_moving();
        // at most a few cues per step; no allocation per frame
        let mut cues = [None; 4];
        let mut n = 0;
        let step = s.advance(now_ms, free, |c| {
            if let Some(slot) = cues.get_mut(n) {
                *slot = Some(c);
                n += 1;
            }
        });
        self.showcase = Some(s);
        self.showcase_wake_at = step.wake_at;
        for c in cues.into_iter().flatten() {
            self.showcase_cue(c, now_ms, host);
        }
        if step.turn_deg != 0.0 && self.state.camera.spin(step.turn_deg) {
            self.request_redraw();
        }
    }

    fn showcase_cue(&mut self, cue: crate::showcase::Cue, now_ms: u64, host: &mut dyn Host) {
        use crate::showcase::Cue;
        match cue {
            Cue::Home => {
                self.ui.camera_action = Some(crate::scene_chrome::CameraAction::Home);
            }
            Cue::FocusRoom => {
                // closer than the home view, but the whole room and its walls in the picture
                if let Some((floor, room, _)) = showcase_room(&self.scene.house)
                    && let Some((centre, size)) = room_extent(&self.scene.house, floor, room)
                {
                    self.state.camera.animate_to(floorlight_render::CameraPose {
                        target: centre,
                        yaw_deg: self.state.camera.yaw_deg,
                        pitch_deg: 52.0,
                        // a portrait screen needs more distance for the same room
                        distance: size
                            * 2.6
                            * floorlight_render::OrbitCamera::aspect_scale(
                                self.viewport().x / self.viewport().y.max(1.0),
                            ),
                    });
                }
            }
            Cue::ToggleLamp(i) => {
                let lamp = showcase_room(&self.scene.house)
                    .and_then(|(_, _, lamps)| lamps.into_iter().nth(usize::from(i)));
                if let Some(e) = lamp {
                    self.palette_toggle(&e, now_ms);
                }
            }
            Cue::Heatmap(on) => {
                let mut p = self.prefs.clone().unwrap_or_else(|| host.prefs());
                p.heatmap = on.then_some(floorlight_render::heat::HeatValue::Temperature);
                p.heat_extra = None;
                host.set_prefs(&p);
                self.prefs = Some(p);
                self.ui.heat_extra_changed = true;
            }
        }
        self.request_redraw();
    }

    fn palette_toggle(&mut self, e: &floorlight_protocol::EntityRef, now_ms: u64) {
        if let Some(cmd) = floorlight_core::toggle(&self.state.replica, e) {
            self.state.send_command(cmd, &self.client, now_ms);
        }
    }

    /// Acts on save results and on new revisions from other editors.
    fn sync_house(&mut self, now_ms: u64, host: &mut dyn Host) {
        let mut reload = false;
        if let Some((base, outcome)) = self.state.replica.take_save_result() {
            match outcome {
                SaveOutcome::Saved { rev } => {
                    self.scene.rev = rev;
                    if let Some(e) = &mut self.editor {
                        e.dirty = false;
                        e.message = None;
                    }
                    if let Some(doc) = self.save_queue.take() {
                        self.send_save(doc);
                    }
                }
                SaveOutcome::Conflict { current } => {
                    // nothing is lost: our document goes to a file, then the house reloads
                    tracing::warn!(base, current, "another editor saved first");
                    self.save_queue = None;
                    let doc = floorlight_house::model::to_ron_string(&self.scene.house);
                    let text = match host.save_conflict(&doc) {
                        Ok(place) => {
                            tracing::info!(%place, "conflicting edits exported");
                            let mut args = crate::FluentArgs::new();
                            args.set("path", place);
                            self.ui
                                .i18n
                                .t_args("house-conflict", Some(&args))
                                .into_owned()
                        }
                        Err(e) => {
                            tracing::error!(error = %e, "cannot export the conflicting edits");
                            let mut args = crate::FluentArgs::new();
                            args.set("error", e);
                            self.ui
                                .i18n
                                .t_args("house-conflict-lost", Some(&args))
                                .into_owned()
                        }
                    };
                    self.ui.notice_text = Some((text, now_ms + 10_000));
                    if let Some(e) = &mut self.editor {
                        e.dirty = false;
                    }
                    reload = true;
                }
                SaveOutcome::Invalid { message } | SaveOutcome::Failed { message } => {
                    tracing::error!(%message, "the house was not saved");
                    self.save_queue = None;
                    if let Some(e) = &mut self.editor {
                        e.message = Some(message.into());
                    }
                }
            }
            self.request_redraw();
        }
        reload |= self.state.replica.take_house_changed();
        if reload {
            self.adopt_house();
        }
    }

    /// Shows the replica's house if it is newer than ours. Unsaved edits are kept: their
    /// save conflicts and is exported instead (see `sync_house`).
    fn adopt_house(&mut self) {
        let Some((rev, doc)) = self.state.replica.house() else {
            return;
        };
        if rev == self.scene.rev || self.editor.as_ref().is_some_and(|e| e.dirty) {
            return;
        }
        match floorlight_house::model::from_ron_str(doc) {
            Ok(house) => {
                tracing::info!(rev, "house changed on the core host; reloading");
                if self.scene.rev == 0 {
                    // the first house from a hub (client role): frame it
                    self.state.camera = floorlight_render::OrbitCamera::framing(
                        super::state::bounds_or_default(&house),
                    );
                    if let Some(pose) = super::state::home_pose(&house, 0) {
                        self.state.camera.set_home_pose(pose);
                    }
                    let (w, h) = self.window_size;
                    if w > 0 && h > 0 {
                        self.state.camera.set_aspect(w as f32 / h as f32);
                    }
                }
                self.scene.house = house;
                self.scene.rev = rev;
                self.geometry.invalidate_all();
                self.rebuild_scene(&[]);
                if self.editor.is_some() {
                    self.editor = Some(Editor::new(&self.scene.house, self.viewport()));
                }
                self.refresh_room_first();
                self.start_view();
            }
            Err(e) => tracing::error!(error = %e, rev, "the core host sent an invalid house"),
        }
    }

    /// Applies an editor edit (errors show in the editor bar) and rebuilds what it touched.
    fn apply_edit(&mut self, cmd: floorlight_house::edit::EditCommand) {
        let Some(e) = &mut self.editor else {
            return;
        };
        if let Some(floors) = e.apply(&mut self.scene.house, cmd) {
            e.clamp_floor(&self.scene.house);
            self.rebuild_scene(&floors);
        }
        self.request_redraw();
    }

    /// Re-uploads the house after an edit; only the touched floors' meshes are rebuilt.
    fn rebuild_scene(&mut self, touched: &[floorlight_house::FloorId]) {
        for f in touched {
            self.geometry.invalidate(f);
        }
        let geo = match self.geometry.get(&self.scene.house) {
            Ok(g) => g.clone(),
            Err(e) => {
                // EditStack validated the geometry; this would be a bug
                tracing::error!(error = %e, "edited house has no geometry");
                return;
            }
        };
        self.scene.geometry = geo;
        let objects = self.bind_scene();
        if let Some(g) = &mut self.gfx {
            g.renderer.set_house(&g.gpu, &self.scene.geometry, &objects);
            // `north_deg` may have changed
            let sun = self.state.replica.sun();
            apply_sun(&mut g.renderer, &g.gpu, &self.scene.house, sun);
        }
        self.scene_dirty = true;
        self.request_redraw();
    }

    /// Switches palette and egui visuals; the instances are uploaded again with the new
    /// block colour and the known entity states are re-applied in the next frame.
    fn apply_theme(&mut self, theme: &floorlight_protocol::theme::ThemePalette) {
        tracing::info!(theme = %theme.name, "theme");
        self.ui.active_theme_name = Some(theme.name.to_string());
        self.palette = Palette::from(theme);
        let cur = crate::ds::tokens(&self.egui_ctx);
        // design tokens from the palette (P6.6.1, P8.1.2)
        crate::ds::apply(
            &self.egui_ctx,
            &crate::ds::Tokens::from_palette(theme, cur.density, cur.motion),
            super::theme::visuals(theme),
        );
        let objects = self.bind_scene();
        if let Some(g) = &mut self.gfx {
            g.renderer.set_palette(&g.gpu, self.palette);
            g.renderer.set_house(&g.gpu, &self.scene.geometry, &objects);
            let sun = self.state.replica.sun();
            apply_sun(&mut g.renderer, &g.gpu, &self.scene.house, sun);
        }
        self.scene_dirty = true;
    }

    /// Binds the house's objects, walls and floors to the state (no GPU needed: the
    /// renderer uses the same palette and slot layout). Returns the object instances.
    fn bind_scene(&mut self) -> floorlight_render::SceneObjects {
        self.refresh_hidden();
        self.ui.shown_house = self.ui.hidden.display_house(&self.scene.house);
        let shown = self.ui.shown_house.as_ref().unwrap_or(&self.scene.house);
        let objects = object_instances(shown, &self.palette);
        self.state.set_scene(shown, &objects);
        self.state.set_walls(floorlight_render::views::wall_infos(
            &self.scene.house,
            &floorlight_render::slots::SlotLayout::of(&self.scene.geometry),
        ));
        self.state.set_floors(&self.scene.house);
        self.overlays_dash_rev = self.state.replica.dashboards_rev();
        self.climate_kinds = sensor_kinds(&self.scene.house);
        self.rebuild_overlays();
        self.overlay_memory.clear();
        self.heat_stale = true;
        self.heat_entries =
            crate::features::heat_sources::discover(&self.scene.house, &self.state.replica);
        self.ui.heat_extra_changed = self.prefs.as_ref().is_some_and(|p| p.heat_extra.is_some());
        objects
    }

    /// The last mouse position (logical pixels).
    pub fn cursor(&self) -> Vec2 {
        self.cursor
    }

    /// Physical pixels per logical pixel: the window's scale factor times the UI size
    /// (P10.6.2), so pointer positions land in egui's points.
    pub fn scale(&self) -> f64 {
        self.scale * f64::from(self.ui_zoom)
    }

    /// Asks the core host for the open camera panel's snapshot when one is due (at once
    /// when it opens, then every 10 s; 1.3).
    fn ask_camera(&mut self, now_ms: u64) {
        let open = self
            .ui
            .open_camera
            .clone()
            .filter(|_| self.state.controls_enabled());
        if let Some(entity) = self.ui.cameras.schedule.watch(open.as_ref(), now_ms)
            && let Err(e) = self.client.send(ClientMsg::GetCameraSnapshot { entity })
        {
            tracing::warn!(error = %e, "camera request could not be queued");
        }
    }
}

/// Whether the current house must be saved before another one replaces it (an import):
/// unsaved edits are never dropped (phase 2 review I2).
pub fn save_before_replacing(editor: Option<&Editor>) -> bool {
    editor.is_some_and(|e| e.dirty)
}

/// The viewer offers "Import …" unless editing is PIN-protected (`--touch-editor`), where
/// replacing the house must go through the PIN (review M12).
pub fn viewer_import_allowed(touch_editor: bool) -> bool {
    !touch_editor
}

/// Input the kiosk counts as use (see [`Shell::kiosk_activity`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Press { touch: bool },
    Move,
    Release,
    Key,
}

/// Where a pointer event happens in a press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerPhase {
    Press,
    Move,
    Release,
    Wheel,
}

/// Decides whether pointer input belongs to the 2D layer (egui) or the 3D view. A press
/// goes to egui if an egui layer is at its position in the last frame's layout or egui
/// is dragging something; the rest of the press follows it.
#[derive(Clone, Copy, Debug, Default)]
pub struct PointerRoute {
    egui_press: bool,
}

impl PointerRoute {
    pub fn to_egui(&mut self, phase: PointerPhase, over: bool, using: bool) -> bool {
        match phase {
            PointerPhase::Press => {
                self.egui_press = over || using;
                self.egui_press
            }
            PointerPhase::Move => self.egui_press,
            PointerPhase::Release => std::mem::take(&mut self.egui_press),
            PointerPhase::Wheel => over || using,
        }
    }
}

/// Whether `pos` is on egui: an area or window, or a panel of the root UI (outside the
/// rect the panels left free). The same rule as `egui::Context::is_pointer_over_egui`,
/// but for a given position instead of the last frame's hover.
pub fn over_egui(layer: Option<egui::LayerId>, free: Option<egui::Rect>, pos: egui::Pos2) -> bool {
    match layer {
        None => false,
        // no free rect: a full page (settings, list, dashboard) covers the 3D view
        Some(l) if l.order == egui::Order::Background => free.is_none_or(|r| !r.contains(pos)),
        Some(_) => true,
    }
}

/// Centre (at floor height) and the larger side of a room's outline.
fn room_extent(house: &House, floor: usize, room: usize) -> Option<(glam::Vec3, f32)> {
    let f = house.floors.get(floor)?;
    let r = f.rooms.get(room)?;
    let (mut lo, mut hi) = (glam::Vec2::splat(f32::MAX), glam::Vec2::splat(f32::MIN));
    for p in r.boundary.iter().filter_map(|n| f.nodes.get(n)) {
        let p = glam::Vec2::new(p.0, p.1);
        lo = lo.min(p);
        hi = hi.max(p);
    }
    (lo.x <= hi.x).then(|| {
        (
            ((lo + hi) / 2.0).extend(f.elevation),
            (hi - lo).max_element().max(1.0),
        )
    })
}

/// The demo tour's room: the one with the most lamps (lights) on any floor, with them.
fn showcase_room(house: &House) -> Option<(usize, usize, Vec<floorlight_protocol::EntityRef>)> {
    let mut best: Option<(usize, usize, Vec<floorlight_protocol::EntityRef>)> = None;
    for (fi, f) in house.floors.iter().enumerate() {
        for (ri, r) in f.rooms.iter().enumerate() {
            if r.outdoor {
                continue;
            }
            let lamps: Vec<_> = f
                .objects
                .iter()
                .filter(|o| {
                    floorlight_house::rooms::room_at(f, glam::Vec2::new(o.pos.0, o.pos.1))
                        .is_some_and(|x| x.id == r.id)
                })
                .filter_map(|o| o.entity.as_ref().map(floorlight_house::Entity::to_ref))
                .filter(|e| e.domain() == "light")
                .collect();
            if best.as_ref().is_none_or(|b| lamps.len() > b.2.len()) && !lamps.is_empty() {
                best = Some((fi, ri, lamps));
            }
        }
    }
    best
}

/// Safe-area insets in logical px (D23): the browser's `env(safe-area-inset-*)`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

/// Where overlays may paint: the screen without the docked detail panel (left of the
/// stage: everything right of it) or the bottom sheet (everything above it).
fn overlay_clip(screen: egui::Rect, panel: Option<egui::Rect>) -> egui::Rect {
    let mut clip = screen;
    if let Some(r) = panel {
        if r.width() > screen.width() * 0.6 {
            clip.max.y = clip.max.y.min(r.min.y);
        } else {
            clip.min.x = clip.min.x.max(r.max.x);
        }
    }
    clip
}

/// How the camera maps its view into the free stage, `[x, y, scale]` in NDC (see
/// `OrbitCamera::set_stage_target`). A docked side panel shifts the model into the stage
/// right of it (design §5.2; a bottom sheet keeps it centred, same rule as
/// [`overlay_clip`]). On a short screen `short` is the stage between the title block and
/// the bottom chrome, and the view is scaled into it (preview 6, kiosk 800×480).
fn stage_map(screen: egui::Rect, panel: Option<egui::Rect>, short: Option<egui::Rect>) -> [f32; 3] {
    let (w, h) = (screen.width(), screen.height());
    if w <= 0.0 || h <= 0.0 {
        return [0.0, 0.0, 1.0];
    }
    let side = panel.filter(|r| r.width() <= w * 0.6);
    let short = short.map(|mut st| {
        if let Some(p) = side {
            st.min.x = st.min.x.max(p.max.x);
        }
        st
    });
    if let Some(st) = short.filter(|r| r.width() > 0.0 && r.height() > 0.0) {
        let k = (st.height() / h).min(st.width() / w).min(1.0);
        let c = st.center() - screen.min.to_vec2();
        return [c.x / w * 2.0 - 1.0, 1.0 - c.y / h * 2.0, k];
    }
    match side {
        Some(r) => [((r.max.x - screen.min.x) / w).clamp(0.0, 0.8), 0.0, 1.0],
        None => [0.0, 0.0, 1.0],
    }
}

/// The sensors whose history a panel for `object` shows: its own sensor entity, then the
/// effective climate sensors of the room it stands in (design §5.2).
fn panel_history_entities(
    house: &floorlight_house::House,
    replica: &floorlight_core::Replica,
    object: &floorlight_house::ObjectId,
) -> Vec<floorlight_protocol::EntityRef> {
    let mut out: Vec<floorlight_protocol::EntityRef> = Vec::new();
    let Some((fi, o)) = house
        .floors
        .iter()
        .enumerate()
        .find_map(|(fi, f)| f.objects.iter().find(|o| &o.id == object).map(|o| (fi, o)))
    else {
        return out;
    };
    if let Some(e) = o.entity.as_ref().map(floorlight_house::Entity::to_ref)
        && e.domain() == "sensor"
    {
        out.push(e);
    }
    let f = &house.floors[fi];
    let room = floorlight_house::rooms::room_at(f, glam::Vec2::new(o.pos.0, o.pos.1))
        .and_then(|r| f.rooms.iter().position(|x| x.id == r.id));
    if let Some(ri) = room
        && let Some(c) = crate::climate::effective_climate(house, replica)
            .into_iter()
            .find(|c| c.floor == fi && c.room == ri)
    {
        for e in [c.temperature, c.humidity, c.co2]
            .into_iter()
            .flatten()
            .chain(c.values)
        {
            if e.domain() == "sensor" && !out.contains(&e) {
                out.push(e);
            }
        }
    }
    out
}

/// What the `E` key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorKey {
    OpenFull,
    Close,
    /// Ask for the touch editor PIN.
    OpenPad,
    Nothing,
}

/// The `E` key: on a touch or kiosk device the full editor is never reachable; the touch
/// editor needs the PIN (phase 2 review I3).
pub fn editor_key_action(open: bool, touch_editor: bool, kiosk: bool) -> EditorKey {
    match (open, touch_editor, kiosk) {
        (true, ..) => EditorKey::Close,
        (false, true, _) => EditorKey::OpenPad,
        (false, false, true) => EditorKey::Nothing,
        (false, false, false) => EditorKey::OpenFull,
    }
}

/// What the 2D layer reads (and the editor it may change) in one frame.
/// The result of [`Shell::prepare_frame`].
struct FramePrep {
    needs: super::state::FrameNeeds,
    _viewport: Vec2,
    show_overlays: bool,
    prefs: DevicePrefs,
    camera: floorlight_render::CameraUniform,
    grey: f32,
    heat_upload: bool,
    sun: Option<Option<floorlight_protocol::SunState>>,
}

/// Host and GPU facts the 2D layer shows.
struct UiInfo {
    rss: Option<u64>,
    gpu_bytes: u64,
    background: [f32; 4],
    unix_ms: u64,
}

struct EguiFrame<'a> {
    app: &'a AppState,
    house: &'a House,
    /// The served house revision (the palette's index key, P8.5.3).
    house_rev: u64,
    editor: Option<&'a mut Editor>,
    now_ms: u64,
    /// `None` in the editor.
    overlays: Option<&'a OverlaySet>,
    overlay_memory: &'a mut OverlayMemory,
    overlay_cmds: &'a mut Vec<floorlight_protocol::Command>,
    overlay_open: &'a mut Option<floorlight_house::ObjectId>,
    overlay_dashboard: &'a mut Option<Box<str>>,
    prefs: &'a mut DevicePrefs,
    artwork: &'a mut crate::overlay::artwork::ArtworkCache,
    /// Rooms that feed the heatmap's value (the mini scale explains an empty one).
    heat_sources: usize,
    /// The extra heatmap sources of the house (ADR 0067).
    heat_entries: &'a [crate::features::heat_sources::SourceEntry],
    /// `(floor, room, value 0..=1)` of the rooms with a heat value (the mini scale's dots).
    heat_rooms: &'a [(usize, usize, f32)],
    /// Presence markers and occupied rooms; `None` in the editor and on the dashboard.
    presence: Option<&'a mut crate::presence::Presence>,
}

/// A gesture while the editor is open. Returns whether a frame is needed and the edit it
/// produced, if any.
fn editor_gesture(
    editor: &mut Editor,
    state: &mut AppState,
    house: &House,
    g: Gesture,
    viewport: Vec2,
) -> (bool, Option<floorlight_house::edit::EditCommand>) {
    // a running underlay calibration takes the plan's taps (1.3)
    if editor.view == EditorView::Plan
        && let Gesture::Tap(p) = g
        && editor.calibrate.is_some()
        && editor.calibrate_click(house, p, viewport)
    {
        return (true, None);
    }
    let floor = house.floors.get(editor.floor);
    match (editor.view, editor.tool, g, floor) {
        (EditorView::Plan, Tool::Wall, Gesture::Tap(p), Some(f)) => {
            let cursor = editor.plan.screen_to_floor(p, viewport);
            let opts = editor.snap_opts();
            editor.wall.click(f, cursor, opts);
            return (true, None);
        }
        (EditorView::Plan, Tool::Wall, Gesture::DoubleTap(_), Some(_)) => {
            return (true, editor.finish_chain(house));
        }
        (EditorView::Plan, Tool::Area, Gesture::Tap(p), Some(_)) => {
            editor.area_click(house, p, viewport);
            return (true, None);
        }
        (EditorView::Plan, Tool::Void, Gesture::Tap(p), Some(_)) => {
            return (true, editor.void_click(house, p, viewport));
        }
        (EditorView::Plan, Tool::Select, Gesture::DoubleTap(p), Some(_)) => {
            editor.double_click_room(house, p, viewport);
            return (true, None);
        }
        // a right click (or long press) drops the placement ghost (P8.12.1)
        (
            EditorView::Plan,
            Tool::Object | Tool::Door | Tool::Window,
            Gesture::LongPress(_),
            Some(_),
        ) => {
            editor.drop_placement();
            return (true, None);
        }
        (EditorView::Plan, Tool::Door | Tool::Window, Gesture::Tap(p), Some(_)) => {
            return (true, editor.place_opening(house, p, viewport));
        }
        (EditorView::Plan, Tool::Object, Gesture::Tap(p), Some(_)) => {
            return (true, editor.place_object(house, p, viewport));
        }
        (EditorView::Plan, Tool::Select | Tool::Object, Gesture::Orbit(d), Some(_)) => {
            let now = editor.hover.unwrap_or_default();
            let start = now - d;
            if editor.drag_object(house, start, now, viewport)
                || editor.drag_opening(house, start, now, viewport)
            {
                return (true, None);
            }
        }
        (EditorView::Plan, _, Gesture::Release, Some(_)) if editor.object_drag.is_some() => {
            return (true, editor.end_object_drag(house));
        }
        (EditorView::Plan, Tool::Select, Gesture::Release, Some(_)) if editor.drag.is_some() => {
            return (true, editor.end_drag(house));
        }
        _ => {}
    }
    match (editor.view, g) {
        (EditorView::Plan, Gesture::Orbit(d) | Gesture::Pan(d)) => editor.plan.pan(d),
        (EditorView::Plan, Gesture::Zoom { factor, center }) => {
            editor.plan.zoom(factor, center, viewport);
        }
        (EditorView::Plan, Gesture::Tap(p)) => editor.select_at(house, p, viewport),
        (EditorView::Preview3d, Gesture::Orbit(d)) => state.camera.orbit(d.x, d.y),
        (EditorView::Preview3d, Gesture::Pan(d)) => state.camera.pan(d.x, d.y, viewport),
        (EditorView::Preview3d, Gesture::Zoom { factor, center }) => {
            state.camera.zoom(factor, center, viewport);
        }
        (EditorView::Preview3d, Gesture::Release) => state.camera.release(),
        _ => return (false, None),
    }
    (true, None)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use floorlight_core::{Waker, in_proc_pair};
    use floorlight_protocol::{EntityRef, EntityState, ServerMsg, SourceId};

    use super::*;
    use crate::PointerButton;
    use crate::app::state::{first_lamp_centre, house_bounds, project};

    /// Quality Q-RENDER-1: a lost GPU device is recovered (page reload or restart), but
    /// not while the first frame is under 10 s old, so a device lost at every start
    /// cannot loop.
    #[test]
    fn lost_gpu_recovers_only_after_a_stable_start() {
        assert!(!gpu_recovery_due(None, 60_000));
        assert!(!gpu_recovery_due(Some(1_000), 10_999));
        assert!(gpu_recovery_due(Some(1_000), 11_000));
    }

    /// Design §5.2 "In the room": opening a panel asks for the 24 h history of the room's
    /// sensors (their sparklines) next to the object's own sensor; a lamp in a room
    /// without sensors asks for nothing.
    #[test]
    fn panel_history_covers_the_rooms_sensors() {
        let mut house = floorlight_house::from_ron_str(include_str!(
            "../../../../../examples/houses/minimal.ron"
        ))
        .unwrap();
        let replica = floorlight_core::Replica::new();
        let lamp: floorlight_house::ObjectId = house.floors[0].objects[0].id.clone();
        assert!(panel_history_entities(&house, &replica, &lamp).is_empty());
        house.floors[0].rooms[0].climate = Some(floorlight_house::model::RoomClimate {
            temperature: Some(floorlight_house::Entity("sensor.living_t".into())),
            humidity: Some(floorlight_house::Entity("sensor.living_h".into())),
            ..Default::default()
        });
        let got: Vec<String> = panel_history_entities(&house, &replica, &lamp)
            .iter()
            .map(|e| e.id.as_str().to_owned())
            .collect();
        assert_eq!(got, ["sensor.living_t", "sensor.living_h"]);
    }

    /// Design §5.2: a docked side panel shifts the stage so the model centres right of it;
    /// a bottom sheet or no panel keeps it centred.
    #[test]
    fn stage_shift_centres_the_model_beside_a_docked_panel() {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
        assert_eq!(stage_map(screen, None, None), [0.0, 0.0, 1.0]);
        let side = egui::Rect::from_min_max(egui::pos2(84.0, 196.0), egui::pos2(414.0, 880.0));
        let [x, y, k] = stage_map(screen, Some(side), None);
        assert!((x - 414.0 / 1440.0).abs() < 1e-6 && y == 0.0 && k == 1.0);
        let sheet = egui::Rect::from_min_max(egui::pos2(0.0, 500.0), egui::pos2(1440.0, 900.0));
        assert_eq!(stage_map(screen, Some(sheet), None), [0.0, 0.0, 1.0]);

        // preview 6: a kiosk at 800×480 fits the model between the title and the pills
        let kiosk = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 480.0));
        let stage = egui::Rect::from_min_max(egui::pos2(56.0, 140.0), egui::pos2(800.0, 420.0));
        let [x, y, k] = stage_map(kiosk, None, Some(stage));
        assert!((k - 280.0 / 480.0).abs() < 1e-5, "{k}");
        assert!((x - (428.0 / 800.0 * 2.0 - 1.0)).abs() < 1e-5, "{x}");
        assert!((y - (1.0 - 280.0 / 480.0 * 2.0)).abs() < 1e-5, "{y}");

        // review M11: a short desktop window with a docked panel uses the stage right of it
        let short = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 580.0));
        let stage = egui::Rect::from_min_max(egui::pos2(64.0, 140.0), egui::pos2(1440.0, 508.0));
        let panel = egui::Rect::from_min_max(egui::pos2(84.0, 150.0), egui::pos2(414.0, 560.0));
        let [x, _, _] = stage_map(short, Some(panel), Some(stage));
        assert!((x - (927.0 / 1440.0 * 2.0 - 1.0)).abs() < 1e-5, "{x}");
    }

    struct NoWake;
    impl Waker for NoWake {
        fn wake(&self) {}
    }

    /// A host without a window: counts the frames the shell asks for.
    #[derive(Default)]
    struct FakeHost {
        redraws: u32,
    }

    impl Host for FakeHost {
        fn request_redraw(&mut self) {
            self.redraws += 1;
        }
        fn egui_input(&mut self) -> egui::RawInput {
            egui::RawInput::default()
        }
        fn egui_output(&mut self, _: egui::PlatformOutput) {}
        fn unix_ms(&self) -> u64 {
            0
        }
        fn save_conflict(&mut self, _: &str) -> Result<String, String> {
            Ok("conflict.ron".into())
        }
    }

    fn light(s: &str) -> EntityState {
        EntityState {
            state: s.into(),
            attributes: vec![],
            last_changed: 0.0,
            last_updated: 0.0,
        }
    }

    /// P3.3.1: the shell runs without a window or a GPU. One frame is asked for per state
    /// change, a tap on the lamp sends a command, and idle schedules nothing.
    #[test]
    fn shell_runs_without_a_window() {
        let (server, client) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), 16);
        let house = floorlight_house::from_ron_str(include_str!(
            "../../../../../examples/houses/minimal.ron"
        ))
        .unwrap();
        let geometry = floorlight_house::build_geometry(&house).unwrap();
        let state = AppState::new(floorlight_render::OrbitCamera::framing(
            house_bounds(&house).unwrap(),
        ));
        let mut shell = Shell::new(
            state,
            client,
            Scene {
                house: house.clone(),
                geometry,
                rev: 1,
            },
            UiState::new(I18n::new("en")),
        );
        assert!(matches!(server.try_recv(), Some(ClientMsg::Hello { .. })));
        let mut host = FakeHost::default();
        let vp = Vec2::new(800.0, 600.0);
        shell.set_window((800, 600), 1.0);
        assert_eq!(shell.next_wake_ms(), None, "idle = 0 frames");

        server
            .send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        server
            .send(ServerMsg::Snapshot {
                entities: vec![(EntityRef::new(SourceId(0), "light.demo"), light("off"))],
            })
            .unwrap();
        shell.wake(0, &mut host);
        assert_eq!(host.redraws, 1, "one state change, one frame");
        shell.wake(5, &mut host);
        assert_eq!(host.redraws, 1, "nothing new, no frame");
        assert_eq!(shell.next_wake_ms(), None);

        let lamp = project(
            shell.state.camera.view_proj(vp),
            first_lamp_centre(&house).unwrap(),
            vp,
        )
        .unwrap();
        shell.pointer(
            PointerEvent::Down {
                id: 0,
                pos: lamp,
                button: PointerButton::Primary,
            },
            10,
            &mut host,
        );
        shell.pointer(PointerEvent::Up { id: 0, pos: lamp }, 20, &mut host);
        // a tap may wait for the double-tap window: run the timer the shell asks for
        while !matches!(server.try_recv(), Some(ClientMsg::Command { .. })) {
            let at = shell.next_wake_ms().expect("the tap is still pending");
            shell.timer(at, &mut host);
        }
        assert_eq!(host.redraws, 2, "the tap lights the lamp in one frame");
        assert!(
            shell.next_wake_ms().is_some(),
            "the command's timeout is scheduled"
        );
    }

    /// 1.1.2 (owner): a tap on the settings or list page must never reach the 3D view
    /// behind it (it switched lamps). Every page but the 3D view drops scene gestures.
    #[test]
    fn taps_on_other_pages_never_reach_the_scene() {
        for page in [
            Page::Settings(crate::panels::settings::Tab::Device),
            Page::List,
        ] {
            let (server, client) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), 16);
            let house = floorlight_house::from_ron_str(include_str!(
                "../../../../../examples/houses/minimal.ron"
            ))
            .unwrap();
            let geometry = floorlight_house::build_geometry(&house).unwrap();
            let state = AppState::new(floorlight_render::OrbitCamera::framing(
                house_bounds(&house).unwrap(),
            ));
            let mut shell = Shell::new(
                state,
                client,
                Scene {
                    house: house.clone(),
                    geometry,
                    rev: 1,
                },
                UiState::new(I18n::new("en")),
            );
            let mut host = FakeHost::default();
            let vp = Vec2::new(800.0, 600.0);
            shell.set_window((800, 600), 1.0);
            server
                .send(ServerMsg::ConnectionState(ConnectionState::Connected))
                .unwrap();
            server
                .send(ServerMsg::Snapshot {
                    entities: vec![(EntityRef::new(SourceId(0), "light.demo"), light("off"))],
                })
                .unwrap();
            shell.wake(0, &mut host);
            while server.try_recv().is_some() {}
            shell.ui.set_page(page);
            let lamp = project(
                shell.state.camera.view_proj(vp),
                first_lamp_centre(&house).unwrap(),
                vp,
            )
            .unwrap();
            shell.pointer(
                PointerEvent::Down {
                    id: 0,
                    pos: lamp,
                    button: PointerButton::Touch,
                },
                10,
                &mut host,
            );
            shell.pointer(PointerEvent::Up { id: 0, pos: lamp }, 20, &mut host);
            let mut t = 20;
            while let Some(at) = shell.next_wake_ms().filter(|&at| at < 5_000) {
                t = at.max(t + 1);
                shell.timer(t, &mut host);
            }
            while let Some(m) = server.try_recv() {
                assert!(
                    !matches!(m, ClientMsg::Command { .. }),
                    "{page:?}: a tap switched a lamp through the page"
                );
            }
        }
    }

    /// ADR 0053: the demo tour turns the house, toggles a lamp of the room with the most
    /// lamps, switches the heatmap on and off, and a tap ends it.
    #[test]
    fn demo_tour_turns_toggles_and_stops_on_a_tap() {
        let (server, client) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), 64);
        let house = floorlight_house::from_ron_str(include_str!(
            "../../../../../examples/houses/minimal.ron"
        ))
        .unwrap();
        assert!(
            showcase_room(&house).is_some(),
            "the minimal house has a lamp"
        );
        let geometry = floorlight_house::build_geometry(&house).unwrap();
        let state = AppState::new(floorlight_render::OrbitCamera::framing(
            house_bounds(&house).unwrap(),
        ));
        let mut shell = Shell::new(
            state,
            client,
            Scene {
                house: house.clone(),
                geometry,
                rev: 1,
            },
            UiState::new(I18n::new("en")),
        );
        let mut host = FakeHost::default();
        shell.set_window((800, 600), 1.0);
        server
            .send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        server
            .send(ServerMsg::Snapshot {
                entities: vec![(EntityRef::new(SourceId(0), "light.demo"), light("on"))],
            })
            .unwrap();
        shell.wake(0, &mut host);
        while server.try_recv().is_some() {}
        shell.set_showcase(crate::showcase::Mode::Tour, 0);
        let yaw0 = shell.state.camera.yaw_deg;
        let (mut commands, mut heat_on) = (0, false);
        let mut t = 0;
        while t < 20_000 {
            let at = shell.next_wake_ms().expect("the tour keeps waking");
            t = at.max(t + 1);
            shell.timer(t, &mut host);
            // let camera flights finish like frames would
            shell.state.camera.update(33.0);
            heat_on |= shell.prefs.as_ref().is_some_and(|p| p.heatmap.is_some());
            while let Some(m) = server.try_recv() {
                commands += usize::from(matches!(m, ClientMsg::Command { .. }));
            }
        }
        assert!(commands >= 2, "the lamp went off and on: {commands}");
        assert!(heat_on, "the heatmap showed");
        assert!(
            (shell.state.camera.yaw_deg - yaw0).abs() > 1.0,
            "the house turned"
        );
        // a tap ends the tour
        let p = Vec2::new(5.0, 5.0);
        shell.pointer(
            PointerEvent::Down {
                id: 1,
                pos: p,
                button: PointerButton::Touch,
            },
            t + 1,
            &mut host,
        );
        assert_eq!(shell.showcase_wake_at, None);
    }

    /// 1.1.2: with no free 3D view (a full page), the root UI owns every position.
    #[test]
    fn a_full_page_owns_every_position() {
        use egui::{Id, LayerId, Order, pos2};
        let bg = Some(LayerId::new(Order::Background, Id::unique("root")));
        assert!(over_egui(bg, None, pos2(400.0, 300.0)));
    }

    /// Owner test P3.3.4 (web freeze): after a tap on an egui button, every later tap on
    /// the 3D view was swallowed, because egui's hover state was from the last frame
    /// (render on demand; touch has no hover). The route now decides by the press
    /// position against the last frame's layout, and keeps a press where it started.
    #[test]
    fn pointer_route_follows_the_press_position() {
        let mut r = PointerRoute::default();
        // a press on a button: egui gets the press, the drag and the release
        assert!(r.to_egui(PointerPhase::Press, true, false));
        assert!(r.to_egui(PointerPhase::Move, false, false));
        assert!(r.to_egui(PointerPhase::Release, false, false));
        // the next press on the 3D view is the shell's, whatever egui saw before
        assert!(!r.to_egui(PointerPhase::Press, false, false));
        assert!(
            !r.to_egui(PointerPhase::Move, true, false),
            "a drag over a panel"
        );
        assert!(!r.to_egui(PointerPhase::Release, true, false));
        // egui is dragging something (a slider): it keeps the pointer
        assert!(r.to_egui(PointerPhase::Press, false, true));
        r.to_egui(PointerPhase::Release, false, false);
        assert!(r.to_egui(PointerPhase::Wheel, true, false));
        assert!(!r.to_egui(PointerPhase::Wheel, false, false));
    }

    #[test]
    fn over_egui_uses_the_layout() {
        use egui::{Id, LayerId, Order, Rect, pos2};
        let free = Some(Rect::from_min_max(pos2(0.0, 40.0), pos2(800.0, 600.0)));
        let bg = Some(LayerId::new(Order::Background, Id::unique("root")));
        let area = Some(LayerId::new(Order::Middle, Id::unique("wall-toggle")));
        assert!(!over_egui(None, free, pos2(10.0, 100.0)));
        assert!(
            over_egui(area, free, pos2(10.0, 100.0)),
            "an area or window"
        );
        assert!(!over_egui(bg, free, pos2(10.0, 100.0)), "the free 3D view");
        assert!(
            over_egui(bg, free, pos2(10.0, 20.0)),
            "a top panel (editor bar)"
        );
    }

    #[test]
    fn replacing_the_house_saves_unsaved_edits_first() {
        let house = floorlight_house::from_ron_str(include_str!(
            "../../../../../examples/houses/minimal.ron"
        ))
        .unwrap();
        let mut e = Editor::new(&house, Vec2::new(800.0, 600.0));
        assert!(!save_before_replacing(None));
        assert!(!save_before_replacing(Some(&e)));
        e.dirty = true;
        assert!(save_before_replacing(Some(&e)));
    }

    /// P3.3.4: `?stats=1` shows the p95 of the last full window of frames, so an old
    /// slow frame does not stay in the number forever.
    #[test]
    fn frame_stats_roll_over_in_windows() {
        let mut ui = UiState::new(I18n::new("en"));
        ui.stats_window = Some(300);
        ui.record_frame_ms(80.0);
        for _ in 0..299 {
            ui.record_frame_ms(80.0);
        }
        for _ in 0..300 {
            ui.record_frame_ms(10.0);
        }
        assert!(ui.shown_stats().p95() < 11.0);
        assert_eq!(ui.shown_stats().count(), 300);
        let mut native = UiState::new(I18n::new("en"));
        for _ in 0..1000 {
            native.record_frame_ms(10.0);
        }
        assert_eq!(native.shown_stats().count(), 1000, "no window: all frames");
    }

    /// P3.3.1: the web host has a window before its GPU is ready (adapter requests are
    /// async). A frame requested in between must not use up the state's pending
    /// instance and wall updates, or the first real frame misses them.
    #[test]
    fn a_frame_without_gpu_keeps_pending_updates() {
        let (server, client) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), 16);
        let house = floorlight_house::from_ron_str(include_str!(
            "../../../../../examples/houses/minimal.ron"
        ))
        .unwrap();
        let geometry = floorlight_house::build_geometry(&house).unwrap();
        let state = AppState::new(floorlight_render::OrbitCamera::framing(
            house_bounds(&house).unwrap(),
        ));
        let mut shell = Shell::new(
            state,
            client,
            Scene {
                house,
                geometry,
                rev: 1,
            },
            UiState::new(I18n::new("en")),
        );
        let mut host = FakeHost::default();
        shell.set_window((800, 600), 1.0);
        server
            .send(ServerMsg::Snapshot {
                entities: vec![(EntityRef::new(SourceId(0), "light.demo"), light("off"))],
            })
            .unwrap();
        shell.wake(0, &mut host);
        assert!(!shell.redraw(16, &mut host), "nothing to draw on yet");
        let mut changes = Vec::new();
        shell.state.frame(32, 16.0, &mut changes);
        assert!(!changes.is_empty(), "the lamp's update is still pending");
        let mut slots = Vec::new();
        assert!(
            shell.state.views(32, &mut slots) || !slots.is_empty(),
            "the walls' first state is still pending"
        );
    }

    /// Phase 2 review I3: with `--touch-editor` or `--kiosk`, `E` never opens the full
    /// editor; the touch editor needs the PIN.
    #[test]
    fn e_key_respects_the_touch_lock() {
        use EditorKey::*;
        assert_eq!(editor_key_action(false, false, false), OpenFull);
        assert_eq!(editor_key_action(true, false, false), Close);
        assert_eq!(editor_key_action(false, true, false), OpenPad);
        assert_eq!(editor_key_action(true, true, false), Close);
        assert_eq!(
            editor_key_action(false, false, true),
            Nothing,
            "kiosk without touch editor"
        );
        assert_eq!(editor_key_action(false, true, true), OpenPad);
    }

    /// Phase 2 review M12: the import is reachable from the viewer, except on
    /// PIN-protected touch devices.
    #[test]
    fn viewer_import_needs_no_touch_lock() {
        assert!(viewer_import_allowed(false));
        assert!(
            !viewer_import_allowed(true),
            "touch editor: only through the PIN"
        );
    }

    fn minimal_shell() -> (floorlight_core::ServerEnd, Shell, FakeHost) {
        let (server, client) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), 16);
        let house = floorlight_house::from_ron_str(include_str!(
            "../../../../../examples/houses/minimal.ron"
        ))
        .unwrap();
        let geometry = floorlight_house::build_geometry(&house).unwrap();
        let state = AppState::new(floorlight_render::OrbitCamera::framing(
            house_bounds(&house).unwrap(),
        ));
        let mut shell = Shell::new(
            state,
            client,
            Scene {
                house,
                geometry,
                rev: 1,
            },
            UiState::new(I18n::new("en")),
        );
        let mut host = FakeHost::default();
        shell.set_window((1280, 720), 1.0);
        // Settle the initial frame and any initial wall cutaway animation.
        for i in 0..30 {
            shell.ui_pass_for_test(i * 33, &mut host);
        }
        (server, shell, host)
    }

    /// Owner decision E1 (2026-12-13): the extra heatmap source picked before a restart is
    /// stored in the device prefs and shown again on the next start.
    #[test]
    fn a_stored_extra_heat_source_is_shown_after_a_restart() {
        use crate::features::heat_sources::HeatSource;
        struct PrefsHost(FakeHost, DevicePrefs);
        impl Host for PrefsHost {
            fn request_redraw(&mut self) {
                self.0.request_redraw();
            }
            fn egui_input(&mut self) -> egui::RawInput {
                egui::RawInput::default()
            }
            fn egui_output(&mut self, _: egui::PlatformOutput) {}
            fn unix_ms(&self) -> u64 {
                0
            }
            fn save_conflict(&mut self, _: &str) -> Result<String, String> {
                Ok("conflict.ron".into())
            }
            fn prefs(&mut self) -> DevicePrefs {
                self.1.clone()
            }
            fn set_prefs(&mut self, prefs: &DevicePrefs) {
                self.1 = prefs.clone();
            }
        }
        let (_server, mut shell, _) = minimal_shell();
        let stored = DevicePrefs::parse_pairs("heatmap=power");
        assert_eq!(stored.heat_extra, Some(HeatSource::Power));
        let mut host = PrefsHost(FakeHost::default(), stored);
        shell.prefs = None; // a fresh start reads the prefs again
        shell.ui_pass_for_test(5_000, &mut host);
        assert_eq!(shell.source_heat.source(), Some(&HeatSource::Power));
        assert_eq!(shell.prefs.as_ref().map(|p| p.heatmap), Some(None));
        // the heatmap menu's built-in pick replaces it, and that is what gets stored
        let mut p = shell.prefs.clone().unwrap();
        assert!(p.set_heatmap("temperature"));
        shell.apply_overlays(None, None, p, 5_100, &mut host);
        assert_eq!(host.1.heatmap_value(), "temperature");
        assert_eq!(host.1.heat_extra, None);
    }

    /// P8.2.1: moving the pointer over the UI without dragging does not re-render the 3D scene.
    #[test]
    fn hover_does_not_render_scene() {
        let (_server, mut shell, mut host) = minimal_shell();
        let before = shell.scene_renders();
        assert!(before >= 1);
        shell.cursor_moved(Vec2::new(1240.0, 120.0), 2_000, &mut host);
        shell.ui_pass_for_test(2_016, &mut host);
        assert!(
            !shell.last_frame_rendered_scene(),
            "hover must reuse the scene cache"
        );
        assert_eq!(shell.scene_renders(), before);
    }

    /// P8.2.1: opening the detail panel when the stage is static does not re-render the scene.
    #[test]
    fn panel_open_does_not_render_scene_when_stage_static() {
        let (_server, mut shell, mut host) = minimal_shell();
        let lamp_id = shell.scene.house.floors[0].objects[0].id.clone();
        let before = shell.scene_renders();
        shell.ui.panel = Some(crate::DetailPanel::new(lamp_id));
        shell.ui_pass_for_test(2_000, &mut host);
        assert!(
            !shell.last_frame_rendered_scene(),
            "panel open must reuse the scene cache"
        );
        assert_eq!(shell.scene_renders(), before);
    }

    /// Circles with an accent stroke of the selected lamp's ring width.
    fn accent_rings(ctx: &egui::Context, out: &egui::FullOutput) -> usize {
        fn walk(s: &egui::Shape, accent: egui::Color32, n: &mut usize) {
            match s {
                egui::Shape::Circle(c)
                    if c.stroke.color == accent
                        && (c.stroke.width - crate::overlay::lamps::SELECTED_RING_PX).abs()
                            < 0.01 =>
                {
                    *n += 1
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, accent, n)),
                _ => {}
            }
        }
        let accent = crate::ds::tokens(ctx).accent;
        let mut n = 0;
        for c in &out.shapes {
            walk(&c.shape, accent, &mut n);
        }
        n
    }

    /// Preview 5: lamp markers, callout leaders and anchor dots lie under every callout
    /// pill (they were painted on top and covered callout text).
    #[test]
    fn markers_and_anchors_lie_under_the_callouts() {
        let (_server, mut shell, mut host) = minimal_shell();
        for i in 0..3 {
            shell.ui_pass_for_test(2_000 + i * 16, &mut host);
        }
        let order: Vec<egui::LayerId> = shell.egui_ctx().memory(|m| m.layer_ids().collect());
        let under = egui::LayerId::new(egui::Order::Background, crate::overlay::underlay_id());
        let at = order
            .iter()
            .position(|l| *l == under)
            .expect("the underlay is an area");
        let callouts: Vec<usize> = shell
            .overlays
            .shown()
            .iter()
            .map(|p| {
                let id = egui::LayerId::new(egui::Order::Background, crate::overlay::area_id(p.id));
                order
                    .iter()
                    .position(|l| *l == id)
                    .expect("shown overlay has an area")
            })
            .collect();
        assert!(!callouts.is_empty(), "the minimal house shows overlays");
        assert!(callouts.iter().all(|c| *c > at), "{at} vs {callouts:?}");
    }

    /// P8.2.4: lamps are marked with a dot; the selected one gets the accent ring.
    #[test]
    fn selected_lamp_has_accent_ring() {
        let (_server, mut shell, mut host) = minimal_shell();
        let out = shell.ui_pass_for_test(2_000, &mut host);
        assert_eq!(accent_rings(shell.egui_ctx(), &out), 0, "nothing selected");
        let lamp_id = shell.scene.house.floors[0].objects[0].id.clone();
        shell.ui.panel = Some(crate::DetailPanel::new(lamp_id));
        let out = shell.ui_pass_for_test(2_033, &mut host);
        assert_eq!(accent_rings(shell.egui_ctx(), &out), 1, "the lamp's ring");
    }

    /// P8.2.1: orbiting the camera triggers a fresh 3D scene render.
    #[test]
    fn camera_move_renders_scene() {
        let (_server, mut shell, mut host) = minimal_shell();
        let before = shell.scene_renders();
        shell.state.camera.orbit(40.0, 0.0);
        shell.ui_pass_for_test(2_000, &mut host);
        assert!(
            shell.last_frame_rendered_scene(),
            "camera move must render the scene"
        );
        assert_eq!(shell.scene_renders(), before + 1);
    }
}
