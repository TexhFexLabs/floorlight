//! The winit shell: window, surface and the render-on-demand loop around [`AppState`].
//!
//! A frame is requested only when
//! - server messages changed something visible,
//! - a gesture moved the camera,
//! - the previous frame is still animating (inertia), or
//! - the window was resized, exposed or its surface had to be recovered.
//!
//! Otherwise the loop sleeps in `ControlFlow::Wait` (or `WaitUntil` for the next
//! long-press poll or command timeout), so idle means zero frames.

use std::sync::Arc;
use std::time::{Duration, Instant};

use floorlight_core::{ClientEnd, FrameStats, StartupMarks, Waker};
use floorlight_house::GeometryCache;
use floorlight_house::{House, HouseGeometry};
use floorlight_protocol::{ClientMsg, ConnectionState, PROTOCOL_VERSION, SaveOutcome};
use floorlight_render::{
    GpuContext, GpuOptions, MAX_ASSET_TEXTURE, Palette, Renderer, fit_surface,
    gpu::create_instance, object_instances,
};
use floorlight_ui::editor::floors::floor_switcher;
use floorlight_ui::editor::tools::Tool;
use floorlight_ui::editor::{Editor, EditorView};
use floorlight_ui::{
    DebugHud, GestureRecognizer, I18n, PanelLayout, PanelOutput, PanelTarget, PointerButton,
    PointerEvent, connection_banner,
};
use glam::Vec2;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{
    ElementState, MouseButton, MouseScrollDelta, StartCause, TouchPhase, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use crate::mem::RssSampler;

use crate::state::{
    AcquireAction, AcquireStatus, AppState, SurfaceAction, acquire_action, next_wake_ms,
    surface_action,
};

/// Events the I/O side sends into the winit loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserEvent {
    /// Server messages are waiting in the [`ClientEnd`].
    Wake,
    /// The first-run pairing of the client role finished (P3.2.1).
    Paired(Result<floorlight_protocol::PairResponse, String>),
}

/// Pairs in the background: `(code, device name)` → the hub's answer.
pub type PairFn = std::sync::Arc<
    dyn Fn(String, String) -> Result<floorlight_protocol::PairResponse, String> + Send + Sync,
>;

/// Starts the hub link with the new token; the returned guard lives as long as the shell.
pub type StartLink =
    Box<dyn FnOnce(floorlight_protocol::PairResponse) -> Result<Box<dyn std::any::Any>, String>>;

/// The client role's first run: the pairing dialog until the hub gave us a token.
pub struct PairingFlow {
    pub panel: floorlight_ui::panels::pairing::PairingPanel,
    pub address: String,
    pub fingerprint: [u8; 32],
    pub pair: PairFn,
    pub proxy: EventLoopProxy<UserEvent>,
    pub start: Option<StartLink>,
    /// The running link, once paired.
    pub guard: Option<Box<dyn std::any::Any>>,
    /// What the dialog asked for this frame.
    pub request: Option<floorlight_ui::panels::pairing::PairingAction>,
}

/// The client-side [`Waker`]: one `Wake` user event per non-empty batch.
pub struct ProxyWaker(EventLoopProxy<UserEvent>);

impl ProxyWaker {
    pub fn new(proxy: EventLoopProxy<UserEvent>) -> Arc<Self> {
        Arc::new(Self(proxy))
    }
}

impl Waker for ProxyWaker {
    fn wake(&self) {
        // Fails only when the loop has exited; nothing is left to wake then.
        let _ = self.0.send_event(UserEvent::Wake);
    }
}

/// The house the shell shows, already turned into geometry.
pub struct Scene {
    pub house: House,
    pub geometry: HouseGeometry,
    /// The house file's name on the core host; its directory takes conflict exports.
    pub path: std::path::PathBuf,
    /// The core host's revision of `house` (0: not known yet).
    pub rev: u64,
}

struct Gfx {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: GpuContext,
    renderer: Renderer,
    egui: EguiLayer,
}

/// egui on top of the 3D pass: input state, context and its wgpu renderer.
struct EguiLayer {
    ctx: egui::Context,
    input: egui_winit::State,
    renderer: egui_wgpu::Renderer,
}

