//! The native host of the shared shell (`floorlight_ui::app::Shell`): the winit window,
//! the wgpu surface, egui-winit input, files, the touch PIN and the client role's pairing.
//!
//! Everything that does not need the OS lives in `floorlight_ui::app` (P3.3.1), so the
//! browser client runs the same shell.

use std::sync::Arc;
use std::time::{Duration, Instant};

use floorlight_core::{ClientEnd, StartupMarks, Waker};
use floorlight_house::import::Import;
use floorlight_render::{GpuContext, GpuOptions, MAX_ASSET_TEXTURE, gpu::create_instance};
use floorlight_ui::I18n;
use floorlight_ui::app::input::{self, WindowAction};
use floorlight_ui::app::{AppState, Host, Scene, SetPinError, Shell, UiState};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};

use crate::mem::RssSampler;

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

/// What only the native host knows.
pub struct NativeOptions {
    /// The house file's name on the core host; its directory takes conflict exports.
    pub house_path: std::path::PathBuf,
    /// `config.toml` (the touch editor PIN lives there).
    pub config_path: std::path::PathBuf,
    /// Kiosk mode: imports use the confined in-app file browser.
    pub kiosk: bool,
    /// `--size WxH`: the window's logical size (also a windowed kiosk for previews).
    pub window_size: Option<(u32, u32)>,
    /// The client role's first-run pairing, if it is still needed.
    pub pairing: Option<PairingFlow>,
    /// Role, hub, version and language of this process (P6.1.1).
    pub process: floorlight_ui::app::settings::ProcessInfo,
}

/// The platform side: window, egui input and files.
struct NativeHost {
    window: Option<Arc<Window>>,
    egui: Option<egui_winit::State>,
    opts: NativeOptions,
    rss: RssSampler,
    file_browser: Option<crate::file_browser::FileBrowser>,
    import: Option<Result<Import, String>>,
    /// A file picked for the settings (themes, bundles; P6.1.1).
    picked: Option<floorlight_ui::app::host::PickedFile>,
    /// The kiosk's backlight, looked up on the first power change (P6.3.2).
    backlight: Option<Option<crate::backlight::Backlight>>,
}

impl NativeHost {
    fn stored_pin(&self) -> Option<crate::touch_lock::PinHash> {
        crate::config::DeviceConfig::load(&self.opts.config_path)
            .ok()
            .and_then(|c| c.touch_pin().and_then(|p| p.parse().ok()))
    }

    fn import(&mut self, path: &std::path::Path) {
        tracing::info!(path = %path.display(), "importing");
        self.import = Some(crate::import::import_file(path).map_err(|e| e.to_string()));
    }
}

impl Host for NativeHost {
    fn request_redraw(&mut self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn egui_input(&mut self) -> egui::RawInput {
        match (&mut self.egui, &self.window) {
            (Some(s), Some(w)) => s.take_egui_input(w),
            _ => egui::RawInput::default(),
        }
    }

    fn egui_output(&mut self, output: egui::PlatformOutput) {
        if let (Some(s), Some(w)) = (&mut self.egui, &self.window) {
            s.handle_platform_output(w, output);
        }
    }

    fn pre_present(&mut self) {
        if let Some(w) = &self.window {
            w.pre_present_notify();
        }
    }

    fn recreate_surface(&mut self, instance: &wgpu::Instance) -> Option<wgpu::Surface<'static>> {
        let w = self.window.clone()?;
        instance
            .create_surface(w)
            .map_err(|e| tracing::error!(error = %e, "cannot recreate the surface"))
            .ok()
    }

    fn unix_ms(&self) -> u64 {
        crate::hub_cli::unix_ms()
    }

    fn rss_bytes(&mut self) -> Option<u64> {
        self.rss.sample(Instant::now())
    }

    /// The native dialog on the desktop, the confined browser in kiosk mode.
    fn pick_import(&mut self) {
        #[cfg(feature = "file-dialog")]
        if import_route(self.opts.kiosk, true) == ImportRoute::NativeDialog {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter(
                    "Sweet Home 3D, floorlight house",
                    &["sh3", "SH3", "ron", "RON"],
                )
                .pick_file()
            {
                self.import(&path);
            }
            return;
        }
        let roots = crate::file_browser::KIOSK_ROOTS
            .iter()
            .map(std::path::PathBuf::from)
            .collect();
        self.file_browser = Some(crate::file_browser::FileBrowser::new(
            roots,
            &["sh3", "ron"],
        ));
    }

