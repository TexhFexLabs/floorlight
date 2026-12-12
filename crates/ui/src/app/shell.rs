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
    /// The extra heatmap source picked in the heatmap menu (this session; ADR 0067).
    pub heat_extra: Option<crate::features::heat_sources::HeatSource>,
    /// The heatmap menu changed [`UiState::heat_extra`].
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
            heat_extra: None,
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

    /// Sets up the surface and the renderers once the host has a window and a device.
    /// `window_size` is in physical pixels.
    pub fn attach_gfx(
        &mut self,
        gpu: GpuContext,
        surface: wgpu::Surface<'static>,
        window_size: (u32, u32),
        scale: f64,
        host: &mut dyn Host,
    ) {
        self.window_size = window_size;
        self.scale = scale;
        if window_size.0 > 0 && window_size.1 > 0 {
            self.state
                .camera
                .set_aspect(window_size.0 as f32 / window_size.1 as f32);
        }
        let max = gpu.device.limits().max_texture_dimension_2d;
        let (fw, fh) = fit_surface(window_size, max);
        let caps = surface.get_capabilities(&gpu.adapter);
        // a WebGPU canvas has no sRGB format: draw through an sRGB view of it
        let (format, view_formats) =
            floorlight_render::gpu::surface_formats(gpu.color_format, &caps.formats);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: fw.max(1),
            height: fh.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats,
        };
        if window_size.0 > 0 && window_size.1 > 0 {
            surface.configure(&gpu.device, &config);
        } else {
            self.suspended = true;
        }
        let mut renderer = Renderer::new(
            &gpu,
            gpu.color_format,
            (config.width, config.height),
            self.palette,
        );
        let objects = object_instances(&self.scene.house, &self.palette);
        renderer.set_house(&gpu, &self.scene.geometry, &objects);
        apply_sun(
            &mut renderer,
            &gpu,
            &self.scene.house,
            self.state.replica.sun(),
        );
        let egui = egui_wgpu::Renderer::new(
            &gpu.device,
            gpu.color_format,
            egui_wgpu::RendererOptions::default(),
        );
        self.gfx = Some(Gfx {
            surface,
            config,
            gpu,
            renderer,
            egui,
            backdrop: None,
            backdrop_rev: 0,
            glass: Vec::new(),
            blur_regions: Default::default(),
        });
        // a new renderer starts at its defaults: apply the quality preference again
        self.quality_pref = None;
        self.scene_dirty = true;
        self.last_camera = None;
        self.last_desaturation = -1.0;
        self.request_redraw();
        if std::mem::take(&mut self.ui.start_in_editor) {
            let mut e = Editor::new(&self.scene.house, self.viewport());
            e.dirty = true;
            self.editor = Some(e);
            self.ui.set_page(Page::Editor);
            self.ui.dashboard.switch_page(Page::Editor);
        }
        self.flush(host);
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

    /// Draws one frame. Returns whether a frame was presented.
    pub fn redraw(&mut self, now_ms: u64, host: &mut dyn Host) -> bool {
        // no GPU yet (the web host requests it asynchronously): keep every pending update
        // for the first real frame
        if self.suspended || self.gfx.is_none() {
            return false;
        }
        // Nothing drawn on a lost device shows any more (Q-RENDER-1). The loss is seen on
        // the next frame, which any state change or input asks for.
        if self.gfx.as_ref().is_some_and(|g| g.gpu.health.is_lost()) {
            if !self.gpu_recovery_asked && gpu_recovery_due(self.first_frame_ms, now_ms) {
                self.gpu_recovery_asked = true;
                tracing::error!("GPU device lost: reloading");
                if !host.reload_page() {
                    host.restart();
                }
            }
            return false;
        }
        self.first_frame_ms.get_or_insert(now_ms);
        // After an idle pause the first frame advances time by one nominal frame, not by
        // the length of the pause (inertia would jump otherwise).
        let dt_ms = match self.last_frame_ms {
            Some(t) if self.animating => now_ms.saturating_sub(t) as f32,
            _ => 1000.0 / 60.0,
        }
        .min(100.0);
        self.last_frame_ms = Some(now_ms);
        let FramePrep {
            needs,
            show_overlays,
            prefs,
            camera,
            grey,
            heat_upload,
            sun,
            ..
        } = self.prepare_frame(now_ms, dt_ms, host);
        let mut new_prefs = prefs;
        // where Auto stepped to is this device's next start (ADR 0065)
        if let Some(step) = self.auto_save.take() {
            new_prefs.auto_step = Some(step);
        }
        let touch = host.touch_device();
        let mut overlay_open = None;
        let mut overlay_dashboard = None;
        let Some(g) = &mut self.gfx else { return false };
        if self.quality_pref != Some(prefs.quality) {
            self.quality_pref = Some(prefs.quality);
            let level = match prefs.quality {
                floorlight_render::Quality::Auto => {
                    floorlight_render::auto_level(g.gpu.info.backend, &g.gpu.info.name, touch)
                }
                // Ultra is desktop-only (ADR 0045): a config naming it on the web or a
                // kiosk gets High
                floorlight_render::Quality::Ultra
                    if cfg!(target_arch = "wasm32") || self.ui.kiosk =>
                {
                    floorlight_render::Quality::High
                }
                q => q,
            };
            self.quality_resolution = 1.0;
            self.auto_quality = None;
            let mut level = level;
            if prefs.quality == floorlight_render::Quality::Auto {
                // the stored step, never above what Auto picks here
                let start = super::quality::auto_start(level, prefs.auto_step);
                level = start.level;
                self.quality_resolution = start.resolution;
                self.auto_quality = Some(super::quality::AutoQuality::new(start, touch));
            } else if prefs.auto_step.is_some() {
                // a level picked by hand: Auto starts afresh when it is chosen again
                new_prefs.auto_step = None;
            }
            self.quality_step = Some(level);
        }
        // the first frames run before egui knows the display scale, and a window can move
        // to another screen: the DPR cap must follow (ADR 0065)
        let ppp = self.egui_ctx.pixels_per_point();
        if self.quality_step.is_none()
            && let Some((level, at)) = self.quality_applied
            && (at - ppp).abs() > 1e-3
        {
            self.quality_step = Some(level);
        }
        if let Some(level) = self.quality_step.take() {
            self.quality_applied = Some((level, ppp));
            tracing::info!(quality = level.as_str(), "quality");
            // Auto tunes its levels to the adapter (ADR 0049); a hand-picked level does not
            let settings = if self.auto_quality.is_some() {
                floorlight_render::QualitySettings::auto(level, &g.gpu.info.name)
            } else {
                floorlight_render::QualitySettings::of(level)
            }
            // Ultra supersamples less on HiDPI screens (ADR 0045); Mobile and Low cap the
            // effective DPR, and Auto's dynamic resolution goes below Low (ADR 0065)
            .for_display(self.egui_ctx.pixels_per_point())
            .with_resolution(self.quality_resolution);
            g.renderer.set_quality(&g.gpu, settings);
            self.ui.hud.quality = level.as_str();
        }
        // the effective DPR of the 3D scene, for measuring on phones (ADR 0065)
        self.ui.hud.render_dpr = self.egui_ctx.pixels_per_point()
            * g.renderer.render_size().0 as f32
            / g.renderer.size().0.max(1) as f32;
        // register, update or drop the blurred backdrop texture with egui (P8.2.2, D13)
        let b_rev = g.renderer.backdrop_revision();
        if b_rev != g.backdrop_rev {
            g.backdrop_rev = b_rev;
            match (g.backdrop, g.renderer.backdrop_view()) {
                (Some(id), Some(view)) => {
                    g.egui.update_egui_texture_from_wgpu_texture(
                        &g.gpu.device,
                        view,
                        wgpu::FilterMode::Linear,
                        id,
                    );
                }
                (None, Some(view)) => {
                    let id = g.egui.register_native_texture(
                        &g.gpu.device,
                        view,
                        wgpu::FilterMode::Linear,
                    );
                    g.backdrop = Some(id);
                }
                (Some(id), None) => {
                    g.egui.free_texture(&id);
                    g.backdrop = None;
                }
                (None, None) => {}
            }
            crate::ds::surfaces::set_backdrop(
                &self.egui_ctx,
                crate::ds::surfaces::BackdropTex(g.backdrop),
            );
        }
        if heat_upload {
            match self.source_heat.field_mut() {
                Some(f) => g.renderer.set_heat_field(&g.gpu, Some(f)),
                None => g.renderer.set_heat_field(&g.gpu, self.heat.field_mut()),
            }
        }
        // the sun (P5.2.2): shading, and the shadow map follows moving leaves
        if let Some(sun) = sun {
            apply_sun(&mut g.renderer, &g.gpu, &self.scene.house, sun);
        }
        if needs.leaves_moved {
            g.renderer.invalidate_shadow();
        }
        g.renderer.update_instances(&g.gpu, &self.changes);
        g.renderer.set_slot_states(&g.gpu, &self.slot_changes);
        let grid_elev = self
            .state
            .active_floor()
            .and_then(|i| self.scene.house.floors.get(i))
            .or_else(|| self.scene.house.floors.first())
            .map_or(0.0, |f| f.elevation);
        g.renderer.set_grid_elevation(&g.gpu, grid_elev);
        // the editor's plan is calm: no lamp glow (preview 4)
        let plan_view = self
            .editor
            .as_ref()
            .is_some_and(|e| e.view == EditorView::Plan);
        g.renderer.set_glow(!plan_view);
        // greyed out while disconnected (P2.1.6); a no-op unless the state changed
        g.renderer.set_desaturation(&g.gpu, grey);
        let (status, texture) = match g.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) => (AcquireStatus::Success, Some(t)),
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => (AcquireStatus::Suboptimal, Some(t)),
            wgpu::CurrentSurfaceTexture::Timeout => (AcquireStatus::Timeout, None),
            wgpu::CurrentSurfaceTexture::Occluded => (AcquireStatus::Occluded, None),
            wgpu::CurrentSurfaceTexture::Outdated => (AcquireStatus::Outdated, None),
            wgpu::CurrentSurfaceTexture::Lost => (AcquireStatus::Lost, None),
            wgpu::CurrentSurfaceTexture::Validation => (AcquireStatus::Validation, None),
        };
        let mut panel_out = None;
        let mut presented = false;
        match (acquire_action(status, self.surface_retries), texture) {
            (AcquireAction::Draw | AcquireAction::DrawThenReconfigure, Some(frame)) => {
                self.surface_retries = 0;
                let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
                    format: Some(g.gpu.color_format),
                    ..Default::default()
                });
                let scene = if needs.scene {
                    let cmd = g.renderer.render(&g.gpu, &camera);
                    self.scene_dirty = false;
                    self.last_camera = Some(camera);
                    self.last_desaturation = grey;
                    Some(cmd)
                } else {
                    None
                };
                self.last_frame_rendered_scene = needs.scene;
                let (egui_cmds, repaint, panel) = draw_egui(
                    g,
                    &self.egui_ctx,
                    &view,
                    &mut self.ui,
                    EguiFrame {
                        app: &self.state,
                        house: &self.scene.house,
                        house_rev: self.scene.rev,
                        editor: self.editor.as_mut(),
                        now_ms,
                        overlays: show_overlays.then_some(&self.overlays),
                        overlay_memory: &mut self.overlay_memory,
                        overlay_cmds: &mut self.overlay_cmds,
                        overlay_open: &mut overlay_open,
                        overlay_dashboard: &mut overlay_dashboard,
                        prefs: &mut new_prefs,
                        artwork: &mut self.artwork,
                        heat_sources: self.heat.sources(),
                        heat_entries: &self.heat_entries,
                        heat_rooms: self.heat.values(),
                        presence: show_overlays.then_some(&mut self.presence),
                    },
                    self.window_size,
                    host,
                );
                panel_out = panel;
                g.gpu.queue.submit(scene.into_iter().chain(egui_cmds));
                self.egui_repaint_at =
                    repaint.map(|d| now_ms + u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
                host.pre_present();
                g.gpu.queue.present(frame);
                if status == AcquireStatus::Suboptimal {
                    g.surface.configure(&g.gpu.device, &g.config);
                }
                presented = true;
                if self.animating || self.egui_repaint_at.is_some_and(|t| t <= now_ms) {
                    self.egui_repaint_at = None;
                    self.redraw = true;
                }
            }
            (AcquireAction::Reconfigure, _) => {
                self.scene_dirty |= needs.scene;
                self.surface_retries += 1;
                g.surface.configure(&g.gpu.device, &g.config);
                self.redraw = true;
            }
            (AcquireAction::Recreate, _) => {
                self.scene_dirty |= needs.scene;
                self.surface_retries += 1;
                match host.recreate_surface(&g.gpu.instance) {
                    Some(s) => {
                        g.surface = s;
                        g.surface.configure(&g.gpu.device, &g.config);
                        self.redraw = true;
                    }
                    None => tracing::error!("cannot recreate the surface"),
                }
            }
            (action, _) => {
                self.scene_dirty |= needs.scene;
                tracing::debug!(?status, ?action, "frame skipped");
            }
        }
        self.finish_frame(
            panel_out,
            overlay_open,
            overlay_dashboard,
            new_prefs,
            now_ms,
            host,
        );
        presented
    }

    /// The CPU half of a frame before the GPU and egui run: heatmap, theme, state, views
    /// and overlay layout.
    fn prepare_frame(&mut self, now_ms: u64, dt_ms: f32, host: &mut dyn Host) -> FramePrep {
        if self.prefs.is_none() {
            // the first frame: this device's keyboard preference and identity too (P6.3.1, P8.3.3)
            let d = host.device_settings();
            self.ui.osk_mode = d.osk;
            self.ui.media_bar.settings = d.media.clone();
            self.ui.quick_bar.choice = d.quick.clone();
            self.ui.device_name_setting = d.device_name;
            self.default_view = d.default_view;
            self.location_room = d.location_room;
            self.set_ui_scale(d.ui_scale);
            self.ui.alerts.show = d.alert_show;
            self.set_hidden_ids(&d.hidden_floors, &d.hidden_rooms);
            self.refresh_room_first();
            self.start_view();
            // the kept theme choice, so the first palette is this device's (no flash)
            self.state.set_theme_choice(d.theme);
            self.ui.process = host.process_info();
        }
        let prefs = *self.prefs.get_or_insert_with(|| host.prefs());
        // this device's profile from the hub (phase 10): never per frame, only on change
        if self.state.replica.profile_rev() != self.profile_seen {
            self.profile_seen = self.state.replica.profile_rev();
            self.on_profile(host);
        }
        self.device_do(now_ms, host);
        // the editor shows hidden floors and rooms; the viewer does not (P10.6.3)
        if self.editor.is_some() != self.hidden_in_editor {
            self.rebind_if_hidden_changed();
        }
        if self.state.replica.profile_conflicts() != self.conflicts_seen {
            self.conflicts_seen = self.state.replica.profile_conflicts();
            let text = self.ui.i18n.t("profile-conflict").into_owned();
            self.ui.notice_text = Some((text, now_ms + 6_000));
        }
        let prefs = self.prefs.unwrap_or(prefs);
        // the motion preference applies at once, in every frame path (P8.6.3)
        let motion = crate::ds::motion::effective(prefs.motion, prefs.quality);
        crate::ds::set_motion(&self.egui_ctx, motion);
        // camera flights follow it too: 450 ms ease-in-out, a cut when Reduced (P8.8.3)
        self.state
            .camera
            .set_fly_ms(crate::ds::motion::fly_ms(motion));
        // the heatmap follows the preference; its rooms follow their sensors (never per
        // frame: only when a bound value changed)
        if self.sensor_kinds_changed() {
            self.rebuild_overlays();
            self.heat_stale = true;
            self.heat_entries =
                crate::features::heat_sources::discover(&self.scene.house, &self.state.replica);
            self.ui.heat_extra_changed = self.ui.heat_extra.is_some();
        }
        // an extra heatmap source (power, signal strength, …) replaces the built-in one
        let extra = self.ui.heat_extra.clone().filter(|_| self.editor.is_none());
        if std::mem::take(&mut self.ui.heat_extra_changed)
            || self.source_heat.source() != extra.as_ref()
        {
            self.source_heat.configure(
                &self.scene.house,
                extra,
                &self.state.replica,
                &mut self.state.policy,
            );
        } else {
            self.source_heat.apply_changes(
                &self.scene.house,
                &self.state.replica,
                self.state.dirty_bound(),
            );
        }
        let heat = prefs.heatmap.filter(|_| self.editor.is_none());
        if self.heat_stale || self.heat.value() != heat {
            self.heat_stale = false;
            self.heat.configure(
                &self.scene.house,
                heat,
                &self.state.replica,
                &mut self.state.policy,
            );
        } else {
            self.heat.apply_changes(
                &self.scene.house,
                &self.state.replica,
                self.state.dirty_bound(),
            );
        }
        // a theme switch (P5.3.1): new themes, a new mode or a day/night flip under Auto
        let theme_changed = if let Some(theme) = self.state.take_theme() {
            self.apply_theme(&theme);
            true
        } else {
            false
        };
        let source_upload = self.source_heat.take_upload();
        let heat_upload = self.heat.take_upload() || source_upload;
        let sun = self.state.take_sun();
        self.changes.clear();
        // the stage beside the docked panel, from the last UI pass (design §5.2)
        self.state.camera.set_stage_target(self.ui.stage);
        let mut needs = self.state.frame(now_ms, dt_ms, &mut self.changes);
        self.slot_changes.clear();
        // the editor's plan view shows every wall at full height
        let plan = self
            .editor
            .as_ref()
            .is_some_and(|e| e.view == EditorView::Plan);
        let mode = if plan {
            floorlight_render::views::WallMode::AllHigh
        } else {
            self.ui.wall_mode
        };
        self.state.set_wall_mode(mode);
        // the plan view looks down on the walls: never under a roof
        self.state.set_roofs(prefs.roof && !plan);
        let exploded = self.ui.exploded && self.editor.is_none();
        if exploded != self.state.exploded() {
            self.state.set_exploded(exploded);
        }
        let walls = self.state.views(now_ms, &mut self.slot_changes);
        self.animating = needs.keep_animating || walls;
        self.spin_wake_at = needs.spinning.then_some(now_ms + SPIN_FRAME_MS);

        let viewport = self.viewport();
        let size = self.gfx.as_ref().map_or(
            (self.window_size.0.max(1), self.window_size.1.max(1)),
            |g| (g.config.width, g.config.height),
        );
        let camera = match &self.editor {
            Some(e) if e.view == EditorView::Plan => {
                let f = self.scene.house.floors.get(e.floor);
                let (elev, top) = f.map_or((0.0, 3.0), |f| (f.elevation, f.elevation + f.height));
                e.plan.uniform(viewport, size, elev, top)
            }
            _ => self.state.camera.uniform(size),
        };
        let grey = if self.state.controls_enabled() {
            0.0
        } else {
            1.0
        };
        let quality_changed =
            self.quality_pref != Some(prefs.quality) || self.quality_step.is_some();
        needs.scene |= self.scene_dirty
            || theme_changed
            || heat_upload
            || sun.is_some()
            || !self.slot_changes.is_empty()
            || walls
            || self.last_camera.as_ref() != Some(&camera)
            || (grey - self.last_desaturation).abs() > f32::EPSILON
            || quality_changed;

        let show_overlays = self.editor.is_none() && self.ui.page == Page::Scene3d;
        // presence is drawn with the overlays only (review M2)
        self.state.set_presence_drawn(show_overlays);
        if show_overlays {
            // room tags lie along their back wall unless the walls are low (U38)
            self.overlays
                .set_walls_low(self.ui.wall_mode == floorlight_render::views::WallMode::AllLow);
            self.overlays.update(
                &self.state.camera,
                viewport,
                OverlayView {
                    replica: &self.state.replica,
                    density: prefs.marker_density,
                    active_floor: self.state.active_floor(),
                    exploded,
                    max_dist: OVERLAY_MAX_DIST_M,
                    label_dist: prefs.room_label_dist_m,
                },
            );
        }
        // nothing on an overlay is visible in the editor or on the dashboard page
        if show_overlays {
            self.state.overlays_shown(&self.overlays);
        } else {
            self.state.policy.clear_visible(super::redraw::Vis::OVERLAY);
        }
        for (key, size, rgba) in self.state.take_artwork() {
            self.artwork.insert(&self.egui_ctx, key, size, &rgba);
        }
        self.prepare_underlays();
        for (entity, size, rgb, taken) in self.state.take_camera() {
            self.ui
                .cameras
                .insert(&self.egui_ctx, entity, size, &rgb, taken);
        }
        if !self.state.controls_enabled() {
            // unanswered requests are asked for again after the reconnect
            self.artwork.forget_requests();
            self.ui.dashboard.forget_history_request();
        }
        FramePrep {
            needs,
            _viewport: viewport,
            show_overlays,
            prefs,
            camera,
            grey,
            heat_upload,
            sun,
        }
    }

    /// What a frame does after egui ran: panel and overlay actions, editor commands,
    /// requests to the core host.
    fn finish_frame(
        &mut self,
        panel_out: Option<PanelOutput>,
        overlay_open: Option<floorlight_house::ObjectId>,
        overlay_dashboard: Option<Box<str>>,
        new_prefs: DevicePrefs,
        now_ms: u64,
        host: &mut dyn Host,
    ) {
        if let Some(out) = panel_out {
            self.apply_panel(out, now_ms);
        }
        if let Some(id) = self.ui.trigger_request.take()
            && let Some(cmd) = crate::devices::trigger_command(&id)
            && self.state.send_command(cmd, &self.client, now_ms)
        {
            self.request_redraw();
        }
        if let Some(object) = self.ui.confirm_done.take()
            && self.state.confirm_tap(&object, &self.client, now_ms)
        {
            self.request_redraw();
        }
        self.apply_overlays(overlay_open, overlay_dashboard, new_prefs, now_ms, host);
        for entity in self.artwork.take_wanted() {
            if let Err(e) = self.client.send(ClientMsg::GetArtwork { entity }) {
                tracing::warn!(error = %e, "artwork request could not be queued");
            }
        }
        self.ask_camera(now_ms);
        self.finish_underlays(host);
        self.state
            .panel_shown(self.ui.panel.as_ref().map(|p| &p.object));
        if let Some(target) = self.ui.palette_pick.take() {
            self.run_palette(target, now_ms, host);
        }
        match self.ui.alert_action.take() {
            Some(crate::alerts_ui::AlertAction::Dashboard(server)) => {
                self.open_dashboard(&server, host);
            }
            Some(crate::alerts_ui::AlertAction::Object(id)) => {
                if self.ui.page != Page::Scene3d {
                    self.navigate_to(Page::Scene3d, now_ms, host);
                }
                let object = floorlight_house::ObjectId(id.clone());
                if self.state.focus_object(&self.scene.house, &object) {
                    self.ui.panel = Some(crate::DetailPanel::new(object));
                } else if let Some(contact) = self.state.focus_opening(&self.scene.house, &id) {
                    // a door or window: its info card (P8.4.4)
                    self.ui.info_card = Some(crate::info_card::InfoTarget::Contact(contact));
                }
                self.request_redraw();
            }
            None => {}
        }
        match self.ui.list_action.take() {
            Some(crate::lists::ListAction::Focus(id)) => {
                if self.ui.page == Page::List {
                    self.navigate_to(Page::Scene3d, now_ms, host);
                }
                self.state.focus_object(&self.scene.house, &id);
                self.ui.panel = Some(crate::DetailPanel::new(id));
                self.request_redraw();
            }
            Some(crate::lists::ListAction::RequestEntities) => {
                self.state.request_entities(&self.client);
            }
            Some(crate::lists::ListAction::Toggle(e)) => {
                // the list's inline switch (P8.6.4)
                self.palette_toggle(&e, now_ms);
                self.request_redraw();
            }
            Some(crate::lists::ListAction::Assign(entity)) => {
                let house = &self.scene.house;
                if let Some(e) = self.editor.as_mut()
                    && let Some(o) = e.selected_object(house)
                {
                    let cmd = floorlight_house::edit::EditCommand::SetEntity {
                        floor: house.floors[e.floor].id.clone(),
                        target: floorlight_house::edit::EntityTarget::Object(o.id.clone()),
                        entity: Some(floorlight_house::Entity::from_ref(&entity)),
                    };
                    e.pending.push(cmd);
                    self.request_redraw();
                }
            }
            None => {}
        }
        self.request_panel_history();
        self.request_card_history();
        let pending: Vec<_> = self
            .editor
            .as_mut()
            .map(|e| std::mem::take(&mut e.pending))
            .unwrap_or_default();
        for cmd in pending {
            self.apply_edit(cmd);
        }
        if let Some(redo) = self.ui.editor_undo.take() {
            self.editor_undo(redo);
        }
        if std::mem::take(&mut self.ui.editor_save) && self.editor.is_some() {
            self.save_house();
            self.request_redraw();
        }
        if std::mem::take(&mut self.ui.import_request) {
            host.pick_import();
            self.request_redraw();
        }
        if let Some(result) = host.take_import() {
            self.adopt_import(result, now_ms);
        }
        self.apply_pending_link(now_ms, host);
        if let Some(target) = self.ui.page_request.take() {
            self.navigate_to(target, now_ms, host);
        }
        // an open media player's panel wants its sound settings (P8.G.5)
        if let Some(p) = &self.ui.panel
            && let Some((id, _, kind)) = self.state.panel_target(&p.object)
            && kind.id() == "media"
        {
            let id = id.clone();
            self.state.ask_device_controls(&id, &self.client);
        }
        if let Some(action) = self.ui.leave_editor_action.take() {
            match action {
                LeaveEditorAction::SaveAndLeave(target) => {
                    self.save_house();
                    self.editor = None;
                    self.touch_lock.lock();
                    self.ui.leave_editor_prompt = None;
                    self.navigate_to(target, now_ms, host);
                }
                LeaveEditorAction::DiscardAndLeave(target) => {
                    let mut touched = Vec::new();
                    if let Some(e) = &mut self.editor {
                        while let Some(floors) = e.undo(&mut self.scene.house) {
                            touched.extend(floors);
                        }
                    }
                    if !touched.is_empty() {
                        self.rebuild_scene(&touched);
                    }
                    self.editor = None;
                    self.touch_lock.lock();
                    self.ui.leave_editor_prompt = None;
                    self.navigate_to(target, now_ms, host);
                }
            }
        }
        if let Some(theme_name) = self.ui.theme_pick_request.take() {
            self.apply_theme_pick(&theme_name, host);
        }
        self.settings_actions(host);
        self.leave_answer(now_ms, host);
        self.report_unsaved(host);
        if let Some(a) = self.ui.devices_action.take() {
            use crate::panels::devices::DevicesAction;
            let msgs = match a {
                // the paired devices (pairing tokens) and every device's profile (P10.5.4)
                DevicesAction::Refresh => vec![ClientMsg::ListDevices, ClientMsg::ListProfiles],
                DevicesAction::Revoke(id) => vec![ClientMsg::RevokeDevice { id }],
                DevicesAction::IssueCode(role) => vec![ClientMsg::IssueCode { role }],
                DevicesAction::Open(key) => vec![ClientMsg::GetProfile { target: Some(key) }],
                DevicesAction::Remove(target) => vec![
                    ClientMsg::DeviceAction {
                        target,
                        action: floorlight_protocol::DeviceActionKind::Remove,
                    },
                    ClientMsg::ListProfiles,
                ],
            };
            for msg in msgs {
                if let Err(e) = self.client.send(msg) {
                    tracing::warn!(error = %e, "device request could not be queued");
                }
            }
        }
        if let Some(a) = self.ui.hub_settings_action.take() {
            use crate::panels::hub_settings::HubSettingsAction;
            let msg = match a {
                HubSettingsAction::Refresh => ClientMsg::GetHubSettings,
                HubSettingsAction::Save(s) => ClientMsg::SetHubSettings(s),
                HubSettingsAction::SetCredentials { url, token } => ClientMsg::SetHaCredentials {
                    url: url.into(),
                    token: floorlight_protocol::Secret(token.into()),
                },
                HubSettingsAction::SelectHouse(stem) => {
                    ClientMsg::SelectHouse { stem: stem.into() }
                }
            };
            if let Err(e) = self.client.send(msg) {
                tracing::warn!(error = %e, "settings request could not be queued");
            }
        }
        if let Some(a) = self.ui.dashboard_setup_action.take() {
            use crate::dashboard::setup::DashboardSetupAction;
            match a {
                DashboardSetupAction::RefreshEntities => {
                    self.state.request_entities(&self.client);
                }
                DashboardSetupAction::Save(d) => {
                    if let Err(e) = self.client.send(ClientMsg::SetDashboards(d)) {
                        tracing::warn!(error = %e, "dashboards save could not be queued");
                    }
                }
            }
        }
        self.sync_dashboard();
        if let Some(cam) = self.ui.camera_action.take() {
            use crate::scene_chrome::CameraAction;
            match cam {
                CameraAction::ZoomIn => self.state.camera.zoom_step(1),
                CameraAction::ZoomOut => self.state.camera.zoom_step(-1),
                CameraAction::North => self.state.camera.face_north(),
                CameraAction::Home => {
                    let floor = self.state.active_floor().unwrap_or(0);
                    let pose =
                        super::state::home_pose(&self.scene.house, floor).unwrap_or_else(|| {
                            floorlight_render::OrbitCamera::framing(
                                super::state::bounds_or_default(&self.scene.house),
                            )
                            .pose()
                        });
                    self.state.camera.animate_home(pose);
                }
            }
            self.request_redraw();
        }
        if let Some(on) = self.ui.media_show_request.take() {
            self.set_media_show(on, host);
        }
        if let Some(i) = self.ui.view_choice.take()
            && let Some(v) = self.scene.house.views.get(i)
        {
            self.state.camera.animate_to(super::state::view_pose(v));
            self.request_redraw();
        }
        if let Some((name, home)) = self.ui.view_save_done.take()
            && let Some(e) = &self.editor
            && let Some(floor) = self.scene.house.floors.get(e.floor)
        {
            let p = self.state.camera.pose();
            let view = floorlight_house::View {
                name: name.trim().to_owned(),
                floor: floor.id.clone(),
                target: (p.target.x, p.target.y, p.target.z),
                yaw: p.yaw_deg,
                pitch: p.pitch_deg,
                dist: p.distance,
                home: false,
            };
            let mut cmds = vec![floorlight_house::edit::EditCommand::SaveView { view }];
            if home {
                cmds.push(floorlight_house::edit::EditCommand::SetHomeView {
                    floor: floor.id.clone(),
                    name: name.trim().to_owned(),
                });
            }
            self.apply_edit(floorlight_house::edit::EditCommand::Batch(cmds));
        }
        if let Some(req) = self.ui.touch_request.take() {
            self.touch_request(req, now_ms, host);
        }
        if let Some(choice) = self.ui.floor_request.take() {
            if let Some(e) = &mut self.editor {
                if let Some(i) = choice {
                    e.floor = i;
                    e.selection = None;
                    e.wall = Default::default();
                }
                self.state.set_active_floor(Some(e.floor));
            } else {
                self.state.set_active_floor(choice);
                if let Some(pose) =
                    choice.and_then(|i| super::state::home_pose(&self.scene.house, i))
                {
                    self.state.camera.animate_home(pose);
                }
            }
            self.request_redraw();
        }
        self.flush(host);
    }

    /// Runs the egui half of a frame without a GPU (tests): the same UI, panel and action
    /// handling as [`Shell::redraw`], nothing painted.
    #[doc(hidden)]
    pub fn ui_pass_for_test(&mut self, now_ms: u64, host: &mut dyn Host) -> egui::FullOutput {
        let dt_ms = 1000.0 / 60.0;
        self.last_frame_ms = Some(now_ms);
        let FramePrep {
            needs,
            show_overlays,
            prefs,
            camera,
            grey,
            ..
        } = self.prepare_frame(now_ms, dt_ms, host);
        self.quality_pref = Some(prefs.quality);
        self.quality_step = None;
        if needs.scene {
            self.scene_dirty = false;
            self.last_camera = Some(camera);
            self.last_desaturation = grey;
            self.scene_renders_no_gfx += 1;
        }
        self.last_frame_rendered_scene = needs.scene;
        let mut new_prefs = prefs;
        let mut overlay_open = None;
        let mut overlay_dashboard = None;
        let raw = host.egui_input();
        let info = UiInfo {
            rss: None,
            gpu_bytes: 0,
            background: [0.0, 0.0, 0.0, 1.0],
            unix_ms: host.unix_ms(),
        };
        let (mut full, panel_out) = build_ui(
            &self.egui_ctx,
            raw,
            &mut self.ui,
            EguiFrame {
                app: &self.state,
                house: &self.scene.house,
                house_rev: self.scene.rev,
                editor: self.editor.as_mut(),
                now_ms,
                overlays: show_overlays.then_some(&self.overlays),
                overlay_memory: &mut self.overlay_memory,
                overlay_cmds: &mut self.overlay_cmds,
                overlay_open: &mut overlay_open,
                overlay_dashboard: &mut overlay_dashboard,
                prefs: &mut new_prefs,
                artwork: &mut self.artwork,
                heat_sources: self.heat.sources(),
                heat_entries: &self.heat_entries,
                heat_rooms: self.heat.values(),
                presence: show_overlays.then_some(&mut self.presence),
            },
            info,
            host,
        );
        // no GPU: the font atlas upload is dropped on purpose
        full.textures_delta.clear();
        self.finish_frame(
            panel_out,
            overlay_open,
            overlay_dashboard,
            new_prefs,
            now_ms,
            host,
        );
        full
    }

    /// A new profile of this device (phase 10, ADR 0054): a 1.1 device uploads its own
    /// settings once, settings saved while the hub was away are sent now, and the
    /// resolved settings are applied and kept locally (so the next start shows them at
    /// once, before the hub answers).
    fn on_profile(&mut self, host: &mut dyn Host) {
        use crate::app::profile;
        let Some((key, view)) = self.state.replica.profile() else {
            return;
        };
        let (key, mut view) = (key.copied(), view.clone());
        let mut local = host.device_settings();
        // every answer to a profile write is a profile
        self.profile_in_flight = false;
        if key.is_some() {
            if let Some((pending, edits)) = self.pending_profile.take() {
                // onto the profile the hub just sent, so edits an admin made meanwhile do
                // not turn the offline save into a conflict (Q-UI-1)
                let own = match &edits {
                    Some(e) => profile::apply_edits(&view, e),
                    None => profile::own_layer(&view, &pending),
                };
                self.send(ClientMsg::SetProfile {
                    target: None,
                    house: view.house.clone(),
                    own: own.clone(),
                    base_rev: view.rev,
                });
                self.profile_in_flight = true;
                // show what the hub will answer with, not its values from before the save
                view.own = own;
            } else if !local.profile_synced && view.rev == 0 && view.own.is_empty() {
                let own = profile::first_upload(&local, &view.house);
                local.profile_synced = true;
                if let Err(e) = host.set_device_settings(&local) {
                    tracing::warn!(error = %e, "cannot store the device settings");
                }
                if !own.is_empty() {
                    tracing::info!("uploading this device's settings to the hub once");
                    self.send(ClientMsg::SetProfile {
                        target: None,
                        house: view.house.clone(),
                        own,
                        base_rev: 0,
                    });
                    self.profile_in_flight = true;
                    // the hub answers with the profile that holds them
                    return;
                }
            }
        }
        let mut eff = profile::resolve(&local, &view);
        eff.profile_synced |= key.is_some();
        if eff != local
            && let Err(e) = host.set_device_settings(&eff)
        {
            tracing::warn!(error = %e, "cannot keep the device profile locally");
        }
        self.apply_device_settings(&eff);
    }

    /// Carries out what an admin asked this device to do (P10.5.4, design §4.5): Reload
    /// loads house, settings and theme anew (a browser reloads the page); Identify shows
    /// the device's name full screen for [`IDENTIFY_MS`].
    fn device_do(&mut self, now_ms: u64, host: &mut dyn Host) {
        use floorlight_protocol::DeviceDoKind;
        match self.state.take_device_do() {
            Some(DeviceDoKind::Reload) => {
                if !host.reload_page() {
                    self.send(ClientMsg::GetHouse);
                    self.send(ClientMsg::GetProfile { target: None });
                    if self.state.replica.role() == Some(floorlight_protocol::Role::Admin) {
                        self.send(ClientMsg::GetHubSettings);
                    }
                }
            }
            Some(DeviceDoKind::Identify) => {
                self.ui.identify_name = host
                    .device_settings()
                    .device_name
                    .unwrap_or_else(|| host.process_info().hostname);
                self.ui.identify_until = Some(now_ms + IDENTIFY_MS);
                self.request_redraw();
            }
            None => {}
        }
    }

    /// The device form was saved: its synced fields go to the hub as this device's own
    /// layer; while the hub is away they wait for the next profile. An HA panel session
    /// without an id keeps them for the page only.
    ///
    /// `edits` are the fields the device form changed (P10.5.2); they go on top of the
    /// latest own layer, so a field the form did not touch keeps its newer value. Without
    /// them (a save from elsewhere) every managed field is written from `s`.
    fn send_profile_edit(
        &mut self,
        s: &crate::app::settings::DeviceSettings,
        edits: Option<crate::app::profile::FieldEdits>,
    ) {
        use crate::app::profile;
        match self.state.replica.profile() {
            // the hub has not answered the last edit: this one goes out on top of the
            // answer, else its base revision would be stale (review M1)
            Some((Some(_), _)) if self.profile_in_flight => self.queue_profile_edit(s, edits),
            Some((Some(_), view)) => {
                let own = match &edits {
                    Some(e) => profile::apply_edits(view, e),
                    None => profile::own_layer(view, s),
                };
                let msg = ClientMsg::SetProfile {
                    target: None,
                    house: view.house.clone(),
                    own,
                    base_rev: view.rev,
                };
                self.send(msg);
                self.profile_in_flight = true;
            }
            Some((None, _)) => {}
            None => self.queue_profile_edit(s, edits),
        }
    }

    /// Keeps an edit for the next profile from the hub (offline, or while an edit is in
    /// flight); the later edit of a field wins.
    fn queue_profile_edit(
        &mut self,
        s: &crate::app::settings::DeviceSettings,
        edits: Option<crate::app::profile::FieldEdits>,
    ) {
        let merged = match (self.pending_profile.take(), edits) {
            (Some((_, Some(mut old))), Some(new)) => {
                old.extend(new);
                Some(old)
            }
            (_, e) => e,
        };
        self.pending_profile = Some((s.clone(), merged));
    }

    /// [`Shell::apply_device_settings`] for tests.
    #[doc(hidden)]
    pub fn apply_device_settings_for_test(&mut self, s: &crate::app::settings::DeviceSettings) {
        self.apply_device_settings(s);
    }

    /// Applies device settings to the running UI (a save, a profile from the hub).
    fn apply_device_settings(&mut self, s: &crate::app::settings::DeviceSettings) {
        let lang = s.effective_language(&self.ui.process).to_owned();
        if lang != self.ui.i18n.lang() {
            self.ui.i18n = crate::I18n::new(&lang);
        }
        self.prefs = Some(s.prefs);
        self.ui.osk_mode = s.osk;
        self.ui.media_bar.settings = s.media.clone();
        self.ui.quick_bar.choice = s.quick.clone();
        self.ui.device_name_setting = s.device_name.clone();
        self.state.set_theme_choice(s.theme.clone());
        // a profile that arrives before the user touched anything still sets the start
        // view (the first connect, without a cached profile)
        let home_changed =
            self.default_view != s.default_view || self.location_room != s.location_room;
        self.default_view = s.default_view.clone();
        self.set_ui_scale(s.ui_scale);
        self.ui.alerts.show = s.alert_show;
        self.set_hidden_ids(&s.hidden_floors, &s.hidden_rooms);
        if self.location_room != s.location_room {
            self.location_room = s.location_room.clone();
            self.refresh_room_first();
        }
        if home_changed && !self.user_input {
            self.start_view_done = false;
            self.start_view();
        }
        if self.idle.as_ref().is_some_and(|m| m.settings() != s.kiosk) {
            // new timings start fresh with the next input or timer
            self.idle = None;
        }
        if !self.ui.settings.device_dirty() {
            self.ui.settings.saved(s.clone());
        }
        self.request_redraw();
    }

    /// Opens the settings window and carries out what it asked for (P6.1.1).
    fn settings_actions(&mut self, host: &mut dyn Host) {
        use crate::panels::settings::SettingsAction;
        if let Some(tab) = self.ui.settings_request.take() {
            // settings are always the page (design system v2: no window over the editor)
            self.ui.process = host.process_info();
            self.ui.settings.open_with(tab, host.device_settings());
            self.ui.set_page(Page::Settings(tab));
            self.ui.dashboard.switch_page(Page::Settings(tab));
            if self.state.replica.role() == Some(floorlight_protocol::Role::Admin) {
                self.ui.hub_settings_action =
                    Some(crate::panels::hub_settings::HubSettingsAction::Refresh);
                if self.ui.hub {
                    self.ui.devices_action = Some(crate::panels::devices::DevicesAction::Refresh);
                }
            }
            self.request_redraw();
        }
        match self.ui.settings_action.take() {
            Some(SettingsAction::SaveDevice(s)) => {
                if let Err(e) = s.validate() {
                    self.ui.settings.failed(e);
                } else {
                    let before = host.device_settings();
                    match host.set_device_settings(&s) {
                        Ok(()) => {
                            // without a profile (hub away) the changed fields, so the
                            // reconnect does not override an admin's edits (Q-UI-1)
                            let edits = self.ui.settings.take_profile_edit().or_else(|| {
                                before
                                    .profile_synced
                                    .then(|| crate::app::profile::changed_fields(&before, &s))
                            });
                            self.send_profile_edit(&s, edits);
                            self.apply_device_settings(&s);
                            self.ui.settings.saved(*s);
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "cannot store the device settings");
                            self.ui
                                .settings
                                .failed(crate::app::settings::SettingsError::Store);
                        }
                    }
                }
                self.request_redraw();
            }
            Some(SettingsAction::SaveDefaults(p)) => {
                self.send(ClientMsg::SetDefaults(p));
                self.request_redraw();
            }
            Some(SettingsAction::SaveProfileOf {
                target,
                house,
                own,
                base_rev,
                locks,
            }) => {
                if let Some(own) = own {
                    self.send(ClientMsg::SetProfile {
                        target: Some(target),
                        house,
                        own,
                        base_rev,
                    });
                }
                if let Some(locks) = locks {
                    self.send(ClientMsg::SetLocks { target, locks });
                }
                self.request_redraw();
            }
            Some(SettingsAction::DeviceAction { target, action }) => {
                let listed = !matches!(
                    action,
                    floorlight_protocol::DeviceActionKind::Identify
                        | floorlight_protocol::DeviceActionKind::Reload
                );
                self.send(ClientMsg::DeviceAction { target, action });
                // names, removals and copies show in the list
                if listed {
                    self.send(ClientMsg::ListProfiles);
                }
                self.request_redraw();
            }
            Some(SettingsAction::Hub(a)) => self.ui.hub_settings_action = Some(a),
            Some(SettingsAction::Devices(a)) => self.ui.devices_action = Some(a),
            Some(SettingsAction::ImportTheme) => {
                host.pick_file(crate::app::host::FilePurpose::Theme)
            }
            Some(SettingsAction::TestAnnounce) => self.state.send_announce_test(&self.client),
            Some(SettingsAction::Restart) => host.restart(),
            Some(SettingsAction::ExportBundle { with_secrets }) => {
                self.send(ClientMsg::ExportBundle { with_secrets });
            }
            Some(SettingsAction::ImportBundle) => {
                host.pick_file(crate::app::host::FilePurpose::Bundle)
            }
            Some(SettingsAction::ApplyBundle { with_secrets }) => {
                if let Some(bytes) = self.pending_bundle.take() {
                    self.send(ClientMsg::ImportBundle {
                        bytes,
                        with_secrets,
                        apply: true,
                    });
                }
            }
            Some(SettingsAction::CancelBundle) => {
                self.pending_bundle = None;
                self.state.clear_bundle();
                self.request_redraw();
            }
            Some(SettingsAction::HaLogin {
                url,
                username,
                password,
            }) => {
                self.state.clear_ha_login();
                self.send(ClientMsg::HaLogin {
                    url: url.into(),
                    username: username.into(),
                    password: floorlight_protocol::Secret(password.into()),
                });
            }
            Some(SettingsAction::HaLoginMfa(code)) => self.send(ClientMsg::HaLoginMfa {
                code: floorlight_protocol::Secret(code.into()),
            }),
            Some(SettingsAction::HaLoginCancel) => {
                self.state.clear_ha_login();
                self.send(ClientMsg::HaLoginCancel);
                self.request_redraw();
            }
            Some(SettingsAction::RefreshBackups) => self.send(ClientMsg::ListBackups),
            Some(SettingsAction::RestoreBackup(name)) => {
                // an open editor with unsaved edits keeps them; the restore arrives as a
                // new house revision and goes through the usual conflict path
                self.send(ClientMsg::RestoreBackup { name: name.into() });
            }
            Some(SettingsAction::Dashboards) => {
                self.ui.dashboard_setup_action = Some(
                    self.ui
                        .dashboard_setup
                        .open(self.state.replica.dashboards()),
                );
                self.request_redraw();
            }
            None => {}
        }
        if let Some((name, bytes)) = self.state.take_bundle_download()
            && let Err(e) = host.save_file(&name, bytes)
        {
            tracing::warn!(error = %e, "cannot save the bundle");
        }
        let picked = host.take_file();
        if let Some(f) = picked
            .as_ref()
            .filter(|f| f.purpose == crate::app::host::FilePurpose::Bundle)
            && (f.too_large || f.bytes.len() > floorlight_protocol::MAX_UPLOAD_BYTES)
        {
            // larger than one hub message: refused here, the session stays (review I1)
            self.state.bundle_refused(
                floorlight_protocol::Notice::new("bundle-error-upload-too-large")
                    .arg("mib", floorlight_protocol::MAX_UPLOAD_BYTES >> 20),
            );
            self.request_redraw();
        } else if let Some(f) = picked
            .as_ref()
            .filter(|f| f.purpose == crate::app::host::FilePurpose::Bundle)
        {
            self.pending_bundle = Some(f.bytes.clone());
            self.send(ClientMsg::ImportBundle {
                bytes: f.bytes.clone(),
                with_secrets: false,
                apply: false,
            });
        }
        if let Some(f) = picked
            .as_ref()
            .filter(|f| f.purpose == crate::app::host::FilePurpose::Underlay)
        {
            self.underlay_picked(f);
        }
        if let Some(f) = picked
            && f.purpose == crate::app::host::FilePurpose::Theme
        {
            if f.too_large {
                self.state.theme_refused(
                    floorlight_protocol::Notice::new("theme-error-too-large").arg("kib", 64),
                );
                self.request_redraw();
                return;
            }
            match String::from_utf8(f.bytes) {
                Ok(text) => {
                    let msg = ClientMsg::ImportTheme {
                        file_name: f.name.into(),
                        text: text.into(),
                    };
                    if let Err(e) = self.client.send(msg) {
                        tracing::warn!(error = %e, "theme import could not be queued");
                    }
                }
                Err(_) => tracing::warn!("the theme file is not UTF-8 text"),
            }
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
        if Some(prefs) != self.prefs {
            self.prefs = Some(prefs);
            host.set_prefs(&prefs);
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

    /// The modifier keys changed (`Alt` turns snapping off in the editor).
    pub fn set_modifiers(&mut self, m: Modifiers, host: &mut dyn Host) {
        self.modifiers = m;
        if let Some(e) = &mut self.editor {
            e.snap_enabled = !m.alt;
            self.request_redraw();
        }
        self.flush(host);
    }

    /// A key press. `consumed`: egui used it (a text field has focus). Returns whether
    /// the shell used it.
    pub fn key(
        &mut self,
        key: Key<'_>,
        repeat: bool,
        consumed: bool,
        now_ms: u64,
        host: &mut dyn Host,
    ) -> bool {
        if self.kiosk_activity(Activity::Key, now_ms, host) {
            return true;
        }
        self.showcase_input(now_ms);
        let command = self.modifiers.ctrl || self.modifiers.logo;
        let used = if key == Key::F3 && !repeat {
            self.ui.hud.visible = !self.ui.hud.visible;
            true
        } else if matches!(key, Key::Char(c) if c.eq_ignore_ascii_case("s"))
            && command
            && matches!(self.ui.page, Page::Settings(_))
        {
            // ⌘S / Ctrl+S saves the open settings form (P10.5.1)
            let tab = self.ui.settings.tab;
            if let crate::panels::settings::SaveOutcome::Saved(a) = self.ui.settings.save_tab(tab) {
                self.ui.settings_action = Some(*a);
                self.settings_actions(host);
            }
            true
        } else if matches!(key, Key::Char(c) if c.eq_ignore_ascii_case("k")) && command {
            // ⌘K / Ctrl+K: the command palette (P8.5.3)
            self.ui.palette.toggle();
            true
        } else if key == Key::Escape && self.ui.palette.open {
            self.ui.palette.close();
            true
        } else if key == Key::Escape && self.ui.modal_open() {
            // a modal owns Esc: it closes itself in its own pass (ADR 0061)
            false
        } else if key == Key::Escape && self.ui.close_popovers() {
            true
        } else if key == Key::Escape
            && (self.ui.panel.take().is_some() || self.ui.info_card.take().is_some())
        {
            // Escape closes the detail panel first, then the info card (P8.4.4)
            true
        } else if !consumed && self.editor_key(key, now_ms, host) {
            true
        } else if key == Key::Escape && !consumed && self.editor.is_none() {
            // nothing left to close: Esc goes back like the browser (ADR 0061)
            self.go_back(now_ms, host)
        } else {
            false
        };
        if used {
            self.request_redraw();
        }
        self.flush(host);
        used
    }

    /// Editor keys: `E` opens/closes the editor, `Tab` switches plan / 3D,
    /// Ctrl/Cmd+Z undoes, Ctrl/Cmd+Shift+Z redoes. Returns `true` if the key was used.
    fn editor_key(&mut self, key: Key<'_>, now_ms: u64, host: &mut dyn Host) -> bool {
        let command = self.modifiers.ctrl || self.modifiers.logo;
        match key {
            Key::Char(c) if c.eq_ignore_ascii_case("s") && command => {
                self.save_house();
                true
            }
            Key::Char(c) if c.eq_ignore_ascii_case("e") && !command => {
                match editor_key_action(self.editor.is_some(), self.ui.touch_editor, self.ui.kiosk)
                {
                    EditorKey::Close => {
                        if self.editor.as_ref().is_some_and(|e| e.dirty) {
                            self.save_house();
                        }
                        self.editor = None;
                        self.touch_lock.lock();
                        self.ui.set_page(Page::Scene3d);
                        self.ui.dashboard.switch_page(Page::Scene3d);
                    }
                    EditorKey::OpenFull => {
                        // the picker needs the entity list
                        self.state.request_entities(&self.client);
                        self.editor = Some(Editor::new(&self.scene.house, self.viewport()));
                        self.ui.set_page(Page::Editor);
                        self.ui.dashboard.switch_page(Page::Editor);
                        self.ui.settings.open = false;
                    }
                    EditorKey::OpenPad => {
                        self.touch_request(TouchRequest::OpenPad, now_ms, host);
                    }
                    EditorKey::Nothing => {}
                }
                true
            }
            Key::Char(c) if c.eq_ignore_ascii_case("w") && !command => {
                let Some(e) = &mut self.editor else {
                    return false;
                };
                // through `set_tool`, so a drawing in progress is dropped (review M4)
                e.set_tool(if e.tool == Tool::Wall {
                    Tool::Select
                } else {
                    Tool::Wall
                });
                true
            }
            Key::Char(c)
                if self.editor.as_ref().is_some_and(|e| e.tool == Tool::Wall)
                    && c.chars()
                        .all(|ch| ch.is_ascii_digit() || ch == '.' || ch == ',') =>
            {
                if let Some(e) = &mut self.editor {
                    c.chars().for_each(|ch| e.wall.type_char(ch));
                }
                true
            }
            Key::Backspace if self.editor.as_ref().is_some_and(|e| e.tool == Tool::Wall) => {
                if let Some(e) = &mut self.editor {
                    e.wall.backspace();
                }
                true
            }
            Key::Enter if self.editor.as_ref().is_some_and(|e| e.tool == Tool::Wall) => {
                let vp = self.viewport();
                if let Some(e) = &mut self.editor
                    && let (Some(f), Some(h)) = (self.scene.house.floors.get(e.floor), e.hover)
                {
                    let cursor = e.plan.screen_to_floor(h, vp);
                    let opts = e.snap_opts();
                    e.wall.enter(f, cursor, opts);
                }
                true
            }
            // the area tool (P9.4): Enter closes the area, Esc drops it (or the tool)
            Key::Enter if self.editor.as_ref().is_some_and(|e| e.tool == Tool::Area) => {
                if let Some(e) = &mut self.editor {
                    e.close_area(&self.scene.house);
                }
                true
            }
            // the void tool (1.3): Enter closes the outline into the edit
            Key::Enter if self.editor.as_ref().is_some_and(|e| e.tool == Tool::Void) => {
                let cmd = self
                    .editor
                    .as_mut()
                    .and_then(|e| e.close_void(&self.scene.house));
                if let Some(cmd) = cmd {
                    self.apply_edit(cmd);
                }
                true
            }
            Key::Escape
                if self
                    .editor
                    .as_ref()
                    .is_some_and(|e| matches!(e.tool, Tool::Area | Tool::Void)) =>
            {
                if let Some(e) = &mut self.editor {
                    if e.area.points.is_empty() {
                        e.tool = Tool::Select;
                    } else {
                        e.area.cancel();
                    }
                }
                true
            }
            // Esc drops the placement ghost (P8.12.1)
            Key::Escape
                if self.editor.as_ref().is_some_and(|e| {
                    matches!(e.tool, Tool::Object | Tool::Door | Tool::Window)
                }) =>
            {
                if let Some(e) = &mut self.editor {
                    e.drop_placement();
                }
                true
            }
            Key::Escape if self.editor.as_ref().is_some_and(|e| e.tool == Tool::Wall) => {
                let edit = self.editor.as_mut().and_then(|e| {
                    let cmd = e.finish_chain(&self.scene.house);
                    if cmd.is_none() {
                        e.tool = Tool::Select;
                    }
                    cmd
                });
                if let Some(cmd) = edit {
                    self.apply_edit(cmd);
                }
                true
            }
            Key::Tab if self.editor.is_some() => {
                if let Some(e) = &mut self.editor {
                    e.toggle_view();
                }
                true
            }
            Key::Char(c) if c.eq_ignore_ascii_case("z") && command => {
                if self.editor.is_none() {
                    return false;
                }
                self.editor_undo(self.modifiers.shift);
                true
            }
            _ => false,
        }
    }

    /// Undoes (or with `redo`, redoes) the editor's last edit.
    fn editor_undo(&mut self, redo: bool) {
        let Some(e) = &mut self.editor else {
            return;
        };
        let touched = if redo {
            e.redo(&mut self.scene.house)
        } else {
            e.undo(&mut self.scene.house)
        };
        if let Some(floors) = touched {
            e.clamp_floor(&self.scene.house);
            self.rebuild_scene(&floors);
        }
        self.request_redraw();
    }

    /// Replaces the house with an imported one, opens it in the editor (unsaved) and shows
    /// the import report.
    fn adopt_import(&mut self, result: Result<Import, String>, now_ms: u64) {
        match result {
            Ok(imp) => {
                if save_before_replacing(self.editor.as_ref()) {
                    self.save_house();
                }
                // the import replaces the core host's house; the host keeps a backup of
                // the previous version when it is saved (plan, Task 3.1.4)
                self.scene.house = imp.house;
                // frame the new house (its coordinates can be anywhere) (review M7)
                self.state.camera = floorlight_render::OrbitCamera::framing(
                    super::state::bounds_or_default(&self.scene.house),
                );
                self.geometry.invalidate_all();
                self.rebuild_scene(&[]);
                if self.ui.kiosk {
                    // no editor on a kiosk (review I3): the imported house is saved at once
                    self.editor = None;
                    self.ui.set_page(Page::Scene3d);
                    self.ui.dashboard.switch_page(Page::Scene3d);
                    self.save_house();
                } else {
                    let mut e = Editor::new(&self.scene.house, self.viewport());
                    e.dirty = true;
                    self.editor = Some(e);
                    self.ui.set_page(Page::Editor);
                    self.ui.dashboard.switch_page(Page::Editor);
                    self.ui.settings.open = false;
                }
                let r = &imp.report;
                let skipped: u32 = r.skipped.values().sum();
                let mut args = crate::FluentArgs::new();
                args.set("walls", r.walls);
                args.set("openings", r.openings);
                args.set("rooms", r.rooms);
                args.set("objects", r.objects);
                args.set("skipped", skipped);
                let text = self
                    .ui
                    .i18n
                    .t_args("import-report", Some(&args))
                    .into_owned();
                tracing::info!(report = ?imp.report, "house imported");
                self.ui.notice_text = Some((text, now_ms + 6_000));
            }
            Err(e) => {
                tracing::warn!(error = %e, "import failed");
                self.ui.notice_text = Some((e, now_ms + 6_000));
            }
        }
        self.request_redraw();
    }

    /// Acts on what the touch widgets asked for.
    fn touch_request(&mut self, req: TouchRequest, now_ms: u64, host: &mut dyn Host) {
        let notice = |ui: &mut UiState, key: &'static str| {
            ui.notice = Some((key, now_ms + 3_000));
        };
        match req {
            TouchRequest::OpenPad => {
                if host.has_pin() {
                    self.ui.pin_entry = Some(String::new());
                } else {
                    notice(&mut self.ui, "touch-pin-missing");
                }
            }
            TouchRequest::Submit(pin) => {
                let result = if host.has_pin() {
                    Some(self.touch_lock.try_unlock(now_ms, || host.check_pin(&pin)))
                } else {
                    None
                };
                match result {
                    Some(Unlock::Wait { .. }) => {
                        self.ui.pin_entry = Some(String::new());
                        notice(&mut self.ui, "touch-pin-wait");
                    }
                    Some(Unlock::Ok) => {
                        self.ui.pin_entry = None;
                        self.state.request_entities(&self.client);
                        let mut e = Editor::new(&self.scene.house, self.viewport());
                        e.scope = EditorScope::Touch;
                        self.editor = Some(e);
                        self.ui.set_page(Page::Editor);
                        self.ui.dashboard.switch_page(Page::Editor);
                        self.ui.settings.open = false;
                    }
                    _ => {
                        self.ui.pin_entry = Some(String::new());
                        notice(&mut self.ui, "touch-pin-wrong");
                    }
                }
            }
            TouchRequest::CancelPad => self.ui.pin_entry = None,
            TouchRequest::SetPin(pin) => match host.set_pin(&pin) {
                Ok(()) => {
                    self.ui.pin_setup = None;
                    notice(&mut self.ui, "touch-pin-saved");
                }
                Err(SetPinError::Format) => notice(&mut self.ui, "touch-pin-bad"),
                Err(SetPinError::Failed(e)) => {
                    tracing::error!(error = %e, "saving the PIN failed");
                    if let Some(ed) = &mut self.editor {
                        ed.message = Some(e);
                    }
                }
            },
            TouchRequest::CancelSetup => self.ui.pin_setup = None,
        }
        self.request_redraw();
    }

    /// Closes the touch editor once it has been idle for 2 minutes (saving its edits).
    fn check_touch_lock(&mut self, now_ms: u64) {
        let touch = self
            .editor
            .as_ref()
            .is_some_and(|e| e.scope == EditorScope::Touch);
        if touch && !self.touch_lock.is_unlocked(now_ms) {
            if self.editor.as_ref().is_some_and(|e| e.dirty) {
                self.save_house();
            }
            self.editor = None;
            self.touch_lock.lock();
            self.ui.set_page(Page::Scene3d);
            self.ui.dashboard.switch_page(Page::Scene3d);
            self.request_redraw();
        }
    }

    /// Saves the house through the core host (`SaveHouse` on top of the known revision);
    /// the host validates it and keeps a backup. A second save waits for the first.
    fn save_house(&mut self) {
        let doc: Box<str> = floorlight_house::model::to_ron_string(&self.scene.house).into();
        if self.state.replica.is_saving() {
            self.save_queue = Some(doc);
            return;
        }
        self.send_save(doc);
    }

    fn send_save(&mut self, doc: Box<str>) {
        let msg = self.state.replica.save_house(self.scene.rev, doc);
        if let Err(e) = self.client.send(msg) {
            tracing::error!(error = %e, "the save could not be queued");
            if let Some(ed) = &mut self.editor {
                ed.message = Some(e.to_string());
            }
        }
    }

    /// The window is closing: edits are never lost.
    /// The window wants to close. `false`: a settings form has unsaved edits, so the
    /// save-or-discard question opens and the window stays; [`Self::take_quit`] tells when
    /// the answer allows closing (P10.5.1). Unsaved editor changes are saved.
    pub fn close_requested(&mut self) -> bool {
        if matches!(self.ui.page, Page::Settings(_)) && self.ui.settings.is_dirty() {
            self.ui.leave_prompt = Some(LeaveTarget::Quit);
            self.request_redraw();
            return false;
        }
        if self.editor.as_ref().is_some_and(|e| e.dirty) {
            self.save_house();
        }
        true
    }

    /// The save-or-discard question allowed closing the window (P10.5.1).
    pub fn take_quit(&mut self) -> bool {
        std::mem::take(&mut self.ui.quit_request)
    }

    /// Carries out the answer to the save-or-discard question (P10.5.1). Runs after the
    /// settings actions, so a save is handed on before the page changes.
    fn leave_answer(&mut self, now_ms: u64, host: &mut dyn Host) {
        use crate::panels::settings::SaveOutcome;
        let Some(answer) = self.ui.leave_action.take() else {
            return;
        };
        let Some(target) = self.ui.leave_prompt.take() else {
            return;
        };
        match answer {
            LeaveAction::Cancel => {}
            LeaveAction::Discard => {
                self.ui.settings.discard();
                self.leave_to(target, now_ms, host);
            }
            LeaveAction::Save => {
                // every dirty form, not only the one the question names (Q-UI-3); a list
                // taken first, as a hub form stays dirty until the hub answers
                let mut dirty = Vec::new();
                for t in
                    std::iter::once(self.ui.settings.tab).chain(crate::panels::settings::Tab::ALL)
                {
                    if self.ui.settings.tab_dirty(t) && !dirty.contains(&t) {
                        dirty.push(t);
                    }
                }
                let mut saved = true;
                for tab in dirty {
                    match self.ui.settings.save_tab(tab) {
                        SaveOutcome::Saved(a) => {
                            self.ui.settings_action = Some(*a);
                            self.settings_actions(host);
                            if self.ui.settings.error().is_some() {
                                saved = false;
                                break;
                            }
                        }
                        // the form shows why it cannot be saved: stay on it
                        SaveOutcome::Invalid => {
                            if matches!(self.ui.page, Page::Settings(_)) {
                                self.navigate_unguarded(Page::Settings(tab), now_ms, host);
                            } else {
                                self.ui.settings.tab = tab;
                            }
                            saved = false;
                            break;
                        }
                        SaveOutcome::Nothing => {}
                    }
                }
                match target {
                    // every save is sent; a hub form stays dirty until the hub answers,
                    // so do not ask again
                    LeaveTarget::Quit if saved => {
                        if self.editor.as_ref().is_some_and(|e| e.dirty) {
                            self.save_house();
                        }
                        self.ui.quit_request = true;
                    }
                    _ if saved => self.leave_to(target, now_ms, host),
                    _ => {}
                }
            }
        }
        self.request_redraw();
    }

    fn leave_to(&mut self, target: LeaveTarget, now_ms: u64, host: &mut dyn Host) {
        match target {
            // the settings window over the editor only switches its tab
            LeaveTarget::Page(Page::Settings(tab))
                if !matches!(self.ui.page, Page::Settings(_)) =>
            {
                self.ui.settings.tab = tab;
            }
            LeaveTarget::Page(p) => self.navigate_unguarded(p, now_ms, host),
            // only with nothing left unsaved; otherwise the question opens again
            LeaveTarget::Quit => self.ui.quit_request = self.close_requested(),
        }
    }

    /// Tells the host when unsaved settings edits appear or go (the web client's
    /// `beforeunload`; P10.5.1).
    fn report_unsaved(&mut self, host: &mut dyn Host) {
        let dirty = matches!(self.ui.page, Page::Settings(_)) && self.ui.settings.is_dirty();
        if dirty != self.ui.unsaved_reported {
            self.ui.unsaved_reported = dirty;
            host.set_unsaved(dirty);
        }
    }

    /// Updates `Vis::DASHBOARD` and sends one `GetHistory` when the dashboard page is open.
    fn sync_dashboard(&mut self) {
        let rev = self.state.replica.dashboards_rev();
        if rev != self.overlays_dash_rev {
            self.overlays_dash_rev = rev;
            self.rebuild_overlays();
        }
        let open = self.editor.is_none() && self.ui.dashboard.is_open();
        self.state
            .dashboards_shown(open, self.ui.dashboard.selected);
        if let Some(entities) = self.ui.dashboard.take_history_request(
            self.state.replica.dashboards(),
            self.state.replica.dashboards_rev(),
            self.state.controls_enabled(),
        ) && let Err(e) = self.client.send(ClientMsg::GetHistory { entities })
        {
            tracing::warn!(error = %e, "history request could not be queued");
        }
    }

    /// Navigates to `target`, guarding unsaved editor changes and syncing editor/settings
    /// state (P8.3.1, D9).
    fn navigate_to(&mut self, target: Page, now_ms: u64, host: &mut dyn Host) {
        if self.ui.page == target {
            return;
        }
        // Every move away from a dirty settings form asks first: another settings tab
        // (the side navigation, the header's HA chip, a banner link) or another page
        // (P8.6.3, P10.5.1).
        let away = match (self.ui.page, target) {
            (Page::Settings(_), Page::Settings(_)) => {
                self.ui.settings.tab_dirty(self.ui.settings.tab)
            }
            (Page::Settings(_), _) => self.ui.settings.is_dirty(),
            _ => false,
        };
        if away {
            self.ui.leave_prompt = Some(LeaveTarget::Page(target));
            self.request_redraw();
            return;
        }
        self.navigate_unguarded(target, now_ms, host);
    }

    /// Opens a deep link (ADR 0073: `?page=&room=&show=&view=`, `floorlight://open?...`)
    /// once the house is loaded.
    pub fn open_deep_link(&mut self, link: floorlight_core::deeplink::DeepLink) {
        if link != floorlight_core::deeplink::DeepLink::default() {
            self.pending_link = Some(link);
            self.request_redraw();
        }
    }

    /// Runs a waiting deep link when the house has floors: page, floor, room framing, the
    /// object's panel or a saved view, resolved by [`crate::deeplink::resolve`].
    fn apply_pending_link(&mut self, now_ms: u64, host: &mut dyn Host) {
        if self.scene.house.floors.is_empty() {
            return;
        }
        let Some(link) = self.pending_link.take() else {
            return;
        };
        let target = crate::deeplink::resolve(&self.scene.house, &link);
        if let Some(page) = target.page {
            self.navigate_to(crate::app::router::page_of(page), now_ms, host);
        }
        if let Some(fi) = target.floor
            && self.scene.house.floors.len() > 1
        {
            self.state.set_active_floor(Some(fi));
        }
        if let Some(room) = &target.room {
            let hit = self
                .scene
                .house
                .floors
                .iter()
                .enumerate()
                .find_map(|(fi, f)| {
                    f.rooms
                        .iter()
                        .position(|r| &r.id == room)
                        .map(|ri| (fi, ri))
                });
            if let Some((fi, ri)) = hit {
                self.state.focus_room(&self.scene.house, fi, ri);
            }
        }
        if let Some(id) = target.object {
            self.state.focus_object(&self.scene.house, &id);
            self.ui.panel = Some(crate::DetailPanel::new(id));
        }
        if let Some(vi) = target.view
            && let Some(v) = self.scene.house.views.get(vi)
        {
            self.state.camera.animate_to(super::state::view_pose(v));
        }
        for what in &target.missing {
            tracing::info!(what, "deep link names something the house does not have");
        }
        self.request_redraw();
    }

    /// Goes back one page (browser back, Android back gesture, mouse back button, Esc on
    /// an empty screen): closes the top-most layer first (popover, then the detail panel
    /// or info card); a modal stays and keeps the back for itself. Returns whether
    /// anything happened (ADR 0061).
    pub fn go_back(&mut self, now_ms: u64, host: &mut dyn Host) -> bool {
        if self.ui.modal_open() {
            return false;
        }
        if self.ui.palette.open {
            self.ui.palette.close();
        } else if self.ui.close_popovers()
            || self.ui.panel.take().is_some()
            || self.ui.info_card.take().is_some()
        {
        } else if self.ui.page.is_settings()
            && self.ui.settings.phone_detail
            && crate::ds::layout::Breakpoint::of(self.egui_ctx().content_rect().size())
                == crate::ds::layout::Breakpoint::Phone
        {
            // phone settings: detail → list first
            self.ui.settings.phone_detail = false;
        } else if let Some(prev) = self.ui.router.previous() {
            self.navigate_to(prev, now_ms, host);
        } else {
            return false;
        }
        self.request_redraw();
        self.flush(host);
        true
    }

    /// [`Self::navigate_to`] once the settings forms were saved or discarded.
    fn navigate_unguarded(&mut self, target: Page, now_ms: u64, host: &mut dyn Host) {
        if self.ui.page == target {
            return;
        }
        // Settings → Settings only switches the tab (review M2)
        if let (Page::Settings(_), Page::Settings(tab)) = (self.ui.page, target) {
            self.ui.settings.tab = tab;
            self.ui.settings.phone_detail = !std::mem::take(&mut self.ui.settings.phone_list);
            self.ui.set_page(target);
            self.ui.dashboard.switch_page(target);
            if tab == crate::panels::settings::Tab::Backups {
                self.ui.settings_action =
                    Some(crate::panels::settings::SettingsAction::RefreshBackups);
            }
            self.request_redraw();
            return;
        }
        // Leaving a dirty editor asks first (P8.3.1, D9).
        if self.ui.page == Page::Editor && target != Page::Editor {
            if self.editor.as_ref().is_some_and(|e| e.dirty) {
                self.ui.leave_editor_prompt = Some(target);
                self.request_redraw();
                return;
            }
            self.editor = None;
            self.touch_lock.lock();
        }
        if target == Page::Editor {
            let admin = self.state.replica.role() == Some(floorlight_protocol::Role::Admin);
            if !admin || (self.ui.kiosk && !self.ui.touch_editor) {
                return;
            }
            if self.editor.is_none() {
                if self.ui.kiosk && self.ui.touch_editor {
                    self.touch_request(TouchRequest::OpenPad, now_ms, host);
                    return;
                }
                self.state.request_entities(&self.client);
                self.editor = Some(Editor::new(&self.scene.house, self.viewport()));
            }
        }
        self.ui.set_page(target);
        self.ui.dashboard.switch_page(target);
        match target {
            Page::Settings(tab) => {
                self.ui.process = host.process_info();
                self.ui.settings.open_with(tab, host.device_settings());
                if self.state.replica.role() == Some(floorlight_protocol::Role::Admin) {
                    self.ui.hub_settings_action =
                        Some(crate::panels::hub_settings::HubSettingsAction::Refresh);
                    if self.ui.hub {
                        self.ui.devices_action =
                            Some(crate::panels::devices::DevicesAction::Refresh);
                    }
                }
            }
            _ => {
                self.ui.settings.open = false;
            }
        }
        if target != Page::Scene3d {
            self.ui.panel = None;
            self.ui.info_card = None;
        }
        self.sync_dashboard();
        self.request_redraw();
    }

    /// The rail popover's pick (P8.3.1, P10.4.2): this device's theme, for every role.
    /// It switches at once and is saved in the device's profile right away (no save
    /// bar); a theme the admin locked on this device does not switch.
    fn apply_theme_pick(&mut self, name: &str, host: &mut dyn Host) {
        use floorlight_protocol::theme::ThemeMode;
        let found = self
            .state
            .replica
            .theme()
            .map_or(&self.ui.builtin_palettes[..], |t| &t.palettes[..])
            .iter()
            .find(|p| p.name.as_ref() == name)
            .cloned();
        let Some(pal) = found else {
            return;
        };
        if self.theme_locked(pal.dark) {
            return;
        }
        let mut s = host.device_settings();
        s.theme.mode = Some(if pal.dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        });
        let slot = if pal.dark {
            &mut s.theme.dark
        } else {
            &mut s.theme.light
        };
        *slot = Some(name.to_owned());
        if let Err(e) = host.set_device_settings(&s) {
            tracing::warn!(error = %e, "cannot keep the theme pick locally");
        }
        self.apply_device_settings(&s);
        // at once, also without the hub's themes (the built-ins), and only once
        self.apply_theme(&pal);
        self.state.mark_theme_shown(&pal);
        // only the theme fields: the whole layer would drop own values that equal the
        // admin default (Q-UI-2)
        let slot_key = if pal.dark {
            floorlight_protocol::FieldKey::ThemeDark
        } else {
            floorlight_protocol::FieldKey::ThemeLight
        };
        let edits = [floorlight_protocol::FieldKey::ThemeMode, slot_key]
            .into_iter()
            .map(|k| (k, crate::app::profile::value_of(&s, k).map(Into::into)))
            .collect();
        self.send_profile_edit(&s, Some(edits));
        self.request_redraw();
    }

    /// Shows or hides the media pill on this device (owner E7) and saves it in the
    /// device's profile, field by field like the theme pick.
    fn set_media_show(&mut self, on: bool, host: &mut dyn Host) {
        let mut s = host.device_settings();
        s.media.show = on;
        if let Err(e) = host.set_device_settings(&s) {
            tracing::warn!(error = %e, "cannot keep the media pill setting locally");
        }
        self.apply_device_settings(&s);
        let k = floorlight_protocol::FieldKey::MediaShow;
        let edits =
            std::iter::once((k, crate::app::profile::value_of(&s, k).map(Into::into))).collect();
        self.send_profile_edit(&s, Some(edits));
        self.request_redraw();
    }

    /// The admin locked this device's theme mode or its theme of base `dark` (ADR 0054).
    fn theme_locked(&self, dark: bool) -> bool {
        use floorlight_protocol::FieldKey;
        let key = if dark {
            FieldKey::ThemeDark
        } else {
            FieldKey::ThemeLight
        };
        self.state
            .replica
            .profile()
            .is_some_and(|(_, v)| v.is_locked(FieldKey::ThemeMode) || v.is_locked(key))
    }

    /// Switches between top-level pages (P4.4.3, P8.3.1).
    pub fn set_page(&mut self, page: Page, host: &mut dyn Host) {
        let now = self.last_frame_ms.unwrap_or(0);
        self.navigate_to(page, now, host);
        self.flush(host);
    }

    /// Opens the dashboard page on the given server id (P4.4.4).
    /// Runs a command palette result (P8.5.3): rooms fly, switchable objects and entities
    /// toggle, other objects fly and open their panel, pages navigate.
    fn run_palette(&mut self, target: crate::search::Target, now_ms: u64, host: &mut dyn Host) {
        use crate::search::Target;
        let to_scene = |shell: &mut Self, host: &mut dyn Host| {
            if shell.ui.page != Page::Scene3d {
                shell.navigate_to(Page::Scene3d, now_ms, host);
            }
        };
        match target {
            Target::Room { floor, room } => {
                to_scene(self, host);
                self.state.focus_room(&self.scene.house, floor, room);
            }
            Target::Object(id) => {
                let entity = self
                    .scene
                    .house
                    .floors
                    .iter()
                    .flat_map(|f| &f.objects)
                    .find(|o| o.id == id)
                    .and_then(|o| o.entity.as_ref())
                    .map(floorlight_house::Entity::to_ref);
                match entity.filter(crate::search::switchable) {
                    Some(e) => self.palette_toggle(&e, now_ms),
                    None => {
                        to_scene(self, host);
                        self.state.focus_object(&self.scene.house, &id);
                        self.ui.panel = Some(crate::DetailPanel::new(id));
                    }
                }
            }
            Target::Entity(e) => {
                if crate::search::switchable(&e) {
                    self.palette_toggle(&e, now_ms);
                }
            }
            Target::Page(p) => self.navigate_to(p, now_ms, host),
            Target::Dashboard(id) => self.open_dashboard(&id, host),
            Target::HomeView => {
                to_scene(self, host);
                self.ui.camera_action = Some(crate::scene_chrome::CameraAction::Home);
            }
            Target::PairDevice => {
                self.navigate_to(
                    Page::Settings(crate::panels::settings::Tab::Devices),
                    now_ms,
                    host,
                );
            }
        }
        self.request_redraw();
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
                let mut p = self.prefs.unwrap_or_else(|| host.prefs());
                p.heatmap = on.then_some(floorlight_render::heat::HeatValue::Temperature);
                self.prefs = Some(p);
                host.set_prefs(&p);
            }
        }
        self.request_redraw();
    }

    fn palette_toggle(&mut self, e: &floorlight_protocol::EntityRef, now_ms: u64) {
        if let Some(cmd) = floorlight_core::toggle(&self.state.replica, e) {
            self.state.send_command(cmd, &self.client, now_ms);
        }
    }

    pub fn open_dashboard(&mut self, server_id: &str, host: &mut dyn Host) {
        if self
            .ui
            .dashboard
            .open_server(server_id, self.state.replica.dashboards())
        {
            self.ui.set_page(Page::Dashboard);
            self.ui.settings.open = false;
            self.sync_dashboard();
            self.request_redraw();
        }
        self.flush(host);
    }

    /// Server messages are waiting in the client end.
    pub fn wake(&mut self, now_ms: u64, host: &mut dyn Host) {
        self.state.replica.set_wall_clock(host.unix_ms());
        if self.state.on_server_msgs(&self.client, now_ms) {
            self.request_redraw();
        }
        if !self.state.controls_enabled() {
            self.ui.dashboard.forget_history_request();
        }
        self.sync_dashboard();
        self.sync_house(now_ms, host);
        if let Some((ok, error)) = self.state.take_credentials_result() {
            let text = if ok {
                self.ui.i18n.t("credentials-stored").into_owned()
            } else {
                let mut args = crate::FluentArgs::new();
                args.set("error", error.as_deref().unwrap_or("?").to_string());
                self.ui
                    .i18n
                    .t_args("credentials-refused", Some(&args))
                    .into_owned()
            };
            self.ui.notice_text = Some((text, now_ms + 6_000));
            self.request_redraw();
        }
        if let Some(e) = self.state.take_protocol_error() {
            let mut args = crate::FluentArgs::new();
            args.set("error", e.to_string());
            let text = self
                .ui
                .i18n
                .t_args("protocol-mismatch", Some(&args))
                .into_owned();
            self.ui.notice_text = Some((text, now_ms + 3_600_000));
            self.request_redraw();
        }
        self.flush(host);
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
        self.ui.heat_extra_changed = self.ui.heat_extra.is_some();
        objects
    }

    /// The mouse moved to `pos` (logical pixels).
    pub fn cursor_moved(&mut self, pos: Vec2, now_ms: u64, host: &mut dyn Host) {
        self.cursor = pos;
        if let Some(e) = &mut self.editor {
            e.hover = Some(pos);
            if e.tool != Tool::Select {
                // live previews follow the pointer
                self.request_redraw();
            }
        }
        self.pointer(PointerEvent::Move { id: 0, pos }, now_ms, host);
    }

    /// Whether a pointer event at `pos` (logical pixels) belongs to egui; see
    /// [`PointerRoute`].
    pub fn pointer_to_egui(&mut self, phase: PointerPhase, pos: Vec2) -> bool {
        let p = egui::pos2(pos.x, pos.y);
        let over = over_egui(self.egui_ctx.layer_id_at(p), self.ui.egui_free_rect, p);
        let using = self.egui_ctx.egui_is_using_pointer();
        self.route.to_egui(phase, over, using)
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

    /// A pointer event (mouse, touch, wheel) in logical pixels.
    pub fn pointer(&mut self, ev: PointerEvent, now_ms: u64, host: &mut dyn Host) {
        if matches!(ev, PointerEvent::Down { .. } | PointerEvent::Wheel { .. }) {
            // from now on a late profile no longer moves the camera (P10.6.1)
            self.user_input = true;
        }
        let activity = match ev {
            PointerEvent::Down { button, .. } => Activity::Press {
                touch: button == crate::PointerButton::Touch,
            },
            PointerEvent::Up { .. } | PointerEvent::Cancel { .. } => Activity::Release,
            _ => Activity::Move,
        };
        if self.kiosk_activity(activity, now_ms, host) {
            return;
        }
        if matches!(ev, PointerEvent::Down { .. } | PointerEvent::Wheel { .. }) {
            self.showcase_input(now_ms);
        }
        self.check_touch_lock(now_ms);
        self.touch_lock.on_input(now_ms);
        self.gesture_buf.clear();
        self.gestures.on_pointer(ev, now_ms, &mut self.gesture_buf);
        self.apply_gestures(now_ms);
        self.flush(host);
    }

    fn apply_gestures(&mut self, now_ms: u64) {
        // no window size yet: nothing to aim at
        if self.window_size.0 == 0 || self.window_size.1 == 0 {
            return;
        }
        // gestures and the camera work in logical window pixels, whatever the surface size
        let viewport = self.viewport();
        let mut redraw = false;
        if let Some(editor) = &mut self.editor {
            let mut edits = Vec::new();
            for i in 0..self.gesture_buf.len() {
                let (r, edit) = editor_gesture(
                    editor,
                    &mut self.state,
                    &self.scene.house,
                    self.gesture_buf[i],
                    viewport,
                );
                redraw |= r;
                edits.extend(edit);
            }
            for cmd in edits {
                self.apply_edit(cmd);
            }
            if redraw {
                self.request_redraw();
            }
            return;
        }
        if self.ui.dashboard.is_open() {
            // on the dashboard page, horizontal swipe switches servers; no 3D orbit/pan/tap
            let count = self
                .state
                .replica
                .dashboards()
                .map_or(0, |d| d.servers.len());
            for i in 0..self.gesture_buf.len() {
                if let Gesture::Swipe(dir) = self.gesture_buf[i]
                    && self.ui.dashboard.swipe(dir, count)
                {
                    redraw = true;
                }
            }
            if redraw {
                self.sync_dashboard();
                self.request_redraw();
            }
            return;
        }
        // the settings and list pages cover the 3D view: nothing reaches the scene
        // behind them (a tap there switched lamps, 1.1.2)
        if self.ui.page != Page::Scene3d {
            return;
        }
        for i in 0..self.gesture_buf.len() {
            let gesture = self.gesture_buf[i];
            // with a panel (or room sheet) open, a tap on the 3D view only closes it
            if (self.ui.panel.is_some() || self.ui.room.is_some())
                && matches!(gesture, Gesture::Tap(_))
            {
                self.ui.panel = None;
                self.ui.room = None;
                redraw = true;
                continue;
            }
            let out = self
                .state
                .on_gesture(gesture, viewport, &self.client, now_ms);
            redraw |= out.redraw;
            if out.blocked
                && let Gesture::Tap(p) | Gesture::LongPress(p) = gesture
            {
                self.ui.blocked_hint = Some((p, now_ms + BLOCKED_HINT_MS));
                redraw = true;
            }
            if let Some(object) = out.open_panel {
                self.ui.panel = Some(crate::DetailPanel::new(object));
                redraw = true;
            }
            if let Some((floor, room)) = out.open_room {
                self.ui.room = Some(crate::features::room_view::RoomSheet::new(floor, room));
                redraw = true;
            }
            if let Some(object) = out.confirm {
                self.ui.confirm = Some(object);
                redraw = true;
            }
            if let Some(server_id) = out.open_dashboard
                && self
                    .ui
                    .dashboard
                    .open_server(&server_id, self.state.replica.dashboards())
            {
                self.ui.set_page(Page::Dashboard);
                self.ui.settings.open = false;
                self.sync_dashboard();
                redraw = true;
            }
        }
        if redraw {
            self.request_redraw();
        }
    }

    /// The time from [`Shell::next_wake_ms`] was reached: long-press polls, the touch
    /// lock, egui's repaint and command timeouts.
    pub fn timer(&mut self, now_ms: u64, host: &mut dyn Host) {
        let mut fx = std::mem::take(&mut self.idle_effects);
        // the local time only on kiosks (it may ask the OS for the offset)
        let day = if self.ui.kiosk {
            host.local_day_ms()
        } else {
            0
        };
        if let Some(m) = self.idle_machine(now_ms, host)
            && m.next_deadline_ms().is_some_and(|d| d <= now_ms)
        {
            m.tick(now_ms, day, &mut fx);
        }
        self.idle_effects = fx;
        self.apply_idle_effects(host);
        // the touch editor locks itself after 2 minutes without input
        self.check_touch_lock(now_ms);
        self.gesture_buf.clear();
        self.gestures.poll(now_ms, &mut self.gesture_buf);
        self.apply_gestures(now_ms);
        if self.egui_repaint_at.is_some_and(|t| t <= now_ms) {
            self.egui_repaint_at = None;
            self.request_redraw();
        }
        if self.showcase_wake_at.is_some_and(|t| t <= now_ms) {
            self.showcase_step(now_ms, host);
        }
        self.saver_arm(now_ms);
        if self.saver_wake_at.is_some_and(|t| t <= now_ms) {
            self.saver_step(now_ms);
        }
        if self.spin_wake_at.is_some_and(|t| t <= now_ms) {
            self.spin_wake_at = None;
            self.request_redraw();
        }
        // Revert timed-out commands now, even if no frame can be drawn (minimised):
        // a deadline left overdue would make the host's loop spin (review I1).
        let deadline_due = self
            .state
            .replica
            .next_deadline_ms()
            .is_some_and(|d| d <= now_ms);
        if deadline_due && self.state.tick(now_ms) {
            self.request_redraw();
        }
        // a throttled numeric value is due (P4.1.2)
        if self.state.policy.take_due(now_ms) {
            self.request_redraw();
        }
        // a drag value held back while the finger rests (1.3 direct manipulation)
        if self.state.adjust_poll(&self.client, now_ms) {
            self.request_redraw();
        }
        // the open camera panel's next snapshot (1.3)
        self.ask_camera(now_ms);
        self.flush(host);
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

    /// When the host must call [`Shell::timer`] next (ms since start); `None`: only on
    /// input or server messages (idle = 0 frames).
    pub fn next_wake_ms(&self) -> Option<u64> {
        next_wake_ms(&[
            self.editor
                .as_ref()
                .filter(|e| e.scope == EditorScope::Touch)
                .and_then(|_| self.touch_lock.next_lock_ms()),
            self.gestures.next_poll_ms(),
            self.state.replica.next_deadline_ms(),
            self.egui_repaint_at,
            self.spin_wake_at,
            self.showcase_wake_at,
            self.saver_wake_at,
            self.state.next_wake_ms(),
            self.ui.cameras.schedule.next_due_ms(),
            self.idle
                .as_ref()
                .and_then(crate::kiosk::IdleMachine::next_deadline_ms),
        ])
    }
}

/// The house's scenes, scripts and buttons as a row at the top (P7.1.4). Returns the one
/// clicked this frame.
fn trigger_bar(
    ctx: &egui::Context,
    chrome: &mut crate::chrome::Chrome,
    app: &AppState,
    house: &House,
) -> Option<floorlight_protocol::EntityRef> {
    if house.triggers.is_empty() {
        return None;
    }
    let enabled = app.can_command();
    let mut clicked = None;
    chrome.show(ctx, crate::chrome::Slot::TopCenter, "trigger-bar", |ui| {
        crate::ds::surfaces::FloatingBar::show(ui, |ui| {
            for e in &house.triggers {
                let id = e.to_ref();
                let name = app.replica.view(&id).map_or_else(
                    || id.id.0.to_string(),
                    |s| crate::panel::display_name(&id, s).to_owned(),
                );
                let hit = ui
                    .add_enabled_ui(enabled, |ui| {
                        crate::ds::widgets::Button::new(&name)
                            .kind(crate::ds::widgets::ButtonKind::Ghost)
                            .icon(crate::ds::icon::Icon::Play)
                            .show(ui)
                            .clicked()
                    })
                    .inner;
                if hit {
                    clicked = Some(id);
                }
            }
        });
    });
    clicked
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

/// Runs and paints the 2D layer onto `view` (after the 3D pass, `LoadOp::Load`).
/// Returns the command buffers and when egui wants the next repaint, if soon.
#[allow(clippy::too_many_arguments)]
/// The 2D layer of one frame (no GPU): overlays, chrome, panels and windows.
/// The device's name full screen while an admin identifies it (P10.5.4): a pulsing
/// accent frame, steady with reduced motion. Gone after [`IDENTIFY_MS`].
fn identify_overlay(ctx: &egui::Context, ui: &mut UiState, now_ms: u64) {
    let Some(until) = ui.identify_until else {
        return;
    };
    if now_ms >= until {
        ui.identify_until = None;
        return;
    }
    let t = crate::ds::tokens(ctx);
    let screen = ctx.content_rect();
    let reduced = t.motion == crate::ds::MotionMode::Reduced;
    let left = until - now_ms;
    let pulse = if reduced {
        1.0
    } else {
        let phase = (IDENTIFY_MS - left) as f32 / 1000.0 * std::f32::consts::TAU;
        0.55 + 0.45 * phase.cos()
    };
    egui::Area::new(egui::Id::unique("identify-overlay"))
        .order(egui::Order::Tooltip)
        .fixed_pos(screen.min)
        .interactable(false)
        .show(ctx, |a| {
            let p = a.painter();
            p.rect_filled(screen, 0.0, t.bg.gamma_multiply(0.88));
            p.rect_stroke(
                screen.shrink(6.0),
                12.0,
                egui::Stroke::new(8.0, t.accent.gamma_multiply(pulse)),
                egui::StrokeKind::Inside,
            );
            let mut child = a.new_child(egui::UiBuilder::new().max_rect(screen).layout(
                egui::Layout::centered_and_justified(egui::Direction::TopDown),
            ));
            child.vertical_centered(|c| {
                c.add_space((screen.height() / 2.0 - 60.0).max(0.0));
                c.label(crate::ds::text::eyebrow(
                    ui.i18n.t("identify-title").as_ref(),
                    &t,
                ));
                c.add_space(t.space[2]);
                c.label(
                    egui::RichText::new(&ui.identify_name)
                        .font(crate::ds::text::font(
                            crate::ds::text::Weight::Regular,
                            56.0,
                        ))
                        .color(t.text),
                );
            });
        });
    if reduced {
        ctx.request_repaint_after(std::time::Duration::from_millis(left));
    } else {
        ctx.request_repaint();
    }
}

fn build_ui(
    ctx: &egui::Context,
    raw: egui::RawInput,
    ui: &mut UiState,
    frame: EguiFrame<'_>,
    info: UiInfo,
    host: &mut dyn Host,
) -> (egui::FullOutput, Option<PanelOutput>) {
    let connection = frame.app.replica.connection();
    let UiInfo {
        rss,
        gpu_bytes,
        background,
        unix_ms,
    } = info;
    let mut panel_out = None;
    let EguiFrame {
        app,
        house,
        house_rev,
        mut editor,
        now_ms,
        overlays,
        overlay_memory,
        overlay_cmds,
        overlay_open,
        overlay_dashboard,
        prefs,
        artwork,
        heat_sources,
        heat_rooms,
        heat_entries,
        mut presence,
    } = frame;
    let mut raw = raw;
    ui.osk.inject(ctx, &mut raw);
    let mut full = ctx.run_ui(raw, |root| {
        ui.osk.begin_frame(root.ctx());
        if let Some(g) = ui.gallery.as_mut() {
            g.show(root);
            ui.osk.show(root, &ui.i18n, ui.kiosk);
            ui.osk.end_frame(root.ctx());
            return;
        }
        let bp = crate::ds::layout::Breakpoint::of(root.ctx().content_rect().size());
        let density = crate::ds::layout::Density::of(ui.kiosk, bp, ui.last_touch);
        crate::ds::set_density(root.ctx(), density);
        let tk = crate::ds::tokens(root.ctx());
        let admin = app.replica.role() == Some(floorlight_protocol::Role::Admin);
        let show_editor = admin && (!ui.kiosk || ui.touch_editor);

        // overlays stay behind the docked detail panel or sheet (last frame's rect)
        let overlay_clip = overlay_clip(root.ctx().content_rect(), ui.panel_rect);
        // the 1.3 feature layer (fields of view) under presence and the overlays
        if presence.is_some() {
            let vp = root.ctx().content_rect().size();
            let view_proj = app.camera.view_proj(Vec2::new(vp.x, vp.y));
            ui.layer.draw(
                root.ctx(),
                house,
                &app.replica,
                view_proj,
                &|f| app.floor_lift(f),
                &tk,
                overlay_clip,
                &ui.i18n,
                unix_ms,
            );
        }
        // presence under the overlays (P7.3.1, P7.3.2)
        if let Some(p) = presence.as_deref_mut() {
            let vp = root.ctx().content_rect().size();
            let view_proj = app.camera.view_proj(Vec2::new(vp.x, vp.y));
            p.draw(
                root.ctx(),
                &app.replica,
                view_proj,
                &|f| app.floor_lift(f),
                &tk,
                overlay_clip,
            );
        }
        // behind everything else (Order::Background), after the 3D pass
        if let Some(set) = overlays {
            let mut octx = OverlayCtx {
                id: OverlayId(0),
                replica: &app.replica,
                i18n: &ui.i18n,
                now_ms,
                enabled: connection == ConnectionState::Connected,
                alpha: 1.0,
                anchor: egui::Pos2::ZERO,
                angle: 0.0,
                mirrored: false,
                selected: ui.panel.as_ref().map(|p| &p.object),
                status_tint: ui.alerts.show != crate::alerts_ui::AlertShow::None,
                memory: overlay_memory,
                commands: overlay_cmds,
                open_panel: &mut *overlay_open,
                open_dashboard: &mut *overlay_dashboard,
                open_card: &mut ui.info_card,
                unix_ms,
                artwork,
                clip: overlay_clip,
            };
            draw_overlays(root.ctx(), set, &mut octx);
        }

        // the safe area first: the chrome sits inside it (D23)
        let ins = ui.insets;
        let edge = egui::Frame::NONE.fill(tk.bg);
        if ins.top > 0.0 {
            egui::Panel::top("safe-top")
                .frame(edge)
                .show_separator_line(false)
                .resizable(false)
                .exact_size(ins.top)
                .show(root, |_| {});
        }
        if ins.bottom > 0.0 {
            egui::Panel::bottom("safe-bottom")
                .frame(edge)
                .show_separator_line(false)
                .resizable(false)
                .exact_size(ins.bottom)
                .show(root, |_| {});
        }
        if ins.left > 0.0 {
            egui::Panel::left("safe-left")
                .frame(edge)
                .show_separator_line(false)
                .resizable(false)
                .exact_size(ins.left)
                .show(root, |_| {});
        }
        if ins.right > 0.0 {
            egui::Panel::right("safe-right")
                .frame(edge)
                .show_separator_line(false)
                .resizable(false)
                .exact_size(ins.right)
                .show(root, |_| {});
        }
        // Shell navigation chrome: left rail (Desktop/Compact) or bottom tab bar (Phone) + top header (P8.3.1)
        ui.nav_rects.clear();
        ui.rail_rect = None;
        ui.tab_bar_rect = None;
        ui.header_rect = None;
        let (conn_col, conn_tip) = match connection {
            ConnectionState::Connected => (tk.ok, ui.i18n.t("nav-conn-connected")),
            ConnectionState::Connecting | ConnectionState::Reconnecting { .. } => {
                (tk.warn, ui.i18n.t("conn-connecting"))
            }
            ConnectionState::AuthFailed => (tk.alert, ui.i18n.t("conn-auth-failed")),
            ConnectionState::CertificateChanged => (tk.alert, ui.i18n.t("conn-cert-changed")),
            ConnectionState::Disconnected => (tk.alert, ui.i18n.t("conn-disconnected")),
        };
        let l_3d = ui.i18n.t("nav-3d");
        let l_dash = ui.i18n.t("nav-dashboard");
        let l_list = ui.i18n.t("nav-list");
        let l_editor = ui.i18n.t("nav-editor");
        let l_theme = ui.i18n.t("nav-theme");
        let l_settings = ui.i18n.t("nav-settings");
        let active_nav = ui.page.nav_target();
        let mut clicked_nav = None;
        let header_h = if bp == crate::ds::layout::Breakpoint::Desktop {
            crate::ds::nav::Header::HEIGHT_DESKTOP
        } else {
            crate::ds::nav::Header::HEIGHT_COMPACT
        };
        if bp == crate::ds::layout::Breakpoint::Phone {
            let tab_items = [
                crate::ds::nav::NavItem {
                    id: NavTarget::Scene3d,
                    icon: crate::ds::icon::Icon::Box,
                    label: l_3d.as_ref(),
                },
                crate::ds::nav::NavItem {
                    id: NavTarget::Dashboard,
                    icon: crate::ds::icon::Icon::LayoutGrid,
                    label: l_dash.as_ref(),
                },
                crate::ds::nav::NavItem {
                    id: NavTarget::List,
                    icon: crate::ds::icon::Icon::List,
                    label: l_list.as_ref(),
                },
                crate::ds::nav::NavItem {
                    id: NavTarget::Settings,
                    icon: crate::ds::icon::Icon::SlidersHorizontal,
                    label: l_settings.as_ref(),
                },
            ];
            egui::Panel::bottom("fl-tab-bar")
                .frame(egui::Frame::NONE)
                .show_separator_line(false)
                .resizable(false)
                .exact_size(crate::ds::nav::TabBar::<NavTarget>::HEIGHT)
                .show(root, |area| {
                    let r = area.max_rect();
                    ui.tab_bar_rect = Some(r);
                    clicked_nav = crate::ds::nav::TabBar::new(&tab_items, Some(active_nav))
                        .show_with_rects(area, r, &mut ui.nav_rects);
                });
        }

        // Top header bar (P8.3.1, P8.3.3)
        let device_settings_stub = crate::app::settings::DeviceSettings {
            device_name: ui.device_name_setting.clone(),
            ..Default::default()
        };
        let device_name = crate::app::settings::effective_device_name(
            &device_settings_stub,
            &ui.process,
            &app.replica,
        );
        let initials = crate::app::settings::initials(device_name);
        let proc_role = ui.i18n.t(ui.process.role.key());
        let role_line = match app.replica.role() {
            Some(floorlight_protocol::Role::Admin) => {
                format!("{proc_role} · {}", ui.i18n.t("nav-role-admin"))
            }
            Some(floorlight_protocol::Role::Controller) => {
                format!("{proc_role} · {}", ui.i18n.t("nav-role-controller"))
            }
            Some(floorlight_protocol::Role::Viewer) => {
                format!("{proc_role} · {}", ui.i18n.t("nav-role-viewer"))
            }
            None => proc_role.into_owned(),
        };
        let version_mismatch = app.replica.hub_version().and_then(|hub_v| {
            (hub_v != ui.process.version).then(|| {
                let mut args = crate::FluentArgs::new();
                args.set("hub", hub_v.to_owned());
                args.set("client", ui.process.version.to_owned());
                ui.i18n
                    .t_args("nav-version-mismatch", Some(&args))
                    .into_owned()
            })
        });
        let house_label = if house.name.trim().is_empty() {
            "floorlight"
        } else {
            house.name.as_str()
        };
        let page_label = ui.i18n.t(ui.page.label_key());
        let search_hint = ui.i18n.t("nav-search-hint");
        let ha_label = ui.i18n.t("nav-ha-label");
        let shortcut = if cfg!(target_os = "macos") {
            "Cmd K"
        } else {
            "Ctrl K"
        };
        let mut header_out = crate::ds::nav::HeaderOut::default();
        egui::Panel::top("fl-header")
            .frame(egui::Frame::NONE)
            .show_separator_line(false)
            .resizable(false)
            .exact_size(header_h)
            .show(root, |area| {
                let r = area.max_rect();
                ui.header_rect = Some(r);
                header_out = crate::ds::nav::Header {
                    house: house_label,
                    page: page_label.as_ref(),
                    search_hint: search_hint.as_ref(),
                    shortcut,
                    ha_label: ha_label.as_ref(),
                    ha_status: conn_col,
                    notices: crate::alerts_ui::badge_count(app.replica.alerts(), &ui.alerts),
                    initials: &initials,
                    device: device_name,
                    role: &role_line,
                    version_mismatch: version_mismatch.as_deref(),
                    traffic_lights: ui.window_chrome.traffic_lights,
                }
                .show(area, r);
            });
        ui.header_out = header_out;
        // the navigation tabs under the header (design system v2: they replace the rail)
        if bp != crate::ds::layout::Breakpoint::Phone {
            let mut tab_items = vec![
                crate::ds::nav::NavItem {
                    id: NavTarget::Scene3d,
                    icon: crate::ds::icon::Icon::Box,
                    label: l_3d.as_ref(),
                },
                crate::ds::nav::NavItem {
                    id: NavTarget::Dashboard,
                    icon: crate::ds::icon::Icon::LayoutGrid,
                    label: l_dash.as_ref(),
                },
                crate::ds::nav::NavItem {
                    id: NavTarget::List,
                    icon: crate::ds::icon::Icon::List,
                    label: l_list.as_ref(),
                },
            ];
            if show_editor {
                tab_items.push(crate::ds::nav::NavItem {
                    id: NavTarget::Editor,
                    icon: crate::ds::icon::Icon::PencilRuler,
                    label: l_editor.as_ref(),
                });
            }
            tab_items.push(crate::ds::nav::NavItem {
                id: NavTarget::Settings,
                icon: crate::ds::icon::Icon::SlidersHorizontal,
                label: l_settings.as_ref(),
            });
            let actions = [crate::ds::nav::NavItem {
                id: NavTarget::Theme,
                icon: crate::ds::icon::Icon::Sun,
                label: l_theme.as_ref(),
            }];
            egui::Panel::top("fl-nav-tabs")
                .frame(egui::Frame::NONE)
                .show_separator_line(false)
                .resizable(false)
                .exact_size(crate::ds::nav::NavTabs::<NavTarget>::HEIGHT)
                .show(root, |area| {
                    let r = area.max_rect();
                    ui.rail_rect = None;
                    let left = tk.page_margin(r.width());
                    if let Some(c) =
                        crate::ds::nav::NavTabs::new(&tab_items, &actions, Some(active_nav))
                            .left(left)
                            .show(area, r, &mut ui.nav_rects)
                    {
                        clicked_nav = Some(c);
                    }
                });
            // the header grows by the tab row: the stage starts below both
            if let Some(h) = ui.header_rect.as_mut() {
                h.max.y += crate::ds::nav::NavTabs::<NavTarget>::HEIGHT;
            }
        }
        if header_out.ha_rect.is_positive() {
            ui.nav_rects
                .push((NavTarget::Connection, header_out.ha_rect));
        }
        match clicked_nav {
            Some(NavTarget::Scene3d) => ui.page_request = Some(Page::Scene3d),
            Some(NavTarget::Dashboard) => ui.page_request = Some(Page::Dashboard),
            Some(NavTarget::List) => ui.page_request = Some(Page::List),
            Some(NavTarget::Editor) => ui.page_request = Some(Page::Editor),
            Some(NavTarget::Settings) => {
                // the tab bar opens the phone's list of tabs (P8.8.1)
                ui.settings.phone_list = true;
                ui.page_request = Some(Page::Settings(ui.settings.tab));
            }
            Some(NavTarget::Theme) => ui.theme_popover_open = !ui.theme_popover_open,
            Some(NavTarget::Connection) => ui.conn_popover_open = !ui.conn_popover_open,
            None => {}
        }
        // the command palette (P8.5.3): the header's search field opens it too
        if header_out.search && !ui.palette.open {
            ui.palette.open();
        }
        if ui.palette.open {
            ui.search
                .ensure(house_rev, house, &ui.hidden, &app.replica, &ui.i18n, admin);
            if let Some(i) =
                crate::ds::nav::palette::show(root.ctx(), &mut ui.palette, &ui.search, &ui.i18n)
            {
                ui.palette_pick = ui.search.item(i).map(|it| it.target.clone());
            }
        }
        // the bell and its list (P8.5.2)
        ui.alerts.prune(app.replica.alerts());
        ui.bell_rect =
            (header_out.bell_rect != egui::Rect::NOTHING).then_some(header_out.bell_rect);
        if header_out.bell {
            ui.alerts.open = !ui.alerts.open;
        }
        if ui.alerts.open
            && let Some(anchor) = ui.bell_rect
            && let Some(a) = crate::alerts_ui::show(
                &mut ui.alerts,
                root.ctx(),
                anchor,
                &app.replica,
                &ui.i18n,
                unix_ms,
            )
        {
            ui.alert_action = Some(a);
        }
        if header_out.house && admin {
            ui.house_popover_open = !ui.house_popover_open;
            if ui.house_popover_open && app.hub_settings().is_none() {
                ui.hub_settings_action =
                    Some(crate::panels::hub_settings::HubSettingsAction::Refresh);
            }
        }
        // the HA chip opens the connection popover: state, HA settings, pair a device
        if header_out.ha {
            ui.conn_popover_open = !ui.conn_popover_open;
        }
        let _ = (conn_tip.as_ref(), l_theme.as_ref());
        // Theme popover anchored to the rail's Theme button (P8.3.1)
        if let Some(theme_anchor) = ui.nav_rect(NavTarget::Theme) {
            let t_title = ui.i18n.t("nav-theme");
            let t_dark = ui.i18n.t("nav-theme-dark");
            let t_light = ui.i18n.t("nav-theme-light");
            let t_all = ui.i18n.t("nav-theme-all");
            let t_locked = ui.i18n.t("theme-locked");
            let locked = |k| {
                app.replica.profile().is_some_and(|(_, v)| {
                    v.is_locked(floorlight_protocol::FieldKey::ThemeMode) || v.is_locked(k)
                })
            };
            // every theme the hub knows, with its colours (themes v3); the built-ins offline
            let pals = app
                .replica
                .theme()
                .map_or(&ui.builtin_palettes[..], |t| &t.palettes[..]);
            let pout = crate::ds::nav::ThemePopover {
                anchor: theme_anchor,
                palettes: pals,
                active_name: ui.active_theme_name.as_deref(),
                title: t_title.as_ref(),
                dark_label: t_dark.as_ref(),
                light_label: t_light.as_ref(),
                all_themes_label: admin.then_some(t_all.as_ref()),
                locked_dark: locked(floorlight_protocol::FieldKey::ThemeDark),
                locked_light: locked(floorlight_protocol::FieldKey::ThemeLight),
                locked_hint: t_locked.as_ref(),
            }
            .show(
                root.ctx(),
                &mut ui.theme_popover_open,
                &mut ui.theme_popover_rects,
            );
            if let Some(name) = pout.picked {
                ui.theme_pick_request = Some(name);
            }
            if pout.open_hub_settings {
                ui.page_request = Some(Page::Settings(crate::panels::settings::Tab::Hub));
            }
        }
        // The connection dot's popover: the state and, for admins, "Pair a device" (P8.12.3)
        if ui.conn_popover_open
            && let Some(anchor) = ui.nav_rect(NavTarget::Connection)
        {
            let mut pair = false;
            let mut open_ha = false;
            crate::ds::surfaces::Popover::new("rail-connection", anchor)
                .width(220.0)
                .show(root.ctx(), &mut ui.conn_popover_open, |area| {
                    area.horizontal(|area| {
                        let (r, _) =
                            area.allocate_exact_size(egui::vec2(10.0, 16.0), egui::Sense::hover());
                        crate::ds::surfaces::StatusDot::paint(
                            area.painter(),
                            r.center(),
                            8.0,
                            conn_col,
                        );
                        area.label(crate::ds::text::small(conn_tip.as_ref(), &tk).color(tk.text));
                    });
                    area.add_space(tk.space[2]);
                    open_ha = crate::ds::widgets::Button::new(&ui.i18n.t("nav-ha-label"))
                        .kind(crate::ds::widgets::ButtonKind::Secondary)
                        .size(crate::ds::widgets::ButtonSize::S)
                        .icon(crate::ds::icon::Icon::SlidersHorizontal)
                        .show(area)
                        .clicked();
                    if admin {
                        area.add_space(tk.space[1]);
                        pair = crate::ds::widgets::Button::new(&ui.i18n.t("devices-pair"))
                            .kind(crate::ds::widgets::ButtonKind::Secondary)
                            .size(crate::ds::widgets::ButtonSize::S)
                            .icon(crate::ds::icon::Icon::Smartphone)
                            .show(area)
                            .clicked();
                    }
                });
            if pair {
                ui.conn_popover_open = false;
                ui.page_request = Some(Page::Settings(crate::panels::settings::Tab::Devices));
            }
            if open_ha {
                ui.conn_popover_open = false;
                ui.page_request = Some(Page::Settings(if admin {
                    crate::panels::settings::Tab::HomeAssistant
                } else {
                    crate::panels::settings::Tab::Device
                }));
            }
        }
        // House picker popover in the header breadcrumb (P7.6.3 / P8.3.1, admin only)
        if ui.house_popover_open && admin {
            let mut close_house = false;
            crate::ds::surfaces::Popover::new("header-house-picker", header_out.house_rect)
                .width(220.0)
                .show(root.ctx(), &mut ui.house_popover_open, |area| {
                    if let Some(hs) = app.hub_settings()
                        && !hs.houses.is_empty()
                    {
                        for stem in &hs.houses {
                            let active = hs.house.as_deref() == Some(stem.as_ref());
                            let resp = crate::ds::widgets::MenuItem::new(stem.as_ref())
                                .selected(active)
                                .show(area);
                            if resp.clicked() {
                                if !active {
                                    ui.hub_settings_action = Some(
                                        crate::panels::hub_settings::HubSettingsAction::SelectHouse(
                                            stem.to_string(),
                                        ),
                                    );
                                }
                                close_house = true;
                            }
                        }
                    } else {
                        area.label(crate::ds::text::small(house_label, &tk));
                    }
                });
            if close_house {
                ui.house_popover_open = false;
            }
        }

        // the stage: right of the rail, between the header and the phone tab bar
        let mut stage = root.ctx().content_rect();
        if let Some(r) = ui.rail_rect {
            stage.min.x = stage.min.x.max(r.max.x);
        }
        if let Some(r) = ui.header_rect {
            stage.min.y = stage.min.y.max(r.max.y);
        }
        if let Some(r) = ui.tab_bar_rect {
            stage.max.y = stage.max.y.min(r.min.y);
        }
        // the host's setup screen is about connecting: no "connecting" banner over it
        if !ui.host_setup
            && let Some(tab) =
                crate::hud::connection_banner_in(root.ctx(), stage, &ui.i18n, connection, admin)
        {
            ui.page_request = Some(Page::Settings(tab));
        }
        host.host_ui(root.ctx(), &ui.i18n);
        // panels first: the free rect (pointer routing, chrome) must exclude them, or a
        // drag on a panel's slider orbits the camera (P5.F.4)
        // a station has no single entity: its own panel (P4.3.1)
        ui.panel_rect = None;
        ui.panel_next_rect = None;
        ui.open_camera = None;
        if ui.page == Page::Scene3d {
            let station = ui.panel.as_ref().and_then(|p| {
                house.floors.iter().enumerate().find_map(|(fi, f)| {
                    f.objects
                        .iter()
                        .find(|o| o.id == p.object)
                        .and_then(|o| o.station.as_ref().map(|b| (fi, o, b)))
                })
            });
            if let (Some((fi, o, b)), Some(panel)) = (station, ui.panel.as_mut()) {
                // the station in the panel frame (P8.4.4): KPI tiles and the profile
                let profiles = crate::profiles::ProfileRegistry::builtin();
                let size = root.max_rect().size();
                let mut info = crate::panel::PanelInfo {
                    icon: Some(crate::ds::icon::Icon::Activity),
                    sub: floorlight_house::rooms::room_at(
                        &house.floors[fi],
                        glam::Vec2::new(o.pos.0, o.pos.1),
                    )
                    .map(|r| r.name.clone())
                    .unwrap_or_default(),
                    top: ui.scene_chrome.title_rect.map(|r| r.max.y + 20.0),
                    ..Default::default()
                };
                if let Some(p) = profiles.resolve(b) {
                    info.chips.push(p.id().to_owned());
                }
                let title = ui.i18n.t("station-panel-title").into_owned();
                let (i18n, replica) = (&ui.i18n, &app.replica);
                let out = panel.show_custom(
                    root,
                    PanelLayout::for_size(size.x, size.y),
                    &title,
                    &info,
                    i18n,
                    &mut |ui| {
                        crate::overlay::station::station_body(ui, i18n, replica, b, &profiles)
                    },
                );
                ui.panel_rect = Some(out.rect);
                if out.close {
                    ui.panel = None;
                }
            } else if let Some(panel) = &mut ui.panel {
                let size = root.max_rect().size();
                let remote = house
                    .floors
                    .iter()
                    .flat_map(|f| &f.objects)
                    .find(|o| o.id == panel.object)
                    .and_then(|o| o.remote.as_ref())
                    .map(floorlight_house::Entity::to_ref);
                let target = app
                    .panel_target(&panel.object)
                    .map(|(id, state, kind)| PanelTarget {
                        id,
                        state,
                        kind,
                        artwork: match kind.id() {
                            "media" => artwork.lookup(&app.replica, id),
                            "camera" => ui.cameras.picture(id).map(|p| p.0),
                            _ => None,
                        },
                        replica: Some(&app.replica),
                        object_remote: remote.as_ref(),
                        camera: (kind.id() == "camera").then(|| {
                            let pic = ui.cameras.picture(id);
                            crate::devices::CameraInfo {
                                size: pic.map_or(egui::vec2(16.0, 9.0), |p| p.1),
                                taken_unix_ms: pic.map_or(0, |p| p.2),
                                unavailable: ui.cameras.unavailable(id),
                                now_unix_ms: unix_ms,
                            }
                        }),
                    });
                ui.open_camera = target
                    .as_ref()
                    .filter(|t| t.kind.id() == "camera")
                    .map(|t| t.id.clone());
                panel.missing = target
                    .is_none()
                    .then(|| {
                        house
                            .floors
                            .iter()
                            .flat_map(|f| &f.objects)
                            .find(|o| o.id == panel.object)
                            .and_then(|o| o.entity.as_ref())
                            .map(|e| e.0.to_string())
                    })
                    .flatten();
                let mut info = panel_info(app, house, &panel.object, &ui.i18n, unix_ms);
                info.top = ui.scene_chrome.title_rect.map(|r| r.max.y + 20.0);
                let out = panel.show(
                    root,
                    PanelLayout::for_size(size.x, size.y),
                    target,
                    &info,
                    &ui.i18n,
                    now_ms,
                    // a viewer sees the controls disabled (review M6)
                    connection == ConnectionState::Connected && app.can_command(),
                );
                ui.panel_rect = Some(out.rect);
                ui.panel_next_rect = out.next_rect;
                panel_out = Some(out);
            } else if let Some(sheet) = &mut ui.room {
                // the room sheet (1.3 room control) in the panel frame
                match crate::features::room::RoomVm::build(
                    house,
                    sheet.floor,
                    &sheet.room,
                    &app.replica,
                ) {
                    Some(vm) => {
                        let size = root.max_rect().size();
                        let info = crate::panel::PanelInfo {
                            icon: Some(crate::ds::icon::Icon::House),
                            sub: ui.i18n.t("room-sheet-sub").into_owned(),
                            top: ui.scene_chrome.title_rect.map(|r| r.max.y + 20.0),
                            ..Default::default()
                        };
                        let enabled = connection == ConnectionState::Connected && app.can_command();
                        let (i18n, replica, memory) = (&ui.i18n, &app.replica, &mut sheet.memory);
                        let mut commands = Vec::new();
                        let mut out = sheet.panel.show_custom(
                            root,
                            PanelLayout::for_size(size.x, size.y),
                            &vm.name,
                            &info,
                            i18n,
                            &mut |ui| {
                                commands = crate::features::room_view::room_controls(
                                    ui, &vm, replica, memory, i18n, now_ms, enabled,
                                );
                            },
                        );
                        ui.panel_rect = Some(out.rect);
                        if out.close {
                            ui.room = None;
                        }
                        out.commands = commands;
                        out.close = false;
                        panel_out = Some(out);
                    }
                    // the room is gone (house edited): close the sheet
                    None => ui.room = None,
                }
            }
        }
        // the model centres in the stage beside the docked panel (design §5.2)
        let screen = root.ctx().content_rect();
        let stage_mapping = if ui.page == Page::Scene3d {
            // short screens: between the title block and the bottom pills (preview 6)
            let short = (!crate::scene_chrome::shows_display_title(screen.size())).then(|| {
                let top = ui
                    .scene_chrome
                    .title_rect
                    .map_or(screen.min.y + 120.0, |r| r.max.y + 8.0);
                let left = ui.rail_rect.map_or(screen.min.x, |r| r.max.x);
                egui::Rect::from_min_max(
                    egui::pos2(left, top),
                    egui::pos2(screen.max.x, screen.max.y - 72.0),
                )
            });
            stage_map(screen, ui.panel_rect, short)
        } else {
            [0.0, 0.0, 1.0]
        };
        ui.stage = stage_mapping;
        if stage_mapping
            .iter()
            .zip(app.camera.stage_target())
            .any(|(a, b)| (a - b).abs() > 1e-4)
        {
            root.ctx().request_repaint();
        }
        // the floating info card, left of the tool column (P8.4.4)
        ui.info_card_rect = None;
        if ui.page == Page::Scene3d
            && let Some(target) = ui.info_card.clone()
        {
            match crate::info_card::card_model(&target, &app.replica, house, &ui.i18n, unix_ms) {
                Some(card) => {
                    let screen = root.ctx().content_rect();
                    let top_right = ui
                        .scene_chrome
                        .tool_rect(crate::scene_chrome::SceneTool::ZoomIn)
                        .map_or(egui::pos2(screen.max.x - 72.0, screen.min.y + 72.0), |r| {
                            egui::pos2(r.min.x - 16.0, r.min.y)
                        });
                    let out = crate::info_card::show(root.ctx(), top_right, &card, &ui.i18n);
                    ui.info_card_rect = out.rect;
                    match out.action {
                        Some(crate::info_card::CardAction::OpenDashboard(id)) => {
                            *overlay_dashboard = Some(id);
                            ui.info_card = None;
                        }
                        Some(crate::info_card::CardAction::OpenPanel(o)) => {
                            *overlay_open = Some(o);
                        }
                        None => {}
                    }
                    if out.close {
                        ui.info_card = None;
                    }
                }
                None => ui.info_card = None,
            }
        }
        // the on-screen keyboard is a panel too (P6.3.1)
        let want_osk = crate::osk::Osk::wanted(
            ui.osk_mode,
            ui.kiosk,
            ui.touch_editor,
            ui.last_touch,
            ui.osk.target().is_some(),
        );
        ui.osk.show(root, &ui.i18n, want_osk);
        // the object list sidebar (kept for editor P7.6.4 and legacy side-panel callers;
        // full page lives on Page::List)
        let full_editor = editor
            .as_ref()
            .is_some_and(|e| e.scope == EditorScope::Full);
        let assign_to = editor
            .as_ref()
            .filter(|_| full_editor)
            .and_then(|e| e.selected_object(house))
            .map(|o| (o.id.as_str(), &o.kind));
        if matches!(ui.page, Page::Scene3d | Page::Editor)
            && (editor.is_none() || full_editor)
            && let Some(a) = ui.objects.show(
                root,
                &ui.i18n,
                // the editor works on everything; the viewer hides (P10.6.3)
                if editor.is_none() {
                    ui.shown_house.as_ref().unwrap_or(house)
                } else {
                    house
                },
                &app.replica,
                crate::lists::DeviceSource {
                    entities: app.entities().map(|(_, l)| l),
                    refused: app.entities_refused(),
                    assign_to,
                    hidden: if editor.is_none() {
                        Some(&ui.hidden)
                    } else {
                        None
                    },
                },
            )
        {
            ui.list_action = Some(a);
        }
        // a bottom sheet covers the stage's lower part: the chrome stays above it (P8.4.1)
        let mut free_now = root.available_rect_before_wrap();
        if let Some(r) = ui.panel_rect
            && r.max.y >= free_now.max.y - 0.5
            && r.width() >= free_now.width() - 0.5
        {
            free_now.max.y = free_now.max.y.min(r.min.y).max(free_now.min.y);
        }
        ui.egui_free_rect = Some(free_now);
        ui.chrome.begin(free_now);
        let build_settings_view = || match (ui.process.role, app.replica.hub_link()) {
            (crate::app::settings::ProcessRole::Client, Some(ConnectionState::Connected))
            | (crate::app::settings::ProcessRole::Web, _) => {
                crate::panels::settings::HubStatus::Reachable {
                    version: app.replica.hub_version().map(Into::into),
                }
            }
            (crate::app::settings::ProcessRole::Client, Some(s)) => {
                crate::panels::settings::HubStatus::Unreachable(s)
            }
            (crate::app::settings::ProcessRole::Client, None) => {
                crate::panels::settings::HubStatus::Unreachable(ConnectionState::Connecting)
            }
            _ => crate::panels::settings::HubStatus::NotAClient,
        };
        if let Some(e) = editor.as_mut() {
            let vp = root.max_rect().size();
            // the editor shell (P8.7.1): context bar, inspector, tool rail
            // the touch editor and its PIN are native only (plan, Task 3.3.1)
            let clicks = crate::editor::chrome::context_bar(
                root,
                &mut ui.editor_chrome,
                &ui.i18n,
                e,
                house,
                !cfg!(target_arch = "wasm32"),
            );
            crate::editor::chrome::inspector(
                root,
                &mut ui.editor_chrome,
                &ui.i18n,
                e,
                house,
                app.replica.dashboards(),
                bp,
            );
            let stage = root.available_rect_before_wrap();
            ui.egui_free_rect = Some(stage);
            crate::editor::chrome::tool_rail(root.ctx(), &mut ui.editor_chrome, &ui.i18n, e, stage);
            crate::editor::chrome::keys_hint(root.ctx(), &ui.i18n, stage);
            if e.needs_fit {
                // free stage: right of the tool rail, left of the inspector
                let free = egui::Rect::from_min_max(
                    egui::pos2(stage.min.x + 80.0, stage.min.y + 16.0),
                    egui::pos2(stage.max.x - 16.0, stage.max.y - 32.0),
                );
                e.fit_to_stage(house, free, Vec2::new(vp.x, vp.y));
            }
            let plan_clip = stage;
            ui.import_request |= clicks.import;
            if clicks.undo || clicks.redo {
                ui.editor_undo = Some(clicks.redo);
            }
            ui.editor_save |= clicks.save;
            if let Some(i) = clicks.floor {
                ui.floor_request = Some(Some(i));
            }
            if clicks.dashboards {
                ui.dashboard_setup_action = Some(ui.dashboard_setup.open(app.replica.dashboards()));
            }
            if clicks.touch_pin {
                ui.pin_setup = Some(String::new());
            }
            if clicks.list {
                ui.objects.open = !ui.objects.open;
            }
            if clicks.save_view {
                ui.view_save = Some((String::new(), false));
            }
            if let Some((name, home)) = &mut ui.view_save {
                let mut done = false;
                let mut cancel = false;
                let title = ui.i18n.t("views-save");
                crate::ds::surfaces::Dialog::new("view-save", &title)
                    .width(300.0)
                    .show(root.ctx(), |w| {
                        use crate::ds::widgets::{Button, ButtonKind, Checkbox, TextField};
                        TextField::new(name).show(w);
                        Checkbox::new(home, &ui.i18n.t("views-home")).show(w);
                        w.horizontal(|w| {
                            done = Button::new(&ui.i18n.t("editor-ok"))
                                .kind(ButtonKind::Primary)
                                .show(w)
                                .clicked()
                                && !name.trim().is_empty();
                            cancel = Button::new(&ui.i18n.t("editor-cancel"))
                                .kind(ButtonKind::Ghost)
                                .show(w)
                                .clicked();
                        });
                    });
                if done {
                    ui.view_save_done = ui.view_save.take();
                } else if cancel {
                    ui.view_save = None;
                }
            }
            e.show_room_prompt(root.ctx(), &ui.i18n);
            e.show_station_form(root.ctx(), &ui.i18n, app.entities(), Some(&app.replica));
            e.show_floors(root.ctx(), &ui.i18n, house);
            e.show_wall_view(root.ctx(), &ui.i18n, house);
            e.show_triggers(root.ctx(), &ui.i18n, house, app.entities().map(|(_, l)| l));
            e.show_picker(
                root.ctx(),
                &ui.i18n,
                app.entities(),
                app.entities_refused(),
                Some(&app.replica),
            );
            if e.view == EditorView::Plan {
                e.draw_plan(root, house, Vec2::new(vp.x, vp.y), background, plan_clip);
            }
        } else {
            match ui.page {
                Page::Dashboard => {
                    ui.egui_free_rect = None;
                    let now_unix_s = (unix_ms > 0).then_some((unix_ms / 1_000) as i64);
                    ui.dashboard
                        .show_page(root, &ui.i18n, &app.replica, now_unix_s, admin);
                    // "Thresholds" opens the dashboard setup (P8.6.2)
                    if std::mem::take(&mut ui.dashboard.setup_request) {
                        ui.settings_action =
                            Some(crate::panels::settings::SettingsAction::Dashboards);
                    }
                }
                Page::List => {
                    ui.egui_free_rect = None;
                    if let Some(a) = ui.objects.show_page(
                        root,
                        &ui.i18n,
                        ui.shown_house.as_ref().unwrap_or(house),
                        &app.replica,
                        crate::lists::DeviceSource {
                            entities: app.entities().map(|(_, l)| l),
                            refused: app.entities_refused(),
                            assign_to: None,
                            hidden: Some(&ui.hidden),
                        },
                    ) {
                        ui.list_action = Some(a);
                    }
                }
                Page::Settings(_) => {
                    ui.egui_free_rect = None;
                    let hub_status = build_settings_view();
                    let views: Vec<String> = house.views.iter().map(|v| v.name.clone()).collect();
                    let rooms = crate::panels::settings::room_choices(house);
                    let floors = crate::panels::settings::floor_choices(house);
                    let players = crate::media_bar::players(&app.replica);
                    let quick = crate::quick_bar::candidates(&app.replica);
                    let tts = crate::panels::hub_settings::tts_engines(&app.replica);
                    let view = crate::panels::settings::SettingsView {
                        players: &players,
                        quick: &quick,
                        tts: &tts,
                        profiles: app.profiles(),
                        me: app.replica.profile().and_then(|(k, _)| k.copied()),
                        other: app.other_profile(),
                        announce_test: app.announce_test(),
                        info: &ui.process,
                        kiosk: ui.kiosk,
                        admin,
                        control: app
                            .replica
                            .role()
                            .is_some_and(|r| r >= floorlight_protocol::Role::Controller),
                        hub: ui.hub,
                        hub_settings: app.hub_settings(),
                        hub_status,
                        themes: app.replica.theme().map_or(&[][..], |t| &t.palettes[..]),
                        devices: app.devices(),
                        pair_code: app.pair_code(),
                        theme_result: app.theme_imported(),
                        backups: app.backups(),
                        ha_login: app.ha_login(),
                        ha_login_wrong_code: app.ha_login_wrong_code(),
                        bundle_preview: app.bundle_preview(),
                        bundle_result: app.bundle_result(),
                        restore_error: app.restore_error(),
                        house_error: app.house_error(),
                        secure: app.hub_settings().is_some_and(|h| h.credentials_allowed),
                        views: &views,
                        rooms: &rooms,
                        floors: &floors,
                        unix_ms,
                        ha_connection: app.replica.connection(),
                        ha_info: app.replica.ha_info().map(|h| (&*h.version, h.entity_count)),
                        palettes: &ui.builtin_palettes,
                        profile: app.replica.profile().map(|(_, v)| v),
                    };
                    ui.settings.prompt_open = ui.leave_prompt.is_some();
                    if let Some(a) = ui.settings.show_page(root, &ui.i18n, view) {
                        ui.settings_action = Some(a);
                    }
                    if let Some(tab) = ui.settings.leave_request.take() {
                        ui.leave_prompt = Some(LeaveTarget::Page(Page::Settings(tab)));
                    }
                    ui.set_page(Page::Settings(ui.settings.tab));
                }
                Page::Scene3d | Page::Editor => {
                    // no house and no Home Assistant: the welcome card (P8.6.5); connected
                    // admin with no house yet: draw or import (P8.R.4)
                    if ui.page == Page::Scene3d
                        && editor.is_none()
                        && !ui.host_setup
                        && let Some(mode) = crate::first_run::first_run(house, &app.replica)
                        && let Some(p) = crate::first_run::show(root.ctx(), stage, &ui.i18n, mode)
                    {
                        use crate::first_run::FirstRunPick;
                        match p {
                            FirstRunPick::Hub => {
                                ui.page_request =
                                    Some(Page::Settings(crate::panels::settings::Tab::Device));
                            }
                            FirstRunPick::HomeAssistant => {
                                ui.page_request = Some(Page::Settings(if admin {
                                    crate::panels::settings::Tab::HomeAssistant
                                } else {
                                    crate::panels::settings::Tab::Device
                                }));
                            }
                            FirstRunPick::Import => ui.import_request = true,
                            FirstRunPick::Draw => ui.page_request = Some(Page::Editor),
                        }
                    }
                    let free = ui.chrome.free();
                    let chrome_out = crate::scene_chrome::show(
                        root.ctx(),
                        &mut ui.scene_chrome,
                        crate::scene_chrome::SceneChromeCtx {
                            free,
                            stage,
                            house,
                            hidden: &ui.hidden,
                            replica: &app.replica,
                            i18n: &ui.i18n,
                            active_floor: app.active_floor(),
                            connection,
                            sun: app.replica.sun(),
                            allow_import: viewer_import_allowed(ui.touch_editor),
                            alerts: {
                                let (all, warn) =
                                    crate::alerts_ui::counts(app.replica.alerts(), &ui.alerts);
                                (
                                    all,
                                    warn,
                                    crate::alerts_ui::worst_color(
                                        app.replica.alerts(),
                                        &ui.alerts,
                                        &tk,
                                    ),
                                )
                            },
                            heat: prefs.heatmap.map(|value| crate::heat::MiniScale {
                                value,
                                rooms: heat_rooms,
                                sources: heat_sources,
                            }),
                            kiosk: ui.kiosk,
                            media_show: ui.media_bar.settings.show,
                            heat_extra: heat_entries,
                            heat_extra_on: ui.heat_extra.as_ref(),
                        },
                        &mut ui.wall_mode,
                        &mut ui.exploded,
                        prefs,
                    );
                    if let Some(on) = chrome_out.media_show {
                        ui.media_show_request = Some(on);
                    }
                    if let Some(src) = chrome_out.heat_extra {
                        ui.heat_extra = src;
                        ui.heat_extra_changed = true;
                    }
                    if let Some(cam) = chrome_out.camera {
                        ui.camera_action = Some(cam);
                    }
                    if let Some(choice) = chrome_out.floor {
                        ui.floor_request = Some(choice);
                    }
                    ui.view_choice = chrome_out.view;
                    if chrome_out.import {
                        ui.import_request = true;
                    }
                    // the media pill at the bottom centre (P8.11.1, ADR 0047); a bottom sheet
                    // (phone, compact) owns the bottom while it is open
                    let sheet_open = (ui.panel.is_some() || ui.info_card.is_some())
                        && bp != crate::ds::layout::Breakpoint::Desktop;
                    if editor.is_none() && !sheet_open {
                        let art = ui
                            .media_bar
                            .shown
                            .as_ref()
                            .and_then(|id| artwork.lookup(&app.replica, id));
                        overlay_cmds.extend(crate::media_bar::show(
                            root.ctx(),
                            &mut ui.media_bar,
                            crate::media_bar::PillCtx {
                                replica: &app.replica,
                                house,
                                i18n: &ui.i18n,
                                free,
                                artwork: art,
                                now_s: unix_ms as f64 / 1000.0,
                                now_ms,
                                dimmed: ui.dim_alpha > 0.0,
                                beside: crate::quick_bar::wanted_width(
                                    root.ctx(),
                                    &ui.quick_bar,
                                    &app.replica,
                                )
                                .unwrap_or(0.0),
                                commands: app.can_command(),
                            },
                        ));
                        overlay_cmds.extend(crate::quick_bar::show(
                            root.ctx(),
                            &mut ui.quick_bar,
                            crate::quick_bar::QuickCtx {
                                replica: &app.replica,
                                free,
                                media: ui.media_bar.rect,
                                now_ms,
                                commands: app.can_command(),
                            },
                        ));
                    } else {
                        ui.media_bar.rect = None;
                        ui.quick_bar.rect = None;
                    }
                    // the bottom bar is gone (P8.9.4): HUD, heat legend and the touch edit
                    // button stack from the stage's bottom left
                    ui.chrome.begin(free);
                    // the hovered dot of the heatmap's mini scale outlines its room (D32)
                    if let Some((f, r)) = ui.scene_chrome.heat_hover
                        && let Some(lift) = app.floor_lift(f)
                    {
                        let vp = root.ctx().content_rect().size();
                        crate::heat::paint_room_outline(
                            root.ctx(),
                            house,
                            f,
                            r,
                            lift,
                            app.camera.view_proj(Vec2::new(vp.x, vp.y)),
                            &tk,
                            free,
                        );
                    }
                    if let Some(t) = trigger_bar(root.ctx(), &mut ui.chrome, app, house) {
                        ui.trigger_request = Some(t);
                    }
                    if ui.touch_editor && ui.pin_entry.is_none() {
                        ui.touch_request =
                            super::touch_ui::edit_button(root.ctx(), &mut ui.chrome, &ui.i18n);
                    }
                }
            }
        }
        // An admin asked this device to identify itself (P10.5.4)
        identify_overlay(root.ctx(), ui, now_ms);
        // The save-or-discard question when leaving a dirty settings form (P8.6.3, P10.5.1)
        if ui.leave_prompt.is_some() {
            let tab = ui.settings.dirty_tab().unwrap_or(ui.settings.tab);
            let page = ui.i18n.t(tab.key()).into_owned();
            let mut args = crate::FluentArgs::new();
            args.set("page", page);
            let title = ui.i18n.t("settings-leave-title");
            let body = ui.i18n.t_args("settings-leave-body", Some(&args));
            let cancel = ui.i18n.t("settings-cancel");
            let discard = ui.i18n.t("settings-discard");
            let save = ui.i18n.t("settings-save");
            let mut answer = None;
            crate::ds::surfaces::Dialog::new("settings-leave-prompt", &title)
                .width(380.0)
                .show(root.ctx(), |w| {
                    w.label(crate::ds::text::body(body.as_ref(), &tk).color(tk.dim));
                    w.add_space(tk.space[3]);
                    w.with_layout(egui::Layout::right_to_left(egui::Align::Center), |w| {
                        if crate::ds::widgets::Button::new(save.as_ref())
                            .icon(crate::ds::icon::Icon::Save)
                            .kind(crate::ds::widgets::ButtonKind::Primary)
                            .show(w)
                            .clicked()
                        {
                            answer = Some(LeaveAction::Save);
                        }
                        if crate::ds::widgets::Button::new(discard.as_ref())
                            .kind(crate::ds::widgets::ButtonKind::Secondary)
                            .show(w)
                            .clicked()
                        {
                            answer = Some(LeaveAction::Discard);
                        }
                        if crate::ds::widgets::Button::new(cancel.as_ref())
                            .kind(crate::ds::widgets::ButtonKind::Ghost)
                            .show(w)
                            .clicked()
                        {
                            answer = Some(LeaveAction::Cancel);
                        }
                    });
                });
            if answer.is_some() {
                ui.leave_action = answer;
            }
        }
        // Unsaved editor changes prompt when navigating away from Page::Editor (P8.3.1, D9)
        if let Some(target) = ui.leave_editor_prompt {
            let mut cancel = false;
            let title = ui.i18n.t("editor-leave-title");
            let body = ui.i18n.t("editor-leave-body");
            let save_lbl = ui.i18n.t("editor-leave-save");
            let discard_lbl = ui.i18n.t("editor-leave-discard");
            let cancel_lbl = ui.i18n.t("editor-cancel");
            crate::ds::surfaces::Dialog::new("editor-leave-prompt", &title)
                .width(360.0)
                .show(root.ctx(), |w| {
                    w.label(crate::ds::text::body(body.as_ref(), &tk));
                    w.add_space(tk.space[2]);
                    w.horizontal(|w| {
                        if crate::ds::widgets::Button::new(save_lbl.as_ref())
                            .kind(crate::ds::widgets::ButtonKind::Primary)
                            .show(w)
                            .clicked()
                        {
                            ui.leave_editor_action = Some(LeaveEditorAction::SaveAndLeave(target));
                        }
                        if crate::ds::widgets::Button::new(discard_lbl.as_ref())
                            .kind(crate::ds::widgets::ButtonKind::Danger)
                            .show(w)
                            .clicked()
                        {
                            ui.leave_editor_action =
                                Some(LeaveEditorAction::DiscardAndLeave(target));
                        }
                        if crate::ds::widgets::Button::new(cancel_lbl.as_ref())
                            .kind(crate::ds::widgets::ButtonKind::Ghost)
                            .show(w)
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            if cancel {
                ui.leave_editor_prompt = None;
            }
        }
        // from the editor bar or the settings' hub tab
        if let Some(a) = ui
            .dashboard_setup
            .show(root.ctx(), &ui.i18n, app.entities())
        {
            ui.dashboard_setup_action = Some(a);
        }
        if let Some(entry) = &mut ui.pin_entry {
            ui.touch_request =
                super::touch_ui::pin_pad(root.ctx(), &ui.i18n, entry).or(ui.touch_request.take());
        }
        if let Some(entry) = &mut ui.pin_setup {
            ui.touch_request =
                super::touch_ui::pin_setup(root.ctx(), &ui.i18n, entry).or(ui.touch_request.take());
        }
        // notices become toasts (design system v2, ADR 0061)
        if let Some((text, until)) = ui.notice_text.take() {
            ui.toasts
                .push(crate::ds::surfaces::BannerKind::Info, text, until);
        }
        if let Some((key, until)) = ui.notice.take() {
            let text = ui.i18n.t(key).into_owned();
            ui.toasts
                .push(crate::ds::surfaces::BannerKind::Info, text, until);
        }
        {
            let mut area = root.ctx().content_rect();
            if let Some(r) = ui.header_rect {
                area.min.y = area.min.y.max(r.max.y);
            }
            if let Some(r) = ui.tab_bar_rect {
                area.max.y = area.max.y.min(r.min.y);
            }
            area.max.y -= ui.insets.bottom;
            ui.toasts.show(root.ctx(), area, now_ms);
        }
        if let Some((at, value, kind)) = app.adjust_bubble() {
            crate::features::adjust_view::value_bubble(root.ctx(), at, value, kind, &ui.i18n);
        }
        if let Some((pos, until)) = ui.blocked_hint {
            if now_ms < until {
                let hint = ui.i18n.t("ha-disconnected-tooltip");
                egui::Area::new(egui::Id::unique("blocked-hint"))
                    .fixed_pos(egui::pos2(pos.x + 12.0, pos.y + 12.0))
                    .order(egui::Order::Tooltip)
                    .show(root.ctx(), |area| {
                        egui::Frame::popup(area.style()).show(area, |area| {
                            area.label(hint.as_ref());
                        });
                    });
                // one more frame to take it away again
                root.ctx()
                    .request_repaint_after(Duration::from_millis(until - now_ms));
            } else {
                ui.blocked_hint = None;
            }
        }
        if let Some(object) = ui.confirm.clone() {
            match app.panel_target(&object) {
                Some((id, state, kind)) => {
                    let mut args = crate::FluentArgs::new();
                    args.set("name", crate::panel::display_name(id, state).to_owned());
                    let action = kind
                        .tap_label(state)
                        .map_or_else(|| ui.i18n.t("tap-confirm-run"), |k| ui.i18n.t(k));
                    args.set("action", action.to_string());
                    let text = ui.i18n.t_args("tap-confirm", Some(&args));
                    let (mut ok, mut cancel) = (false, false);
                    let mut open = true;
                    // a real modal: the scene under it takes no taps, Esc cancels (ADR 0061)
                    crate::ds::surfaces::Dialog::new("tap-confirm", text.as_ref())
                        .width(360.0)
                        .open(&mut open)
                        .show_with_footer(
                            root.ctx(),
                            |_| {},
                            |f| {
                                ok = crate::ds::widgets::Button::new(&ui.i18n.t("editor-ok"))
                                    .kind(crate::ds::widgets::ButtonKind::Primary)
                                    .show(f)
                                    .clicked();
                                cancel =
                                    crate::ds::widgets::Button::new(&ui.i18n.t("editor-cancel"))
                                        .show(f)
                                        .clicked();
                            },
                        );
                    cancel |= !open;
                    if ok {
                        ui.confirm_done = ui.confirm.take();
                    } else if cancel {
                        ui.confirm = None;
                    }
                }
                // the object or its entity is gone
                None => ui.confirm = None,
            }
        }
        let mut chrome = std::mem::take(&mut ui.chrome);
        ui.hud.show(
            root.ctx(),
            &mut chrome,
            &ui.i18n,
            ui.shown_stats(),
            rss,
            gpu_bytes,
        );
        ui.chrome = chrome;
        ui.osk.end_frame(root.ctx());
        // kiosk software dimming (P6.3.2)
        if ui.dim_alpha > 0.0 {
            let rect = root.ctx().content_rect();
            egui::Area::new(egui::Id::unique("kiosk-dim"))
                .order(egui::Order::Foreground)
                .fixed_pos(rect.min)
                .interactable(false)
                .show(root.ctx(), |area| {
                    let a = (ui.dim_alpha.clamp(0.0, 1.0) * 255.0) as u8;
                    area.painter()
                        .rect_filled(rect, 0.0, egui::Color32::from_black_alpha(a)); // style-ok: the dimming is black in every theme
                });
        }
    });
    host.egui_output(std::mem::take(&mut full.platform_output));
    (full, panel_out)
}

fn draw_egui(
    g: &mut Gfx,
    ctx: &egui::Context,
    view: &wgpu::TextureView,
    ui: &mut UiState,
    frame: EguiFrame<'_>,
    window_size: (u32, u32),
    host: &mut dyn Host,
) -> (
    Vec<wgpu::CommandBuffer>,
    Option<Duration>,
    Option<PanelOutput>,
) {
    let raw = host.egui_input();
    // `ps` on macOS is a process spawn: only pay for it while the HUD shows the value
    let rss = if ui.hud.visible {
        host.rss_bytes()
    } else {
        None
    };
    let info = UiInfo {
        rss,
        gpu_bytes: g.gpu.mem.total(),
        background: g.renderer.palette().background,
        unix_ms: host.unix_ms(),
    };
    let (mut full, panel_out) = build_ui(ctx, raw, ui, frame, info, host);
    let primitives = ctx.tessellate(full.shapes, full.pixels_per_point);
    // the surface may be smaller than the window (fit_surface): scale points to it
    let surface_scale = if window_size.0 > 0 {
        g.config.width as f32 / window_size.0 as f32
    } else {
        1.0
    };
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [g.config.width, g.config.height],
        pixels_per_point: full.pixels_per_point * surface_scale,
    };
    for (id, deltas) in &full.textures_delta.set {
        for delta in deltas {
            g.egui
                .update_texture(&g.gpu.device, &g.gpu.queue, *id, delta);
        }
    }
    let mut encoder = g
        .gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("egui"),
        });
    let mut cmds = g.egui.update_buffers(
        &g.gpu.device,
        &g.gpu.queue,
        &mut encoder,
        &primitives,
        &screen,
    );
    // blur the scene only under this frame's glass, before egui samples it (preview 5)
    crate::ds::surfaces::glass_rects(ctx, &mut g.glass);
    g.blur_regions.clear();
    let px = screen.pixels_per_point;
    for r in &g.glass {
        g.blur_regions
            .push([r.min.x * px, r.min.y * px, r.max.x * px, r.max.y * px]);
    }
    // the blur radius is in points: as soft on a Retina screen as at 1× (preview 5)
    g.renderer.set_backdrop_scale(&g.gpu, px);
    g.renderer.blur_backdrop(&mut encoder, &g.blur_regions);
    // blit the cached 3D scene onto the surface before egui paints over it (P8.2.1)
    g.renderer.present(&mut encoder, view);
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        g.egui.render(&mut pass, &primitives, &screen);
    }
    for id in &full.textures_delta.free {
        g.egui.free_texture(id);
    }
    // applied above; egui 0.37 asserts (debug builds) that a dropped delta was handled
    full.textures_delta.clear();
    cmds.push(encoder.finish());
    let repaint = full
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .map(|v| v.repaint_delay)
        .filter(|d| *d <= MAX_EGUI_REPAINT_DELAY);
    (cmds, repaint, panel_out)
}

/// Hands the renderer the sun in house coordinates (P5.2.2).
fn apply_sun(
    renderer: &mut Renderer,
    gpu: &floorlight_render::GpuContext,
    house: &floorlight_house::House,
    sun: Option<floorlight_protocol::SunState>,
) {
    renderer.set_sun(
        gpu,
        sun.map(|x| floorlight_render::sun_direction(&x, house.north_deg)),
        sun.is_some_and(|x| x.day),
    );
}

/// The bound sensor objects of `house` that may feed a room's climate (P5.F.3).
fn sensor_kinds(
    house: &House,
) -> Vec<(
    floorlight_protocol::EntityRef,
    Option<crate::overlay::format::ValueKind>,
)> {
    use floorlight_house::{ObjectKind, SensorKind};
    house
        .floors
        .iter()
        .flat_map(|f| &f.objects)
        .filter(|o| {
            matches!(
                o.kind,
                ObjectKind::Sensor(SensorKind::Climate | SensorKind::Generic)
            )
        })
        .filter_map(|o| o.entity.as_ref().map(floorlight_house::Entity::to_ref))
        .filter(|e| e.domain() == "sensor")
        .map(|e| (e, None))
        .collect()
}

/// The detail panel's frame content for `object` (P8.4.1): kind icon and position, sub
/// line, chips, the room's sensors and "changed … ago".
fn panel_info(
    app: &AppState,
    house: &floorlight_house::House,
    object: &floorlight_house::ObjectId,
    i18n: &I18n,
    unix_ms: u64,
) -> crate::panel::PanelInfo {
    use crate::ds::icon::Icon;
    use crate::overlay::format::{ValueKind, format_value};
    let mut info = crate::panel::PanelInfo::default();
    let Some((id, st, kind)) = app.panel_target(object) else {
        return info;
    };
    info.icon = Some(match kind.id() {
        "light" => Icon::Lightbulb,
        "switch" | "onoff" => Icon::Power,
        "contact" => Icon::DoorOpen,
        "cover" => Icon::Blinds,
        "climate" => Icon::Thermometer,
        "fan" => Icon::Fan,
        "lock" => Icon::Lock,
        "media" => Icon::Tv,
        "trigger" => Icon::Play,
        _ => Icon::Activity,
    });
    if let Some((n, total)) = app.kind_position(house, object) {
        let key = format!("panel-kind-{}", kind.id());
        let mut args = crate::FluentArgs::new();
        args.set("kind", i18n.t(&key).into_owned());
        args.set("pos", n as i64);
        args.set("total", total as i64);
        info.position = Some(i18n.t_args("panel-position", Some(&args)).into_owned());
    }
    // the room the object stands in
    let (floor, obj) = house
        .floors
        .iter()
        .enumerate()
        .find_map(|(fi, f)| f.objects.iter().find(|o| &o.id == object).map(|o| (fi, o)))
        .unzip();
    let room = floor.zip(obj).and_then(|(fi, o)| {
        let f = &house.floors[fi];
        floorlight_house::rooms::room_at(f, glam::Vec2::new(o.pos.0, o.pos.1)).and_then(|r| {
            f.rooms
                .iter()
                .position(|x| x.id == r.id)
                .map(|ri| (fi, ri, r))
        })
    });
    // sub line: room · state (· brightness)
    let mut sub: Vec<String> = Vec::new();
    if let Some((_, _, r)) = room {
        sub.push(r.name.clone());
    }
    // numbers through the shared formatter (F6: the terrace showed `-1.3500000000238`)
    sub.push(crate::overlay::format::state_text(st, i18n));
    if let Some(floorlight_protocol::AttrValue::Num(b)) =
        floorlight_protocol::attr(&st.attributes, "brightness")
        && &*st.state == "on"
    {
        sub.push(format!("{:.0} %", b / 2.55));
    }
    info.sub = sub.join(" · ");
    // chips: the entity id, then light capabilities
    info.chips.push(id.id.as_str().to_owned());
    if kind.id() == "light" {
        let c = crate::devices::light_controls(st);
        if c.brightness {
            info.chips.push(i18n.t("panel-cap-dimmable").into_owned());
        }
        if c.color_temp.is_some() {
            info.chips.push(i18n.t("panel-cap-color-temp").into_owned());
        }
        if c.wheel {
            info.chips.push(i18n.t("panel-cap-color").into_owned());
        }
    }
    // the room's bound sensors (the effective room climate, P5.F.3)
    if let Some((fi, ri, r)) = room {
        let climate = crate::climate::effective_climate(house, &app.replica);
        if let Some(c) = climate.iter().find(|c| c.floor == fi && c.room == ri) {
            let mut rows = Vec::new();
            let fixed = [
                (&c.temperature, ValueKind::Temperature, "heat-temperature"),
                (&c.humidity, ValueKind::Humidity, "heat-humidity"),
                (&c.co2, ValueKind::Co2, "heat-co2"),
            ];
            let extra = c.values.iter().map(|e| (e, ValueKind::Generic));
            let all = fixed
                .iter()
                .filter_map(|(e, k, key)| e.as_ref().map(|e| (e, *k, Some(*key))))
                .chain(extra.map(|(e, k)| (e, k, None)));
            for (e, k, key) in all {
                let Some(s) = app.replica.view(e) else {
                    continue;
                };
                let mut value = String::new();
                format_value(&mut value, s, k, i18n.lang());
                let name = crate::panel::display_name(e, s).to_owned();
                let label = key.map_or_else(|| name.clone(), |k| i18n.t(k).into_owned());
                let history = app.replica.history();
                let spark = history
                    .series(e)
                    .map(|sid| {
                        let (_, it) = history.buckets(sid);
                        let v: Vec<f32> = it.map(|b| b.avg).filter(|v| v.is_finite()).collect();
                        let from = v.len().saturating_sub(60);
                        v[from..].to_vec()
                    })
                    .unwrap_or_default();
                rows.push(crate::panel::RoomRow {
                    label,
                    sub: name,
                    value,
                    spark,
                });
            }
            let mut args = crate::FluentArgs::new();
            args.set("room", r.name.clone());
            info.room = Some((i18n.t_args("panel-in-room", Some(&args)).into_owned(), rows));
        }
    }
    info.changed = crate::panel::changed_ago(i18n, st.last_changed, unix_ms);
    // the on/off card carries the tap hint for lights and switches (P8.4.2)
    if kind.id() == "media" {
        info.hint = Some(i18n.t("panel-hint-tap").into_owned());
    }
    info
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
        let mut house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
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
        let house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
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
                "../../../../examples/houses/minimal.ron"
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
        let house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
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
            heat_on |= shell.prefs.is_some_and(|p| p.heatmap.is_some());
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
        let house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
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
        let house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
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
        let house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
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