/// What the 2D layer shows; owned by the shell, read by the egui pass.
pub struct UiState {
    pub i18n: I18n,
    /// The open detail panel, if any.
    pub panel: Option<floorlight_ui::DetailPanel>,
    /// "Disconnected" hint at this logical position, until this time.
    pub blocked_hint: Option<(Vec2, Instant)>,
    /// A floor chosen in the switcher this frame (`Some(None)` = all floors).
    pub floor_request: Option<Option<usize>>,
    /// Offer the PIN-protected touch editor (`--touch-editor`).
    pub touch_editor: bool,
    /// `config.toml` (the touch editor PIN lives there).
    pub config_path: std::path::PathBuf,
    /// The PIN pad is open with these digits.
    pub pin_entry: Option<String>,
    /// The PIN setup dialog is open with this text.
    pub pin_setup: Option<String>,
    /// What the touch widgets asked for this frame.
    pub touch_request: Option<crate::touch_ui::TouchRequest>,
    /// A short message (Fluent key) shown until the given time.
    pub notice: Option<(&'static str, Instant)>,
    /// The viewer's cutaway toggle.
    pub wall_mode: floorlight_render::views::WallMode,
    /// The viewer's exploded view toggle.
    pub exploded: bool,
    /// A saved view picked in the viewer this frame.
    pub view_choice: Option<usize>,
    /// Kiosk mode: imports use the in-app file browser.
    pub kiosk: bool,
    /// Open the editor at start (the house was just imported and is not saved yet).
    pub start_in_editor: bool,
    /// "Import …" was clicked this frame.
    pub import_request: bool,
    /// The open kiosk file browser.
    pub file_browser: Option<crate::file_browser::FileBrowser>,
    /// A file picked in the browser this frame.
    pub import_chosen: Option<std::path::PathBuf>,
    /// A short message with text, shown until the given time.
    pub notice_text: Option<(String, Instant)>,
    /// The "save view" prompt: name and whether it becomes the floor's home view.
    pub view_save: Option<(String, bool)>,
    /// The prompt was confirmed this frame.
    pub view_save_done: Option<(String, bool)>,
    /// This process runs the hub (`hub+app`): the editor offers the devices panel.
    pub hub: bool,
    /// The client role's first-run pairing, if it is still needed.
    pub pairing: Option<PairingFlow>,
    pub devices: floorlight_ui::panels::devices::DevicesPanel,
    /// What the devices panel asked for this frame.
    pub devices_action: Option<floorlight_ui::panels::devices::DevicesAction>,
    pub hub_settings: floorlight_ui::panels::hub_settings::HubSettingsPanel,
    pub hub_settings_action: Option<floorlight_ui::panels::hub_settings::HubSettingsAction>,
    pub hud: DebugHud,
    pub stats: FrameStats,
    rss: RssSampler,
}

impl UiState {
    pub fn new(i18n: I18n) -> Self {
        Self {
            i18n,
            panel: None,
            blocked_hint: None,
            floor_request: None,
            touch_editor: false,
            config_path: std::path::PathBuf::new(),
            pin_entry: None,
            pin_setup: None,
            touch_request: None,
            notice: None,
            wall_mode: floorlight_render::views::WallMode::Auto,
            exploded: false,
            view_choice: None,
            kiosk: false,
            start_in_editor: false,
            import_request: false,
            hub: false,
            pairing: None,
            devices: Default::default(),
            devices_action: None,
            hub_settings: Default::default(),
            hub_settings_action: None,
            file_browser: None,
            import_chosen: None,
            notice_text: None,
            view_save: None,
            view_save_done: None,
            hud: DebugHud::default(),
            stats: FrameStats::new(),
            rss: RssSampler::default(),
        }
    }
}

pub struct Shell {
    state: AppState,
    client: ClientEnd,
    scene: Scene,
    gfx: Option<Gfx>,
    gestures: GestureRecognizer,
    gesture_buf: Vec<floorlight_ui::Gesture>,
    start: Instant,
    marks: StartupMarks,
    /// Logical cursor position (mouse).
    cursor: Vec2,
    scale: f64,
    /// Physical window size (the surface may be smaller, see `fit_surface`).
    window_size: (u32, u32),
    /// Minimised: no surface work until a non-zero resize.
    suspended: bool,
    /// The last frame asked for another one (inertia).
    animating: bool,
    last_frame: Option<Instant>,
    surface_retries: u32,
    /// Instance updates of the current frame, reused.
    changes: Vec<(u32, floorlight_render::BlockInstance)>,
    /// Slot texture updates of the current frame (cutaway, floor views), reused.
    slot_changes: Vec<(u32, floorlight_render::slots::SlotState)>,
    ui: UiState,
    /// egui asked for a repaint at this time (animations, tooltips).
    egui_repaint_at: Option<Instant>,
    fatal: Option<String>,
    /// The open editor (desktop: `E`), if any.
    editor: Option<Editor>,
    /// Per-floor geometry; edits rebuild only the floors they touch.
    geometry: GeometryCache,
    modifiers: winit::keyboard::ModifiersState,
    touch_lock: crate::touch_lock::TouchLock,
    /// A save that waits for the one in flight (an import right after saving edits).
    save_queue: Option<Box<str>>,
}

/// How long the "disconnected" hint stays after a blocked tap.
const BLOCKED_HINT: Duration = Duration::from_secs(2);

/// Runs the shell until the window closes.
pub fn run(
    event_loop: EventLoop<UserEvent>,
    state: AppState,
    client: ClientEnd,
    scene: Scene,
    ui: UiState,
    start: Instant,
) -> Result<(), String> {
    let mut shell = Shell {
        state,
        client,
        scene,
        gfx: None,
        gestures: GestureRecognizer::new(),
        gesture_buf: Vec::with_capacity(8),
        start,
        marks: StartupMarks::new(0),
        cursor: Vec2::ZERO,
        scale: 1.0,
        window_size: (0, 0),
        suspended: false,
        animating: false,
        last_frame: None,
        surface_retries: 0,
        changes: Vec::with_capacity(64),
        slot_changes: Vec::with_capacity(256),
        ui,
        egui_repaint_at: None,
        fatal: None,
        editor: None,
        geometry: GeometryCache::new(),
        modifiers: winit::keyboard::ModifiersState::empty(),
        touch_lock: crate::touch_lock::TouchLock::default(),
        save_queue: None,
    };
    if let Err(e) = shell.client.send(ClientMsg::Hello {
        version: PROTOCOL_VERSION,
    }) {
        tracing::warn!(error = %e, "cannot greet the core");
    }
    event_loop
        .run_app(&mut shell)
        .map_err(|e| format!("event loop failed: {e}"))?;
    match shell.fatal {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

impl Shell {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn request_redraw(&self) {
        if let Some(g) = &self.gfx
            && !self.suspended
        {
            g.window.request_redraw();
        }
    }

    fn init_gfx(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let attrs = Window::default_attributes()
            .with_title("floorlight")
            .with_inner_size(LogicalSize::new(1280.0, 800.0));
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .map_err(|e| format!("cannot create the window: {e}"))?,
        );
        let instance = create_instance(
            wgpu::Backends::PRIMARY,
            Some(Box::new(event_loop.owned_display_handle())),
        );
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| format!("cannot create the surface: {e}"))?;
        let gpu = block_on(GpuContext::with_instance(
            instance,
            GpuOptions::default(),
            Some(&surface),
        ))
        .map_err(|e| e.to_string())?;
        let size = window.inner_size();
        self.window_size = (size.width, size.height);
        self.scale = window.scale_factor();
        let max = gpu.device.limits().max_texture_dimension_2d;
        let (fw, fh) = fit_surface((size.width, size.height), max);
        let caps = surface.get_capabilities(&gpu.adapter);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: gpu.color_format,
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
            view_formats: vec![],
        };
        if size.width > 0 && size.height > 0 {
            surface.configure(&gpu.device, &config);
        } else {
            self.suspended = true;
        }
        let palette = Palette::blueprint_dark_placeholder();
        let mut renderer = Renderer::new(
            &gpu,
            gpu.color_format,
            (config.width, config.height),
            palette,
        );
        let objects = object_instances(&self.scene.house, renderer.palette());
        renderer.set_house(&gpu, &self.scene.geometry, &objects);
        self.state.set_scene(&self.scene.house, &objects);
        self.state.set_walls(floorlight_render::views::wall_infos(
            &self.scene.house,
            renderer.slot_layout(),
        ));
        self.state.set_floors(&self.scene.house);
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::dark());
        let input = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            event_loop,
            Some(window.scale_factor() as f32),
            None,
            Some(MAX_ASSET_TEXTURE as usize),
        );
        let egui_renderer = egui_wgpu::Renderer::new(
            &gpu.device,
            gpu.color_format,
            egui_wgpu::RendererOptions::default(),
        );
        self.gfx = Some(Gfx {
            window,
            surface,
            config,
            gpu,
            renderer,
            egui: EguiLayer {
                ctx,
                input,
                renderer: egui_renderer,
            },
        });
        self.request_redraw();
        if std::mem::take(&mut self.ui.start_in_editor) {
            let vp =
                Vec2::new(self.window_size.0 as f32, self.window_size.1 as f32) / self.scale as f32;
            let mut e = Editor::new(&self.scene.house, vp);
            e.dirty = true;
            self.editor = Some(e);
        }
        Ok(())
    }

    fn resize(&mut self, size: PhysicalSize<u32>) {
        let Some(g) = &mut self.gfx else { return };
        self.window_size = (size.width, size.height);
        let last = (g.config.width, g.config.height);
        let max = g.gpu.device.limits().max_texture_dimension_2d;
        let now = fit_surface((size.width, size.height), max);
        match surface_action(now, if self.suspended { (0, 0) } else { last }) {
            SurfaceAction::Suspend => self.suspended = true,
            SurfaceAction::Keep => {}
            SurfaceAction::Reconfigure((w, h)) => {
                self.suspended = false;
                g.config.width = w;
                g.config.height = h;
                g.surface.configure(&g.gpu.device, &g.config);
                g.renderer.resize(&g.gpu, (w, h));
                g.window.request_redraw();
            }
        }
    }

    fn redraw(&mut self) {
        if self.suspended {
            return;
        }
        let now = Instant::now();
        // After an idle pause the first frame advances time by one nominal frame, not by
        // the length of the pause (inertia would jump otherwise).
        let dt_ms = match self.last_frame {
            Some(t) if self.animating => (now - t).as_secs_f32() * 1000.0,
            _ => 1000.0 / 60.0,
        }
        .min(100.0);
        self.last_frame = Some(now);
        let now_ms = self.now_ms();
        self.changes.clear();
        let needs = self.state.frame(now_ms, dt_ms, &mut self.changes);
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
        let exploded = self.ui.exploded && self.editor.is_none();
        if exploded != self.state.exploded() {
            self.state.set_exploded(exploded);
        }
        let walls = self.state.views(now_ms, &mut self.slot_changes);
        self.animating = needs.keep_animating || walls;

        let Some(g) = &mut self.gfx else { return };
        g.renderer.update_instances(&g.gpu, &self.changes);
        g.renderer.set_slot_states(&g.gpu, &self.slot_changes);
        // greyed out while disconnected (P2.1.6); a no-op unless the state changed
        let grey = if self.state.controls_enabled() {
            0.0
        } else {
            1.0
        };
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
        match (acquire_action(status, self.surface_retries), texture) {
            (AcquireAction::Draw | AcquireAction::DrawThenReconfigure, Some(frame)) => {
                self.surface_retries = 0;
                let view = frame
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());
                let size = (g.config.width, g.config.height);
                let camera = match &self.editor {
                    Some(e) if e.view == EditorView::Plan => {
                        let f = self.scene.house.floors.get(e.floor);
                        let (elev, top) =
                            f.map_or((0.0, 3.0), |f| (f.elevation, f.elevation + f.height));
                        let vp = Vec2::new(self.window_size.0 as f32, self.window_size.1 as f32)
                            / self.scale as f32;
                        e.plan.uniform(vp, size, elev, top)
                    }
                    _ => self.state.camera.uniform(size),
                };
                let scene = g.renderer.render(&g.gpu, &view, &camera);
                let (egui_cmds, repaint, panel) = draw_egui(
                    g,
                    &view,
                    &mut self.ui,
                    EguiFrame {
                        app: &self.state,
                        house: &self.scene.house,
                        editor: self.editor.as_mut(),
                        now_ms,
                    },
                    self.window_size,
                );
                panel_out = panel;
                g.gpu.queue.submit(std::iter::once(scene).chain(egui_cmds));
                self.egui_repaint_at = repaint.map(|d| now + d);
                g.window.pre_present_notify();
                g.gpu.queue.present(frame);
                if status == AcquireStatus::Suboptimal {
                    g.surface.configure(&g.gpu.device, &g.config);
                }
                if self.marks.startup_ms().is_none() {
                    let us = u64::try_from(self.start.elapsed().as_micros()).unwrap_or(u64::MAX);
                    self.marks.mark_first_frame(us);
                    tracing::info!(ms = self.marks.startup_ms(), "first frame presented");
                }
                self.ui
                    .stats
                    .record_ms(now.elapsed().as_secs_f32() * 1000.0);
                if self.animating || self.egui_repaint_at.is_some_and(|t| t <= Instant::now()) {
                    self.egui_repaint_at = None;
                    g.window.request_redraw();
                }
            }
            (AcquireAction::Reconfigure, _) => {
                self.surface_retries += 1;
                g.surface.configure(&g.gpu.device, &g.config);
                g.window.request_redraw();
            }
            (AcquireAction::Recreate, _) => {
                self.surface_retries += 1;
                match g.gpu.instance.create_surface(g.window.clone()) {
                    Ok(s) => {
                        g.surface = s;
                        g.surface.configure(&g.gpu.device, &g.config);
                        g.window.request_redraw();
                    }
                    Err(e) => tracing::error!(error = %e, "cannot recreate the surface"),
                }
            }
            (action, _) => {
                tracing::debug!(?status, ?action, "frame skipped");
            }
        }
        if let Some(out) = panel_out {
            self.apply_panel(out, now_ms);
        }
        let pending: Vec<_> = self
            .editor
            .as_mut()
            .map(|e| std::mem::take(&mut e.pending))
            .unwrap_or_default();
        for cmd in pending {
            self.apply_edit(cmd);
        }
        if std::mem::take(&mut self.ui.import_request) {
            self.pick_import();
        }
        if let Some(a) = self.ui.devices_action.take() {
            use floorlight_ui::panels::devices::DevicesAction;
            let msg = match a {
                DevicesAction::Refresh => ClientMsg::ListDevices,
                DevicesAction::Revoke(id) => ClientMsg::RevokeDevice { id },
                DevicesAction::IssueCode(role) => ClientMsg::IssueCode { role },
            };
            if let Err(e) = self.client.send(msg) {
                tracing::warn!(error = %e, "device request could not be queued");
            }
        }
        if let Some(p) = &mut self.ui.pairing
            && let Some(req) = p.request.take()
        {
            let pair = p.pair.clone();
            let proxy = p.proxy.clone();
            std::thread::spawn(move || {
                let _ = proxy.send_event(UserEvent::Paired(pair(req.code, req.name)));
            });
        }
        if let Some(a) = self.ui.hub_settings_action.take() {
            use floorlight_ui::panels::hub_settings::HubSettingsAction;
            let msg = match a {
                HubSettingsAction::Refresh => ClientMsg::GetHubSettings,
                HubSettingsAction::Save(s) => ClientMsg::SetHubSettings(s),
                HubSettingsAction::SetCredentials { url, token } => ClientMsg::SetHaCredentials {
                    url: url.into(),
                    token: floorlight_protocol::Secret(token.into()),
                },
            };
            if let Err(e) = self.client.send(msg) {
                tracing::warn!(error = %e, "settings request could not be queued");
            }
        }
        if let Some(path) = self.ui.import_chosen.take() {
            self.import_house(&path);
        }
        if let Some(i) = self.ui.view_choice.take()
            && let Some(v) = self.scene.house.views.get(i)
        {
            self.state.camera.animate_to(crate::state::view_pose(v));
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
            self.touch_request(req, now_ms);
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
                    choice.and_then(|i| crate::state::home_pose(&self.scene.house, i))
                {
                    self.state.camera.animate_to(pose);
                }
            }
            self.request_redraw();
        }
    }

    /// Sends the panel's commands and closes it on request.
    fn apply_panel(&mut self, out: PanelOutput, now_ms: u64) {
        let mut redraw = out.close;
        if out.close {
            self.ui.panel = None;
        }
        for cmd in out.commands {
            redraw |= self.state.send_command(cmd, &self.client, now_ms);
        }
        if redraw {
            self.request_redraw();
        }
    }

    /// Editor keys: `E` opens/closes the editor, `Tab` switches plan / 3D,
    /// Ctrl/Cmd+Z undoes, Ctrl/Cmd+Shift+Z redoes. Returns `true` if the key was used.
    fn editor_key(&mut self, key: &Key) -> bool {
        let command = self.modifiers.control_key() || self.modifiers.super_key();
        match key {
            Key::Character(c) if c.eq_ignore_ascii_case("s") && command => {
                self.save_house();
                true
            }
            Key::Character(c) if c.eq_ignore_ascii_case("e") && !command => {
                match editor_key_action(self.editor.is_some(), self.ui.touch_editor, self.ui.kiosk)
                {
                    EditorKey::Close => {
                        if self.editor.as_ref().is_some_and(|e| e.dirty) {
                            self.save_house();
                        }
                        self.editor = None;
                        self.touch_lock.lock();
                    }
                    EditorKey::OpenFull => {
                        let vp = Vec2::new(self.window_size.0 as f32, self.window_size.1 as f32)
                            / self.scale as f32;
                        // the picker needs the entity list
                        self.state.request_entities(&self.client);
                        self.editor = Some(Editor::new(&self.scene.house, vp));
                    }
                    EditorKey::OpenPad => {
                        let now = self.now_ms();
                        self.touch_request(crate::touch_ui::TouchRequest::OpenPad, now);
                    }
                    EditorKey::Nothing => {}
                }
                true
            }
            Key::Character(c) if c.eq_ignore_ascii_case("w") && !command => {
                let Some(e) = &mut self.editor else {
                    return false;
                };
                e.tool = if e.tool == Tool::Wall {
                    Tool::Select
                } else {
                    Tool::Wall
                };
                true
            }
            Key::Character(c)
                if self.editor.as_ref().is_some_and(|e| e.tool == Tool::Wall)
                    && c.chars()
                        .all(|ch| ch.is_ascii_digit() || ch == '.' || ch == ',') =>
            {
                if let Some(e) = &mut self.editor {
                    c.chars().for_each(|ch| e.wall.type_char(ch));
                }
                true
            }
            Key::Named(NamedKey::Backspace)
                if self.editor.as_ref().is_some_and(|e| e.tool == Tool::Wall) =>
            {
                if let Some(e) = &mut self.editor {
                    e.wall.backspace();
                }
                true
            }
            Key::Named(NamedKey::Enter)
                if self.editor.as_ref().is_some_and(|e| e.tool == Tool::Wall) =>
            {
                let vp = Vec2::new(self.window_size.0 as f32, self.window_size.1 as f32)
                    / self.scale as f32;
                if let Some(e) = &mut self.editor
                    && let (Some(f), Some(h)) = (self.scene.house.floors.get(e.floor), e.hover)
                {
                    let cursor = e.plan.screen_to_floor(h, vp);
                    let opts = e.snap_opts();
                    e.wall.enter(f, cursor, opts);
                }
                true
            }
            Key::Named(NamedKey::Escape)
                if self.editor.as_ref().is_some_and(|e| e.tool == Tool::Wall) =>
            {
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
            Key::Named(NamedKey::Tab) if self.editor.is_some() => {
                if let Some(e) = &mut self.editor {
                    e.toggle_view();
                }
                true
            }
            Key::Character(c) if c.eq_ignore_ascii_case("z") && command => {
                let Some(e) = &mut self.editor else {
                    return false;
                };
                let touched = if self.modifiers.shift_key() {
                    e.redo(&mut self.scene.house)
                } else {
                    e.undo(&mut self.scene.house)
                };
                if let Some(floors) = touched {
                    e.clamp_floor(&self.scene.house);
                    self.rebuild_scene(&floors);
                }
                true
            }
            _ => false,
        }
    }

    /// "Import …": the native dialog on the desktop, the confined browser in kiosk mode.
    fn pick_import(&mut self) {
        #[cfg(feature = "file-dialog")]
        if import_route(self.ui.kiosk, true) == ImportRoute::NativeDialog {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Sweet Home 3D", &["sh3", "SH3"])
                .pick_file()
            {
                self.import_house(&path);
            }
            return;
        }
        let roots = crate::file_browser::KIOSK_ROOTS
            .iter()
            .map(std::path::PathBuf::from)
            .collect();
        self.ui.file_browser = Some(crate::file_browser::FileBrowser::new(roots, &["sh3"]));
        self.request_redraw();
    }

    /// Replaces the house with an imported one, opens it in the editor (unsaved) and shows
    /// the import report.
    fn import_house(&mut self, path: &std::path::Path) {
        match crate::import::import_file(path) {
            Ok(imp) => {
                if save_before_replacing(self.editor.as_ref()) {
                    self.save_house();
                }
                // the import replaces the core host's house; the host keeps a backup of
                // the previous version when it is saved (plan, Task 3.1.4)
                self.scene.house = imp.house;
                // frame the new house (its coordinates can be anywhere) (review M7)
                self.state.camera = floorlight_render::OrbitCamera::framing(
                    crate::state::bounds_or_default(&self.scene.house),
                );
                self.geometry.invalidate_all();
                self.rebuild_scene(&[]);
                let vp = Vec2::new(self.window_size.0 as f32, self.window_size.1 as f32)
                    / self.scale as f32;
                if self.ui.kiosk {
                    // no editor on a kiosk (review I3): the imported house is saved at once
                    self.editor = None;
                    self.save_house();
                } else {
                    let mut e = Editor::new(&self.scene.house, vp);
                    e.dirty = true;
                    self.editor = Some(e);
                }
                let r = &imp.report;
                let skipped: u32 = r.skipped.values().sum();
                let mut args = floorlight_ui::FluentArgs::new();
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
                tracing::info!(report = ?imp.report, path = %path.display(), "house imported");
                self.ui.notice_text = Some((text, Instant::now() + Duration::from_secs(6)));
            }
            Err(e) => {
                tracing::warn!(error = %e, "import failed");
                self.ui.notice_text =
                    Some((e.to_string(), Instant::now() + Duration::from_secs(6)));
            }
        }
        self.request_redraw();
    }

    /// Acts on what the touch widgets asked for.
    fn touch_request(&mut self, req: crate::touch_ui::TouchRequest, now_ms: u64) {
        use crate::config::DeviceConfig;
        use crate::touch_lock::PinHash;
        use crate::touch_ui::TouchRequest;
        let notice = |ui: &mut UiState, key: &'static str| {
            ui.notice = Some((key, Instant::now() + Duration::from_secs(3)));
        };
        let stored = || {
            DeviceConfig::load(&self.ui.config_path)
                .ok()
                .and_then(|c| c.touch_pin().and_then(|p| p.parse::<PinHash>().ok()))
        };
        match req {
            TouchRequest::OpenPad => {
                if stored().is_some() {
                    self.ui.pin_entry = Some(String::new());
                } else {
                    notice(&mut self.ui, "touch-pin-missing");
                }
            }
            TouchRequest::Submit(pin) => {
                match stored().map(|h| self.touch_lock.try_unlock(&h, &pin, now_ms)) {
                    Some(crate::touch_lock::Unlock::Wait { .. }) => {
                        self.ui.pin_entry = Some(String::new());
                        notice(&mut self.ui, "touch-pin-wait");
                    }
                    Some(crate::touch_lock::Unlock::Ok) => {
                        self.ui.pin_entry = None;
                        let vp = Vec2::new(self.window_size.0 as f32, self.window_size.1 as f32)
                            / self.scale as f32;
                        self.state.request_entities(&self.client);
                        let mut e = Editor::new(&self.scene.house, vp);
                        e.scope = floorlight_ui::editor::EditorScope::Touch;
                        self.editor = Some(e);
                    }
                    _ => {
                        self.ui.pin_entry = Some(String::new());
                        notice(&mut self.ui, "touch-pin-wrong");
                    }
                }
            }
            TouchRequest::CancelPad => self.ui.pin_entry = None,
            TouchRequest::SetPin(pin) => match PinHash::new(&pin) {
                Ok(hash) => {
                    let saved = DeviceConfig::load(&self.ui.config_path).and_then(|mut c| {
                        c.set_touch_pin(Some(&hash.to_string()));
                        c.save(&self.ui.config_path)
                    });
                    match saved {
                        Ok(()) => {
                            self.ui.pin_setup = None;
                            notice(&mut self.ui, "touch-pin-saved");
                        }
                        Err(e) => {
                            tracing::error!(error = %e, "saving the PIN failed");
                            if let Some(ed) = &mut self.editor {
                                ed.message = Some(e.to_string());
                            }
                        }
                    }
                }
                Err(_) => notice(&mut self.ui, "touch-pin-bad"),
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
            .is_some_and(|e| e.scope == floorlight_ui::editor::EditorScope::Touch);
        if touch && !self.touch_lock.is_unlocked(now_ms) {
            if self.editor.as_ref().is_some_and(|e| e.dirty) {
                self.save_house();
            }
            self.editor = None;
            self.touch_lock.lock();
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

    /// Acts on save results and on new revisions from other editors.
    fn sync_house(&mut self) {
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
                    let unix_s = crate::hub_cli::unix_ms() / 1000;
                    let text = match write_conflict(&self.scene.path, &doc, unix_s) {
                        Ok(path) => {
                            tracing::info!(path = %path.display(), "conflicting edits exported");
                            let mut args = floorlight_ui::FluentArgs::new();
                            args.set("path", path.display().to_string());
                            self.ui
                                .i18n
                                .t_args("house-conflict", Some(&args))
                                .into_owned()
                        }
                        Err(e) => {
                            tracing::error!(error = %e, "cannot export the conflicting edits");
                            let mut args = floorlight_ui::FluentArgs::new();
                            args.set("error", e.to_string());
                            self.ui
                                .i18n
                                .t_args("house-conflict-lost", Some(&args))
                                .into_owned()
                        }
                    };
                    self.ui.notice_text = Some((text, Instant::now() + Duration::from_secs(10)));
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
                        crate::state::bounds_or_default(&house),
                    );
                    if let Some(pose) = crate::state::home_pose(&house, 0) {
                        self.state.camera.set_pose(pose);
                    }
                }
                self.scene.house = house;
                self.scene.rev = rev;
                self.geometry.invalidate_all();
                self.rebuild_scene(&[]);
                if self.editor.is_some() {
                    let vp = Vec2::new(self.window_size.0 as f32, self.window_size.1 as f32)
                        / self.scale as f32;
                    self.editor = Some(Editor::new(&self.scene.house, vp));
                }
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
        if let Some(g) = &mut self.gfx {
            let objects = object_instances(&self.scene.house, g.renderer.palette());
            g.renderer.set_house(&g.gpu, &self.scene.geometry, &objects);
            self.state.set_scene(&self.scene.house, &objects);
            self.state.set_walls(floorlight_render::views::wall_infos(
                &self.scene.house,
                g.renderer.slot_layout(),
            ));
            self.state.set_floors(&self.scene.house);
        }
        self.request_redraw();
    }

    fn pointer(&mut self, ev: PointerEvent) {
        let now_ms = self.now_ms();
        self.check_touch_lock(now_ms);
        self.touch_lock.on_input(now_ms);
        self.gesture_buf.clear();
        self.gestures.on_pointer(ev, now_ms, &mut self.gesture_buf);
        self.apply_gestures(now_ms);
    }

    fn apply_gestures(&mut self, now_ms: u64) {
        if self.gfx.is_none() {
            return;
        }
        // gestures and the camera work in logical window pixels, whatever the surface size
        let viewport =
            Vec2::new(self.window_size.0 as f32, self.window_size.1 as f32) / self.scale as f32;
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
        for i in 0..self.gesture_buf.len() {
            let gesture = self.gesture_buf[i];
            // with a panel open, a tap on the 3D view only closes the panel
            if self.ui.panel.is_some() && matches!(gesture, floorlight_ui::Gesture::Tap(_)) {
                self.ui.panel = None;
                redraw = true;
                continue;
            }
            let out = self
                .state
                .on_gesture(gesture, viewport, &self.client, now_ms);
            redraw |= out.redraw;
            if out.blocked
                && let floorlight_ui::Gesture::Tap(p) | floorlight_ui::Gesture::LongPress(p) =
                    gesture
            {
                self.ui.blocked_hint = Some((p, Instant::now() + BLOCKED_HINT));
                redraw = true;
            }
            if let Some(object) = out.open_panel {
                self.ui.panel = Some(floorlight_ui::DetailPanel::new(object));
                redraw = true;
            }
        }
        if redraw {
            self.request_redraw();
        }
    }

    fn logical(&self, p: PhysicalPosition<f64>) -> Vec2 {
        Vec2::new((p.x / self.scale) as f32, (p.y / self.scale) as f32)
    }
}

impl ApplicationHandler<UserEvent> for Shell {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } = cause {
            let now_ms = self.now_ms();
            // the touch editor locks itself after 2 minutes without input
            self.check_touch_lock(now_ms);
            self.gesture_buf.clear();
            self.gestures.poll(now_ms, &mut self.gesture_buf);
            self.apply_gestures(now_ms);
            let egui_due = self.egui_repaint_at.is_some_and(|t| t <= Instant::now());
            if egui_due {
                self.egui_repaint_at = None;
                self.request_redraw();
            }
            // Revert timed-out commands now, even if no frame can be drawn (minimised):
            // a deadline left overdue would make `about_to_wait` spin (review I1).
            let deadline_due = self
                .state
                .replica
                .next_deadline_ms()
                .is_some_and(|d| d <= now_ms);
            if deadline_due && self.state.tick(now_ms) {
                self.request_redraw();
            }
        }
        let _ = event_loop;
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        if let Err(e) = self.init_gfx(event_loop) {
            tracing::error!(error = %e, "graphics setup failed");
            self.fatal = Some(e);
            event_loop.exit();
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Wake => {
                if self.state.on_server_msgs(&self.client, self.now_ms()) {
                    self.request_redraw();
                }
                self.sync_house();
                if let Some((ok, error)) = self.state.take_credentials_result() {
                    let text = if ok {
                        self.ui.i18n.t("credentials-stored").into_owned()
                    } else {
                        let mut args = floorlight_ui::FluentArgs::new();
                        args.set("error", error.as_deref().unwrap_or("?").to_string());
                        self.ui
                            .i18n
                            .t_args("credentials-refused", Some(&args))
                            .into_owned()
                    };
                    self.ui.notice_text = Some((text, Instant::now() + Duration::from_secs(6)));
                    self.request_redraw();
                }
                if let Some(e) = self.state.take_protocol_error() {
                    let mut args = floorlight_ui::FluentArgs::new();
                    args.set("error", e.to_string());
                    let text = self
                        .ui
                        .i18n
                        .t_args("protocol-mismatch", Some(&args))
                        .into_owned();
                    self.ui.notice_text = Some((text, Instant::now() + Duration::from_secs(3600)));
                    self.request_redraw();
                }
            }
            UserEvent::Paired(result) => {
                if let Some(p) = &mut self.ui.pairing {
                    match result.and_then(|res| match p.start.take() {
                        Some(start) => start(res),
                        None => Err("already paired".into()),
                    }) {
                        Ok(guard) => {
                            tracing::info!("paired with the hub");
                            p.guard = Some(guard);
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "pairing failed");
                            p.panel.failed(e);
                        }
                    }
                }
                self.request_redraw();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if resets_surface_retries(&event) {
            self.surface_retries = 0;
        }
        let consumed = match &mut self.gfx {
            Some(g) if !matches!(event, WindowEvent::RedrawRequested) => {
                let r = g.egui.input.on_window_event(&g.window, &event);
                if r.repaint {
                    g.window.request_redraw();
                }
                r.consumed
            }
            _ => false,
        };
        if let WindowEvent::KeyboardInput { event: key, .. } = &event
            && key.state == ElementState::Pressed
            && !key.repeat
            && key.logical_key == Key::Named(NamedKey::F3)
        {
            self.ui.hud.visible = !self.ui.hud.visible;
            self.request_redraw();
            return;
        }
        if let WindowEvent::ModifiersChanged(m) = &event {
            self.modifiers = m.state();
            if let Some(e) = &mut self.editor {
                e.snap_enabled = !self.modifiers.alt_key();
                self.request_redraw();
            }
        }
        if let WindowEvent::KeyboardInput { event: key, .. } = &event
            && key.state == ElementState::Pressed
            && key.logical_key == Key::Named(NamedKey::Escape)
            && self.ui.panel.take().is_some()
        {
            self.request_redraw();
            return;
        }
        if let WindowEvent::KeyboardInput { event: key, .. } = &event
            && key.state == ElementState::Pressed
            && !consumed
            && self.editor_key(&key.logical_key)
        {
            self.request_redraw();
            return;
        }
        if consumed
            && matches!(
                event,
                WindowEvent::MouseInput { .. }
                    | WindowEvent::MouseWheel { .. }
                    | WindowEvent::Touch(_)
            )
        {
            return;
        }
        match event {
            WindowEvent::CloseRequested => {
                // edits are never lost on close
                if self.editor.as_ref().is_some_and(|e| e.dirty) {
                    self.save_house();
                }
                event_loop.exit();
            }
            WindowEvent::Resized(size) => self.resize(size),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => self.scale = scale_factor,
            WindowEvent::Occluded(false) => self.request_redraw(),
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = self.logical(position);
                if let Some(e) = &mut self.editor {
                    e.hover = Some(self.cursor);
                    if e.tool != Tool::Select {
                        // live previews follow the pointer
                        self.request_redraw();
                    }
                }
                self.pointer(PointerEvent::Move {
                    id: 0,
                    pos: self.cursor,
                });
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    MouseButton::Left => PointerButton::Primary,
                    MouseButton::Right => PointerButton::Secondary,
                    MouseButton::Middle => PointerButton::Middle,
                    _ => return,
                };
                let pos = self.cursor;
                self.pointer(match state {
                    ElementState::Pressed => PointerEvent::Down { id: 0, pos, button },
                    ElementState::Released => PointerEvent::Up { id: 0, pos },
                });
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let delta = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    // trackpads: ~ 50 logical px per wheel step
                    MouseScrollDelta::PixelDelta(p) => (p.y / self.scale) as f32 / 50.0,
                };
                if delta != 0.0 {
                    let pos = self.cursor;
                    self.pointer(PointerEvent::Wheel { delta, pos });
                }
            }
            WindowEvent::Touch(t) => {
                // touch ids are offset so they never collide with the mouse pointer (0)
                let id = t.id + 1;
                let pos = self.logical(t.location);
                self.pointer(match t.phase {
                    TouchPhase::Started => PointerEvent::Down {
                        id,
                        pos,
                        button: PointerButton::Touch,
                    },
                    TouchPhase::Moved => PointerEvent::Move { id, pos },
                    TouchPhase::Ended => PointerEvent::Up { id, pos },
                    TouchPhase::Cancelled => PointerEvent::Cancel { id },
                });
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let egui_ms = self.egui_repaint_at.map(|t| {
            u64::try_from(t.saturating_duration_since(self.start).as_millis()).unwrap_or(u64::MAX)
        });
        let wake = next_wake_ms(&[
            self.editor
                .as_ref()
                .filter(|e| e.scope == floorlight_ui::editor::EditorScope::Touch)
                .and_then(|_| self.touch_lock.next_lock_ms()),
            self.gestures.next_poll_ms(),
            self.state.replica.next_deadline_ms(),
            egui_ms,
        ]);
        event_loop.set_control_flow(match wake {
            Some(ms) => ControlFlow::WaitUntil(self.start + Duration::from_millis(ms)),
            None => ControlFlow::Wait,
        });
    }
}