    fn take_import(&mut self) -> Option<Result<Import, String>> {
        self.import.take()
    }

    fn save_conflict(&mut self, doc: &str) -> Result<String, String> {
        let unix_s = crate::hub_cli::unix_ms() / 1000;
        write_conflict(&self.opts.house_path, doc, unix_s)
            .map(|p| p.display().to_string())
            .map_err(|e| e.to_string())
    }

    fn has_pin(&mut self) -> bool {
        self.stored_pin().is_some()
    }

    fn check_pin(&mut self, pin: &str) -> bool {
        self.stored_pin().is_some_and(|h| h.verify(pin))
    }

    fn set_pin(&mut self, pin: &str) -> Result<(), SetPinError> {
        use crate::config::DeviceConfig;
        let hash = crate::touch_lock::PinHash::new(pin).map_err(|_| SetPinError::Format)?;
        DeviceConfig::load(&self.opts.config_path)
            .and_then(|mut c| {
                c.set_touch_pin(Some(&hash.to_string()));
                c.save(&self.opts.config_path)
            })
            .map_err(|e| SetPinError::Failed(e.to_string()))
    }

    fn prefs(&mut self) -> floorlight_ui::app::DevicePrefs {
        match crate::config::DeviceConfig::load(&self.opts.config_path) {
            Ok(c) => c.prefs(),
            Err(e) => {
                tracing::warn!(error = %e, "cannot read the viewer preferences");
                Default::default()
            }
        }
    }

    fn process_info(&self) -> floorlight_ui::app::settings::ProcessInfo {
        self.opts.process.clone()
    }

    fn device_settings(&mut self) -> floorlight_ui::app::settings::DeviceSettings {
        match crate::config::DeviceConfig::load(&self.opts.config_path) {
            Ok(c) => c.device_settings(),
            Err(e) => {
                tracing::warn!(error = %e, "cannot read the device settings");
                Default::default()
            }
        }
    }