/// Events after which a surface that failed to recover is worth another try (review I2):
/// the size, scale or visibility may have changed, or the user is interacting.
pub fn resets_surface_retries(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::Occluded(false)
            | WindowEvent::Focused(true)
            | WindowEvent::MouseInput { .. }
            | WindowEvent::Touch(_)
            | WindowEvent::KeyboardInput { .. }
    )
}

/// The cutaway toggle at the top right: auto, all high, all low.
fn wall_toggle(
    ctx: &egui::Context,
    i18n: &I18n,
    mode: &mut floorlight_render::views::WallMode,
    exploded: &mut bool,
) {
    use floorlight_render::views::WallMode;
    egui::Area::new(egui::Id::unique("wall-toggle"))
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-8.0, 8.0))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (m, key) in [
                        (WallMode::Auto, "walls-auto"),
                        (WallMode::AllHigh, "walls-high"),
                        (WallMode::AllLow, "walls-low"),
                    ] {
                        let b = egui::Button::selectable(*mode == m, i18n.t(key))
                            .min_size(egui::vec2(40.0, 32.0));
                        if ui.add(b).clicked() {
                            *mode = m;
                        }
                    }
                    ui.separator();
                    let b = egui::Button::selectable(*exploded, i18n.t("view-exploded"))
                        .min_size(egui::vec2(40.0, 32.0));
                    if ui.add(b).clicked() {
                        *exploded = !*exploded;
                    }
                });
            });
        });
}

/// The saved views of the house, top left; returns the one picked.
fn views_menu(ctx: &egui::Context, i18n: &I18n, house: &House) -> Option<usize> {
    if house.views.is_empty() {
        return None;
    }
    let mut choice = None;
    egui::Area::new(egui::Id::unique("views-menu"))
        .anchor(egui::Align2::LEFT_TOP, egui::vec2(8.0, 8.0))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.menu_button(i18n.t("views-title"), |ui| {
                    for (i, v) in house.views.iter().enumerate() {
                        let label = if v.home {
                            format!("⌂ {}", v.name)
                        } else {
                            v.name.clone()
                        };
                        if ui.button(label).clicked() {
                            choice = Some(i);
                            ui.close();
                        }
                    }
                });
            });
        });
    choice
}

/// Writes a document whose save conflicted next to the house file, as
/// `<stem>-conflict-<unix seconds>.ron`. Returns the path written.
pub fn write_conflict(
    house_path: &std::path::Path,
    doc: &str,
    unix_s: u64,
) -> std::io::Result<std::path::PathBuf> {
    let dir = house_path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(std::path::Path::new("."));
    let stem = house_path
        .file_stem()
        .map_or_else(|| "house".into(), |s| s.to_string_lossy().into_owned());
    std::fs::create_dir_all(dir)?;
    let path = (0..100)
        .map(|n| {
            let suffix = if n == 0 {
                String::new()
            } else {
                format!("-{n}")
            };
            dir.join(format!("{stem}-conflict-{unix_s}{suffix}.ron"))
        })
        .find(|p| !p.exists())
        .unwrap_or_else(|| dir.join(format!("{stem}-conflict-{unix_s}-x.ron")));
    std::fs::write(&path, doc)?;
    Ok(path)
}