    fn set_device_settings(
        &mut self,
        s: &floorlight_ui::app::settings::DeviceSettings,
    ) -> Result<(), String> {
        use crate::config::DeviceConfig;
        s.validate().map_err(|e| e.key().to_owned())?;
        let before = DeviceConfig::load(&self.opts.config_path)
            .map(|c| c.device_settings().keyring)
            .unwrap_or(false);
        DeviceConfig::load(&self.opts.config_path)
            .and_then(|mut c| {
                c.set_device_settings(s);
                c.save(&self.opts.config_path)
            })
            .map_err(|e| e.to_string())?;
        if s.keyring != before {
            // the HA secrets move with the switch (P6.2.2)
            crate::secret_store::set_prefer_keyring(s.keyring);
            let creds = self.opts.config_path.with_file_name("credentials.toml");
            crate::credentials::relocate_ha_secrets(&creds, crate::secret_store::keyring())
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn pick_file(&mut self, purpose: floorlight_ui::app::host::FilePurpose) {
        use floorlight_ui::app::host::{FilePurpose, PickedFile};
        let (label, ext, max): (&str, &[&str], u64) = match purpose {
            FilePurpose::Theme => ("Theme", &["toml"], crate::themes::THEME_MAX_BYTES),
            FilePurpose::Bundle => ("floorlight", &["floorlight"], 256 << 20),
            FilePurpose::Underlay => (
                "Floor plan",
                &["png", "jpg", "jpeg"],
                floorlight_protocol::ASSET_MAX_UPLOAD as u64,
            ),
        };
        #[cfg(feature = "file-dialog")]
        {
            let Some(path) = rfd::FileDialog::new().add_filter(label, ext).pick_file() else {
                return;
            };
            let too_big = std::fs::metadata(&path).map_or(true, |m| m.len() > max);
            if too_big {
                tracing::warn!(path = %path.display(), "the picked file is too large or unreadable");
                return;
            }
            match std::fs::read(&path) {
                Ok(bytes) => {
                    self.picked = Some(PickedFile {
                        purpose,
                        name: path
                            .file_name()
                            .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
                        bytes,
                        too_large: false,
                    });
                }
                Err(e) => tracing::warn!(error = %e, "cannot read the picked file"),
            }
        }
        #[cfg(not(feature = "file-dialog"))]
        {
            let _ = (label, ext, max, PickedFile::clone);
            tracing::warn!("built without a file dialog; import themes and bundles from the CLI");
        }
    }

    fn take_file(&mut self) -> Option<floorlight_ui::app::host::PickedFile> {
        self.picked.take()
    }

    fn save_file(&mut self, name: &str, bytes: Vec<u8>) -> Result<(), String> {
        #[cfg(feature = "file-dialog")]
        {
            let Some(path) = rfd::FileDialog::new().set_file_name(name).save_file() else {
                return Ok(());
            };
            write_download(&path, &bytes).map_err(|e| e.to_string())
        }
        #[cfg(not(feature = "file-dialog"))]
        {
            let _ = (name, bytes);
            Err("built without a file dialog".into())
        }
    }

    fn set_power(&mut self, power: floorlight_ui::kiosk::Power, dim_level: f32) -> bool {
        let b = self.backlight.get_or_insert_with(|| {
            let b = crate::backlight::find(std::path::Path::new(crate::backlight::SYSFS));
            match &b {
                Some(_) => tracing::info!("kiosk dims through the backlight"),
                None => tracing::info!("no writable backlight; the kiosk dims with an overlay"),
            }
            b
        });
        match b {
            Some(b) => match b.set(power, dim_level) {
                Ok(()) => true,
                Err(e) => {
                    tracing::warn!(error = %e, "cannot set the backlight");
                    false
                }
            },
            None => false,
        }
    }

    fn local_day_ms(&self) -> u64 {
        crate::local_time::day_ms(crate::hub_cli::unix_ms(), crate::local_time::offset_s())
    }

    fn restart(&mut self) {
        if !self.opts.process.restart_supported {
            return;
        }
        let stored_role = self.device_settings().startup_role.is_some();
        crate::restart::restart_now(stored_role);
    }

    fn set_prefs(&mut self, prefs: &floorlight_ui::app::DevicePrefs) {
        use crate::config::DeviceConfig;
        let saved = DeviceConfig::load(&self.opts.config_path).and_then(|mut c| {
            c.set_prefs(prefs);
            c.save(&self.opts.config_path)
        });
        if let Err(e) = saved {
            tracing::warn!(error = %e, "cannot store the viewer preferences");
        }
    }

    fn host_ui(&mut self, ctx: &egui::Context, i18n: &I18n) {
        if let Some(p) = &mut self.opts.pairing
            && p.guard.is_none()
        {
            p.request = p.panel.show(ctx, i18n, &p.address, &p.fingerprint);
        }
        if let Some(fb) = &mut self.file_browser {
            let mut open = true;
            let chosen = fb.show(ctx, i18n, &mut open);
            if !open || chosen.is_some() {
                self.file_browser = None;
            }
            if let Some(path) = chosen {
                self.import(&path);
            }
        }
    }
}

struct Native {
    shell: Shell,
    host: NativeHost,
    start: Instant,
    marks: StartupMarks,
    fatal: Option<String>,
    /// Kiosk: the mouse cursor hides at this time (3 s without movement, P6.3.2).
    cursor_hide_at: Option<Instant>,
    /// The pointer in logical px (the macOS title-bar drag area, P8.12.2).
    pointer: Option<egui::Pos2>,
    /// A double-click on the drag area zooms the window (D38).
    title_clicks: crate::macos_window::DoubleClick,
}

/// The kiosk hides the cursor after this long without mouse movement.
const CURSOR_HIDE: Duration = Duration::from_secs(3);

/// Runs the shell until the window closes.
pub fn run(
    event_loop: EventLoop<UserEvent>,
    state: AppState,
    client: ClientEnd,
    scene: Scene,
    ui: UiState,
    opts: NativeOptions,
    start: Instant,
) -> Result<(), String> {
    let mut app = Native {
        shell: Shell::new(state, client, scene, ui),
        host: NativeHost {
            window: None,
            egui: None,
            opts,
            rss: RssSampler::default(),
            file_browser: None,
            import: None,
            picked: None,
            backlight: None,
        },
        start,
        cursor_hide_at: None,
        pointer: None,
        title_clicks: crate::macos_window::DoubleClick::default(),
        marks: StartupMarks::new(0),
        fatal: None,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("event loop failed: {e}"))?;
    match app.fatal {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// The window's logical size and whether it is fullscreen: `--size` wins over the default
/// 1280 × 800 and keeps a kiosk windowed (previews at 800 × 480).
fn window_layout(size: Option<(u32, u32)>, kiosk: bool) -> (LogicalSize<f64>, bool) {
    match size {
        Some((w, h)) => (LogicalSize::new(f64::from(w), f64::from(h)), false),
        None => (LogicalSize::new(1280.0, 800.0), kiosk),
    }
}

impl Native {
    /// Puts the macOS window buttons into the rail head again and tells the shell where
    /// they are (P8.12.2). AppKit lays them out anew on resizes, focus changes and
    /// fullscreen changes, so this runs after each of those.
    fn layout_title_bar(&mut self) {
        let Some(w) = &self.host.window else {
            return;
        };
        #[cfg(target_os = "macos")]
        let lights = if self.host.opts.kiosk {
            None
        } else {
            crate::macos_window::TitleBar::layout(w)
        };
        #[cfg(not(target_os = "macos"))]
        let lights = None;
        let insets = crate::macos_window::insets(
            cfg!(target_os = "macos"),
            self.host.opts.kiosk,
            w.fullscreen().is_some(),
            lights,
        );
        self.shell.set_chrome_insets(insets);
    }

    /// A left press on the empty header drags the window, a double-click zooms it (D38).
    /// `true`: the press was taken and does not reach egui.
    fn title_bar_press(&mut self, event: &WindowEvent, now_ms: u64) -> bool {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self.host.window.as_ref().map_or(1.0, |w| w.scale_factor());
                let p = position.to_logical::<f32>(scale);
                self.pointer = Some(egui::pos2(p.x, p.y));
                false
            }
            WindowEvent::CursorLeft { .. } => {
                self.pointer = None;
                false
            }
            WindowEvent::MouseInput {
                state: winit::event::ElementState::Pressed,
                button: winit::event::MouseButton::Left,
                ..
            } => {
                let (Some(p), Some(w)) = (self.pointer, &self.host.window) else {
                    return false;
                };
                if !self.shell.window_drag_at(p) {
                    return false;
                }
                if self.title_clicks.press(now_ms, p) {
                    w.set_maximized(!w.is_maximized());
                } else if let Err(e) = w.drag_window() {
                    tracing::debug!(%e, "window drag refused");
                }
                true
            }
            WindowEvent::MouseInput {
                state: winit::event::ElementState::Pressed,
                button: winit::event::MouseButton::Back,
                ..
            } => {
                // the mouse's back button goes back like a browser (ADR 0061)
                self.shell.go_back(now_ms, &mut self.host);
                true
            }
            WindowEvent::Resized(_) | WindowEvent::Focused(_) | WindowEvent::Occluded(_) => {
                self.layout_title_bar();
                false
            }
            _ => false,
        }
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn init_gfx(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let (size, fullscreen) = window_layout(self.host.opts.window_size, self.host.opts.kiosk);
        let mut attrs = Window::default_attributes()
            .with_title("floorlight")
            .with_inner_size(size);
        if fullscreen {
            // kiosk (P6.3.2): fullscreen without decorations
            attrs = attrs
                .with_fullscreen(Some(winit::window::Fullscreen::Borderless(None)))
                .with_decorations(false);
        }
        #[cfg(target_os = "macos")]
        if !self.host.opts.kiosk {
            attrs = crate::macos_window::attributes(attrs);
        }
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .map_err(|e| format!("cannot create the window: {e}"))?,
        );
        #[cfg(target_os = "macos")]
        crate::macos_window::set_dock_icon();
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
        let egui = egui_winit::State::new(
            self.shell.egui_ctx().clone(),
            egui::ViewportId::ROOT,
            event_loop,
            Some(window.scale_factor() as f32),
            None,
            Some(MAX_ASSET_TEXTURE as usize),
        );
        let scale = window.scale_factor();
        self.host.window = Some(window);
        self.layout_title_bar();
        self.host.egui = Some(egui);
        self.shell.attach_gfx(
            gpu,
            surface,
            (size.width, size.height),
            scale,
            &mut self.host,
        );
        Ok(())
    }

    fn redraw(&mut self) {
        let t0 = Instant::now();
        let now_ms = self.now_ms();
        if self.shell.redraw(now_ms, &mut self.host) {
            if self.marks.startup_ms().is_none() {
                let us = u64::try_from(self.start.elapsed().as_micros()).unwrap_or(u64::MAX);
                self.marks.mark_first_frame(us);
                tracing::info!(ms = self.marks.startup_ms(), "first frame presented");
            }
            self.shell
                .record_frame_ms(t0.elapsed().as_secs_f32() * 1000.0);
        }
        if let Some(p) = &mut self.host.opts.pairing
            && let Some(req) = p.request.take()
        {
            let pair = p.pair.clone();
            let proxy = p.proxy.clone();
            std::thread::spawn(move || {
                let _ = proxy.send_event(UserEvent::Paired(pair(req.code, req.name)));
            });
        }
    }
}

impl ApplicationHandler<UserEvent> for Native {
    fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } = cause {
            if self.cursor_hide_at.is_some_and(|t| t <= Instant::now()) {
                self.cursor_hide_at = None;
                if let Some(w) = &self.host.window {
                    w.set_cursor_visible(false);
                }
            }
            let now_ms = self.now_ms();
            self.shell.timer(now_ms, &mut self.host);
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.shell.has_gfx() {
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
                let now_ms = self.now_ms();
                self.shell.wake(now_ms, &mut self.host);
            }
            UserEvent::Paired(result) => {
                if let Some(p) = &mut self.host.opts.pairing {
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
                self.host.request_redraw();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        // kiosk: input resets the idle timers before egui sees it, and the touch that wakes
        // the screen reaches no widget (phase 6 review C1)
        let now_ms = self.now_ms();
        if input::kiosk_gate(&mut self.shell, &event, now_ms, &mut self.host) {
            return;
        }
        if self.title_bar_press(&event, now_ms) {
            return;
        }
        let consumed = match (&mut self.host.egui, &self.host.window) {
            (Some(s), Some(w)) if !matches!(event, WindowEvent::RedrawRequested) => {
                let r = s.on_window_event(w, &event);
                if r.repaint {
                    w.request_redraw();
                }
                r.consumed
            }
            _ => false,
        };
        if self.host.opts.kiosk && matches!(event, WindowEvent::CursorMoved { .. }) {
            if self.cursor_hide_at.is_none()
                && let Some(w) = &self.host.window
            {
                w.set_cursor_visible(true);
            }
            self.cursor_hide_at = Some(Instant::now() + CURSOR_HIDE);
        }
        match input::window_event(&mut self.shell, &event, consumed, now_ms, &mut self.host) {
            WindowAction::Redraw => self.redraw(),
            WindowAction::Exit => event_loop.exit(),
            WindowAction::Nothing => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // the save-or-discard question allowed closing the window (P10.5.1)
        if self.shell.take_quit() {
            event_loop.exit();
            return;
        }
        let shell = self
            .shell
            .next_wake_ms()
            .map(|ms| self.start + Duration::from_millis(ms));
        let at = match (shell, self.cursor_hide_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        event_loop.set_control_flow(match at {
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        });
    }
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

/// Blocks on a future that resolves without an async runtime's I/O (wgpu setup).
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a bare current-thread runtime always builds")
        .block_on(f)
}

/// Writes a file the user saved (a bundle, which may hold credentials) readable by the
/// owner only, also when it replaces an existing file (Q-APP-2). In place, not through
/// a temp file: the target's folder is the user's, not ours.
#[cfg_attr(not(feature = "file-dialog"), allow(dead_code))]
fn write_download(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(path)?;
    #[cfg(unix)]
    {
        // `mode` applies to a new file only
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    f.write_all(bytes)?;
    f.sync_all()
}

#[cfg(test)]
mod tests {

    /// Quality Q-APP-2: a downloaded bundle may hold credentials: only the owner reads it,
    /// also when it replaces a world-readable file.
    #[cfg(unix)]
    #[test]
    fn downloads_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("floorlight-download-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("home.flbundle");
        std::fs::write(&path, b"old, longer content").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        super::write_download(&path, b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{mode:o}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn size_arg_sets_the_window_and_keeps_a_kiosk_windowed() {
        assert_eq!(
            window_layout(None, false),
            (LogicalSize::new(1280.0, 800.0), false)
        );
        assert!(window_layout(None, true).1, "a kiosk is fullscreen");
        assert_eq!(
            window_layout(Some((800, 480)), true),
            (LogicalSize::new(800.0, 480.0), false)
        );
    }

    use super::*;

    /// Phase 2 review M13: kiosk mode uses the confined browser, the desktop the native
    /// dialog.
    #[test]
    fn import_routes() {
        assert_eq!(import_route(false, true), ImportRoute::NativeDialog);
        assert_eq!(import_route(true, true), ImportRoute::Browser);
        assert_eq!(
            import_route(false, false),
            ImportRoute::Browser,
            "built without file-dialog"
        );
    }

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
}