/// Whether the current house must be saved before another one replaces it (an import):
/// unsaved edits are never dropped (phase 2 review I2).
pub fn save_before_replacing(editor: Option<&Editor>) -> bool {
    editor.is_some_and(|e| e.dirty)
}

/// How an import picks its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportRoute {
    NativeDialog,
    /// The in-app browser confined to `/media` and `/run/media`.
    Browser,
}

/// Kiosk mode (or a build without the `file-dialog` feature) uses the confined browser.
pub fn import_route(kiosk: bool, file_dialog: bool) -> ImportRoute {
    if kiosk || !file_dialog {
        ImportRoute::Browser
    } else {
        ImportRoute::NativeDialog
    }
}

/// The viewer offers "Import …" unless editing is PIN-protected (`--touch-editor`), where
/// replacing the house must go through the PIN (review M12).
pub fn viewer_import_allowed(touch_editor: bool) -> bool {
    !touch_editor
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
struct EguiFrame<'a> {
    app: &'a AppState,
    house: &'a House,
    editor: Option<&'a mut Editor>,
    now_ms: u64,
}

/// A gesture while the editor is open. Returns whether a frame is needed and the edit it
/// produced, if any.
fn editor_gesture(
    editor: &mut Editor,
    state: &mut AppState,
    house: &House,
    g: floorlight_ui::Gesture,
    viewport: Vec2,
) -> (bool, Option<floorlight_house::edit::EditCommand>) {
    use floorlight_ui::Gesture;
    use floorlight_ui::editor::tools::Tool;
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
        (EditorView::Plan, Tool::Select, Gesture::DoubleTap(p), Some(_)) => {
            editor.double_click_room(house, p, viewport);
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

/// The editor's top bar: tools, mode, the wall thickness and the last error. Returns
/// whether "Touch PIN" was clicked.
fn editor_bar(
    root: &mut egui::Ui,
    i18n: &I18n,
    e: &mut Editor,
    hub: bool,
) -> (bool, bool, bool, bool, bool) {
    let mut devices = false;
    let mut settings = false;
    let mut touch_pin = false;
    let mut save_view = false;
    let mut import = false;
    let full = e.scope == floorlight_ui::editor::EditorScope::Full;
    egui::Panel::top("editor-bar").show(root, |ui| {
        ui.horizontal(|ui| {
            ui.strong(i18n.t("editor-title"));
            if !full {
                if let Some(msg) = &e.message {
                    ui.colored_label(egui::Color32::from_rgb(255, 120, 100), msg);
                }
                return;
            }
            if e.dirty {
                ui.label(egui::RichText::new(i18n.t("editor-unsaved")).italics())
                    .on_hover_text(i18n.t("editor-save-hint"));
            }
            ui.selectable_value(&mut e.tool, Tool::Select, i18n.t("editor-tool-select"));
            ui.selectable_value(&mut e.tool, Tool::Wall, i18n.t("editor-tool-wall"));
            ui.selectable_value(&mut e.tool, Tool::Door, i18n.t("editor-tool-door"));
            ui.selectable_value(&mut e.tool, Tool::Window, i18n.t("editor-tool-window"));
            ui.selectable_value(&mut e.tool, Tool::Object, i18n.t("editor-tool-object"));
            ui.toggle_value(&mut e.floors_open, i18n.t("floors-title"));
            touch_pin = ui.button(i18n.t("editor-touch-pin")).clicked();
            import = ui.button(i18n.t("import-button")).clicked();
            devices = hub && ui.button(i18n.t("devices-button")).clicked();
            settings = hub && ui.button(i18n.t("hub-settings-button")).clicked();
            if e.view == EditorView::Preview3d && ui.button(i18n.t("views-save")).clicked() {
                save_view = true;
            }
            if e.tool == Tool::Wall {
                ui.label(i18n.t("editor-thickness"));
                ui.add(
                    egui::DragValue::new(&mut e.wall.thickness)
                        .range(0.05..=1.0)
                        .speed(0.005)
                        .fixed_decimals(3)
                        .suffix(" m"),
                );
            }
            let view = match e.view {
                EditorView::Plan => "editor-view-plan",
                EditorView::Preview3d => "editor-view-3d",
            };
            ui.label(i18n.t(view));
            ui.weak(i18n.t("editor-keys"));
            if let Some(msg) = &e.message {
                // editor messages are either Fluent keys (`room-…`) or error texts
                let text = if msg.starts_with("room-") || msg.starts_with("opening-") {
                    i18n.t(msg).into_owned()
                } else {
                    msg.clone()
                };
                ui.colored_label(egui::Color32::from_rgb(255, 120, 100), text);
            }
        });
    });
    (touch_pin, save_view, import, devices, settings)
}

/// egui never repaints by itself more often than this while idle (a tooltip fade, say).
const MAX_EGUI_REPAINT_DELAY: Duration = Duration::from_secs(5);

/// Runs and paints the 2D layer onto `view` (after the 3D pass, `LoadOp::Load`).
/// Returns the command buffers and when egui wants the next repaint, if soon.
fn draw_egui(
    g: &mut Gfx,
    view: &wgpu::TextureView,
    ui: &mut UiState,
    frame: EguiFrame<'_>,
    window_size: (u32, u32),
) -> (
    Vec<wgpu::CommandBuffer>,
    Option<Duration>,
    Option<PanelOutput>,
) {
    let connection = frame.app.replica.connection();
    let raw = g.egui.input.take_egui_input(&g.window);
    // `ps` on macOS is a process spawn: only pay for it while the HUD shows the value
    let rss = if ui.hud.visible {
        ui.rss.sample(Instant::now())
    } else {
        None
    };
    let gpu_bytes = g.gpu.mem.total();
    let background = g.renderer.palette().background;
    let mut panel_out = None;
    let EguiFrame {
        app,
        house,
        mut editor,
        now_ms,
    } = frame;
    let mut full = g.egui.ctx.run_ui(raw, |root| {
        connection_banner(root, &ui.i18n, connection);
        if let Some(p) = &mut ui.pairing
            && p.guard.is_none()
        {
            p.request = p
                .panel
                .show(root.ctx(), &ui.i18n, &p.address, &p.fingerprint);
        }
        if let Some(e) = editor.as_mut() {
            let vp = root.max_rect().size();
            let (touch_pin, save_view, import, devices, settings) =
                editor_bar(root, &ui.i18n, e, ui.hub);
            if settings {
                ui.hub_settings_action = Some(ui.hub_settings.open());
            }
            if let Some(a) = ui
                .hub_settings
                .show(root.ctx(), &ui.i18n, app.hub_settings())
            {
                ui.hub_settings_action = Some(a);
            }
            ui.import_request |= import;
            if devices {
                ui.devices_action = Some(ui.devices.open());
            }
            if let Some(a) = ui.devices.show(
                root.ctx(),
                &ui.i18n,
                app.devices(),
                app.pair_code(),
                crate::hub_cli::unix_ms(),
            ) {
                ui.devices_action = Some(a);
            }
            if touch_pin {
                ui.pin_setup = Some(String::new());
            }
            if save_view {
                ui.view_save = Some((String::new(), false));
            }
            if let Some((name, home)) = &mut ui.view_save {
                let mut done = false;
                let mut cancel = false;
                egui::Window::new(ui.i18n.t("views-save"))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                    .show(root.ctx(), |w| {
                        w.text_edit_singleline(name);
                        w.checkbox(home, ui.i18n.t("views-home"));
                        w.horizontal(|w| {
                            done = w.button(ui.i18n.t("editor-ok")).clicked()
                                && !name.trim().is_empty();
                            cancel = w.button(ui.i18n.t("editor-cancel")).clicked();
                        });
                    });
                if done {
                    ui.view_save_done = ui.view_save.take();
                } else if cancel {
                    ui.view_save = None;
                }
            }
            e.show_room_prompt(root.ctx(), &ui.i18n);
            e.show_opening_form(root.ctx(), &ui.i18n, house);
            e.show_floors(root.ctx(), &ui.i18n, house);
            e.show_library(root.ctx(), &ui.i18n);
            e.show_object_form(root.ctx(), &ui.i18n, house);
            e.show_picker(root.ctx(), &ui.i18n, app.entities());
            if let Some(Some(i)) = floor_switcher(root.ctx(), &ui.i18n, house, Some(e.floor), false)
            {
                ui.floor_request = Some(Some(i));
            }
            if e.view == EditorView::Plan {
                e.draw_plan(root, house, Vec2::new(vp.x, vp.y), background);
            }
        } else {
            if let Some(choice) =
                floor_switcher(root.ctx(), &ui.i18n, house, app.active_floor(), true)
            {
                ui.floor_request = Some(choice);
            }
            wall_toggle(root.ctx(), &ui.i18n, &mut ui.wall_mode, &mut ui.exploded);
            ui.view_choice = views_menu(root.ctx(), &ui.i18n, house);
            if viewer_import_allowed(ui.touch_editor) {
                egui::Area::new(egui::Id::unique("viewer-import"))
                    .anchor(egui::Align2::LEFT_TOP, egui::vec2(8.0, 48.0))
                    .show(root.ctx(), |area| {
                        if area.button(ui.i18n.t("import-button")).clicked() {
                            ui.import_request = true;
                        }
                    });
            }
            if ui.touch_editor && ui.pin_entry.is_none() {
                ui.touch_request = crate::touch_ui::edit_button(root.ctx(), &ui.i18n);
            }
        }
        if let Some(entry) = &mut ui.pin_entry {
            ui.touch_request =
                crate::touch_ui::pin_pad(root.ctx(), &ui.i18n, entry).or(ui.touch_request.take());
        }
        if let Some(entry) = &mut ui.pin_setup {
            ui.touch_request =
                crate::touch_ui::pin_setup(root.ctx(), &ui.i18n, entry).or(ui.touch_request.take());
        }
        if let Some(fb) = &mut ui.file_browser {
            let mut open = true;
            ui.import_chosen = fb.show(root.ctx(), &ui.i18n, &mut open);
            if !open || ui.import_chosen.is_some() {
                ui.file_browser = None;
            }
        }
        if let Some((text, until)) = &ui.notice_text {
            let now = Instant::now();
            if now < *until {
                egui::Area::new(egui::Id::unique("notice-text"))
                    .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 96.0))
                    .order(egui::Order::Tooltip)
                    .show(root.ctx(), |area| {
                        egui::Frame::popup(area.style()).show(area, |area| {
                            area.label(text.as_str());
                        });
                    });
                root.ctx().request_repaint_after(*until - now);
            } else {
                ui.notice_text = None;
            }
        }
        if let Some((key, until)) = ui.notice {
            let now = Instant::now();
            if now < until {
                let text = ui.i18n.t(key);
                egui::Area::new(egui::Id::unique("notice"))
                    .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 56.0))
                    .order(egui::Order::Tooltip)
                    .show(root.ctx(), |area| {
                        egui::Frame::popup(area.style()).show(area, |area| {
                            area.label(text.as_ref());
                        });
                    });
                root.ctx().request_repaint_after(until - now);
            } else {
                ui.notice = None;
            }
        }
        if let Some(panel) = &mut ui.panel {
            let size = root.max_rect().size();
            let target = app
                .panel_target(&panel.object)
                .map(|(id, state, kind)| PanelTarget { id, state, kind });
            panel_out = Some(panel.show(
                root,
                PanelLayout::for_size(size.x, size.y),
                target,
                &ui.i18n,
                now_ms,
                connection == ConnectionState::Connected,
            ));
        }
        if let Some((pos, until)) = ui.blocked_hint {
            let now = Instant::now();
            if now < until {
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
                root.ctx().request_repaint_after(until - now);
            } else {
                ui.blocked_hint = None;
            }
        }
        ui.hud.show(root.ctx(), &ui.i18n, &ui.stats, rss, gpu_bytes);
    });
    g.egui
        .input
        .handle_platform_output(&g.window, full.platform_output);
    let primitives = g.egui.ctx.tessellate(full.shapes, full.pixels_per_point);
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
                .renderer
                .update_texture(&g.gpu.device, &g.gpu.queue, *id, delta);
        }
    }
    let mut encoder = g
        .gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("egui"),
        });
    let mut cmds = g.egui.renderer.update_buffers(
        &g.gpu.device,
        &g.gpu.queue,
        &mut encoder,
        &primitives,
        &screen,
    );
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
        g.egui.renderer.render(&mut pass, &primitives, &screen);
    }
    for id in &full.textures_delta.free {
        g.egui.renderer.free_texture(id);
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

/// Blocks on a future that resolves without an async runtime's I/O (wgpu setup).
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a bare current-thread runtime always builds")
        .block_on(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Phase 2 review M12/M13: the import is reachable from the viewer (not only the
    /// editor), except on PIN-protected touch devices; kiosk mode uses the confined
    /// browser, the desktop the native dialog.
    #[test]
    fn import_routes() {
        assert!(viewer_import_allowed(false));
        assert!(
            !viewer_import_allowed(true),
            "touch editor: only through the PIN"
        );
        assert_eq!(import_route(false, true), ImportRoute::NativeDialog);
        assert_eq!(import_route(true, true), ImportRoute::Browser);
        assert_eq!(
            import_route(false, false),
            ImportRoute::Browser,
            "built without file-dialog"
        );
    }

    /// Phase 2 review I2: replacing the house (import) saves unsaved edits first.
    /// P3.1.4: on a conflict the unsaved document is written next to the house file.
    #[test]
    fn conflict_offers_the_doc_as_export() {
        let dir = std::env::temp_dir().join(format!("fl-conflict-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let house = dir.join("home.ron");
        let a = write_conflict(&house, "(mine)", 1_764_400_000).unwrap();
        assert_eq!(a, dir.join("home-conflict-1764400000.ron"));
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "(mine)");
        let b = write_conflict(&house, "(again)", 1_764_400_000).unwrap();
        assert_ne!(a, b, "an earlier export is never overwritten");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replacing_the_house_saves_unsaved_edits_first() {
        let house =
            floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
                .unwrap();
        let mut e = Editor::new(&house, Vec2::new(800.0, 600.0));
        assert!(!save_before_replacing(None));
        assert!(!save_before_replacing(Some(&e)));
        e.dirty = true;
        assert!(save_before_replacing(Some(&e)));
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

    #[test]
    fn external_events_reset_surface_retries() {
        assert!(resets_surface_retries(&WindowEvent::Occluded(false)));
        assert!(resets_surface_retries(&WindowEvent::Resized(
            PhysicalSize::new(800, 600)
        )));
        assert!(resets_surface_retries(&WindowEvent::Focused(true)));
        assert!(!resets_surface_retries(&WindowEvent::RedrawRequested));
        assert!(!resets_surface_retries(&WindowEvent::Occluded(true)));
    }
}
