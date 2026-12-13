//! The iOS app (ADR 0071): the shared shell, the host, and what feeds the shell: the hub
//! link (client role), the offline demo, or the first run until the device is paired.
//!
//! Every method runs on the main thread (Swift calls them through `ffi`). Worker threads
//! (certificate probe, pairing) report through a channel and wake the main thread.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use floorlight_core::{IN_PROC_CAPACITY, ServerEnd, in_proc_pair};
use floorlight_link::IoWake;
use floorlight_link::hub_client::{
    self, HubLink, HubTarget, LinkConfig, LinkFailure, Liveness, Route,
};
use floorlight_render::{GpuContext, GpuOptions, OrbitCamera, gpu::create_instance};
use floorlight_ui::I18n;
use floorlight_ui::app::settings::{ProcessInfo, ProcessRole};
use floorlight_ui::app::shell::{Insets, PointerPhase};
use floorlight_ui::app::state::{AppState, bounds_or_default, home_pose};
use floorlight_ui::app::{Host, Scene, Shell, UiState};
use floorlight_web::demo_core::{DEMO_HOUSE_RON, DemoCore};
use glam::Vec2;

use crate::config::{Credentials, HubCredentials, StartConfig, StoredRemote};
use crate::first_run::{FirstRun, Request};
use crate::host::MobileHost;
use crate::keys::{NativeKey, key_events, text_events};
use crate::lifecycle::{Lifecycle, Phase};
use crate::platform::{Platform, PlatformWaker, ScanKind};
use crate::surface::Layer;
use crate::touch::{TouchPhase, shell_event};

/// What feeds the shell.
enum Backend {
    /// Not paired yet: the server end waits for the hub link.
    Waiting {
        server: ServerEnd,
        io: Arc<IoWake>,
    },
    Hub(HubLink),
    /// The offline demo, answered on the main thread.
    Demo {
        core: Box<DemoCore>,
        server: ServerEnd,
        next_tick_ms: u64,
    },
    /// Only while switching.
    Switching,
}

/// A Home Assistant sign-in step, finished on a worker thread.
enum HaStep {
    /// HA asks for a second factor.
    NeedMfa(floorlight_link::ha_auth::LoginSession),
    /// Signed in, and the add-on answered through ingress.
    Done { refresh: String, slug: String },
}

/// Results of worker threads.
enum Work {
    Probed(Result<[u8; 32], String>),
    HaLogin {
        url: String,
        /// A message key or an error text on failure.
        result: Result<HaStep, String>,
        /// The flow to try the code again with (HA keeps it after a wrong code).
        retry: Option<floorlight_link::ha_auth::LoginSession>,
    },
    Paired {
        target: HubTarget,
        fingerprint: [u8; 32],
        result: Result<floorlight_protocol::PairResponse, String>,
    },
}

/// The server-side waker: the I/O thread's (hub link) and the main thread's (demo).
struct ServerWaker {
    io: Arc<IoWake>,
    platform: Arc<dyn Platform>,
}

impl floorlight_core::Waker for ServerWaker {
    fn wake(&self) {
        floorlight_core::Waker::wake(&*self.io);
        self.platform.wake();
    }
}

/// The running app.
pub struct MobileApp {
    shell: Shell,
    host: MobileHost,
    platform: Arc<dyn Platform>,
    start: Instant,
    lifecycle: Lifecycle,
    backend: Backend,
    work_tx: Sender<Work>,
    work_rx: Receiver<Work>,
    gpu_failed: bool,
    /// What the Keychain keeps (written back through `save_credentials`).
    creds: Credentials,
    device_name: String,
    /// A Home Assistant login waiting for its second factor, and its URL.
    ha_flow: Option<(floorlight_link::ha_auth::LoginSession, String)>,
    /// A deep link the UI has not taken yet (review phase-13 M6).
    pending_link: Option<floorlight_core::deeplink::DeepLink>,
}

/// An empty house until the hub sends its own (rev 0 = not known yet).
fn empty_house() -> floorlight_house::House {
    floorlight_house::House {
        area_map: Vec::new(),
        energy: None,
        people: Vec::new(),
        schema: floorlight_house::model::SCHEMA_VERSION,
        name: String::new(),
        north_deg: 0.0,
        units: Default::default(),
        floors: Vec::new(),
        views: Vec::new(),
        triggers: Vec::new(),
    }
}

impl MobileApp {
    /// Builds the app from Swift's start configuration.
    ///
    /// # Errors
    /// The demo house does not build, or the hub link cannot start its thread.
    pub fn new(cfg: &StartConfig, platform: Arc<dyn Platform>) -> Result<Self, String> {
        let data_dir = PathBuf::from(&cfg.data_dir);
        let mut stored = Credentials {
            hub: cfg.hub.clone(),
            remote: cfg.remote.clone(),
        };
        if let Some(Err(e)) = stored
            .hub
            .as_ref()
            .map(crate::config::StoredHub::credentials)
        {
            tracing::warn!(error = %e, "ignoring the stored hub");
            stored.hub = None;
        }
        if let Some(Err(e)) = stored.remote.as_ref().map(|r| r.route("")) {
            tracing::warn!(error = %e, "ignoring the stored Home Assistant login");
            stored.remote = None;
        }
        let paired = stored.hub.is_some() || stored.remote.is_some();
        let process = ProcessInfo {
            role: ProcessRole::Client,
            hub: stored.hub.as_ref().map(|h| h.address.clone()),
            system_language: cfg.language(),
            hostname: cfg.device_name.clone(),
            ..ProcessInfo::default()
        };
        let egui_ctx_probe = egui::Context::default();
        let mut host = MobileHost::new(platform.clone(), egui_ctx_probe, data_dir, process);
        host.utc_offset_s = cfg.utc_offset_s;
        let language = host
            .settings
            .language
            .as_deref()
            .and_then(|l| {
                floorlight_ui::i18n::LANGUAGES
                    .iter()
                    .copied()
                    .find(|x| *x == l)
            })
            .unwrap_or_else(|| cfg.language());

        let io = IoWake::new();
        let (server, client) = in_proc_pair(
            Arc::new(ServerWaker {
                io: io.clone(),
                platform: platform.clone(),
            }),
            Arc::new(PlatformWaker(platform.clone())),
            IN_PROC_CAPACITY,
        );
        let (house, rev) = if cfg.demo && !paired {
            let house =
                floorlight_house::from_ron_str(DEMO_HOUSE_RON).map_err(|e| e.to_string())?;
            (house, 1)
        } else {
            (empty_house(), 0)
        };
        let geometry = floorlight_house::build_geometry(&house)
            .map_err(|e| format!("cannot build house geometry: {e}"))?;
        let mut state = AppState::new(OrbitCamera::framing(bounds_or_default(&house)));
        if let Some(pose) = home_pose(&house, 0) {
            state.camera.set_home_pose(pose);
        }
        let mut ui = UiState::new(I18n::new(language));
        // admins manage the hub from here too; the hub checks every message's role
        ui.hub = true;
        let shell = Shell::new(
            state,
            client,
            Scene {
                house,
                geometry,
                rev,
            },
            ui,
        );
        shell.egui_ctx().set_os(egui::os::OperatingSystem::IOS);
        host.egui_ctx = shell.egui_ctx().clone();
        let (work_tx, work_rx) = channel();
        let mut app = Self {
            shell,
            host,
            platform,
            start: Instant::now(),
            lifecycle: Lifecycle::default(),
            backend: Backend::Waiting { server, io },
            work_tx,
            work_rx,
            gpu_failed: false,
            creds: stored,
            device_name: device_name(cfg),
            ha_flow: None,
            pending_link: None,
        };
        if paired {
            app.start_link()?;
        } else if cfg.demo {
            app.start_demo();
        } else {
            app.host.first_run = Some(FirstRun::new(&app.device_name));
        }
        app.sync_setup();
        Ok(app)
    }

    /// Milliseconds since start (the shell's clock).
    pub fn now_ms(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// The camera is there: the QR scanner can be offered.
    pub fn set_can_scan(&mut self, yes: bool) {
        self.host.can_scan = yes;
    }

    /// Whether the first run is showing.
    pub fn in_first_run(&self) -> bool {
        self.host.first_run.is_some()
    }

    /// Whether the offline demo runs.
    pub fn in_demo(&self) -> bool {
        matches!(self.backend, Backend::Demo { .. })
    }

    /// Whether a Home Assistant sign-in waits for its second factor.
    pub fn awaiting_ha_code(&self) -> bool {
        self.ha_flow.is_some()
    }

    /// Whether a hub link runs.
    pub fn linked(&self) -> bool {
        matches!(self.backend, Backend::Hub(_))
    }

    /// The link's routes from the stored credentials: the LAN first, then Home
    /// Assistant's ingress (ADR 0072).
    fn routes(&self) -> Vec<Route> {
        let mut routes = Vec::new();
        if let Some(Ok(c)) = self
            .creds
            .hub
            .as_ref()
            .map(crate::config::StoredHub::credentials)
        {
            routes.push(Route::Direct(LinkConfig {
                target: c.target,
                token: c.token,
                fingerprint: c.fingerprint,
            }));
        }
        if let Some(Ok(r)) = self
            .creds
            .remote
            .as_ref()
            .map(|r| r.route(&self.device_name))
        {
            routes.push(Route::Ingress(r));
        }
        routes
    }

    /// Connects with the stored credentials: a new link, or new routes for the running
    /// one (paired again, or a route added).
    fn start_link(&mut self) -> Result<(), String> {
        let routes = self.routes();
        if routes.is_empty() {
            return Err("no stored way to the hub".into());
        }
        if let Backend::Hub(link) = &self.backend {
            link.replace_routes(routes);
        } else {
            let Some((server, io)) = self.take_waiting() else {
                return Err("the hub link or the demo already runs".into());
            };
            let link = HubLink::spawn_routes(routes, server, io, Liveness::default())?;
            self.backend = Backend::Hub(link);
        }
        self.host.process.hub = self
            .creds
            .hub
            .as_ref()
            .map(|h| h.address.clone())
            .or_else(|| self.creds.remote.as_ref().map(|r| r.ha_url.clone()));
        self.host.first_run = None;
        self.sync_setup();
        Ok(())
    }

    /// The link gave up (every route refused: the device was revoked, the hub's
    /// certificate changed, or HA revoked the login). The credentials can never work
    /// again, and the Keychain outlives an uninstall: delete them and show the first run
    /// with the reason (review phase-13 I3).
    fn check_link(&mut self) {
        let Backend::Hub(link) = &self.backend else {
            return;
        };
        let Some(failure) = link.failure() else {
            return;
        };
        if self.creds.hub.is_none() && self.creds.remote.is_none() {
            return; // already handled; the first run shows
        }
        tracing::warn!(?failure, "the stored credentials stopped working");
        let reason = match failure {
            LinkFailure::Refused => "ios-setup-lost-access",
            LinkFailure::CertificateChanged => "ios-setup-cert-changed",
        };
        self.forget_credentials();
        self.host.first_run = Some(FirstRun::lost(&self.device_name, reason));
        self.sync_setup();
    }

    fn forget_credentials(&mut self) {
        self.creds = Credentials::default();
        self.platform.save_credentials(None);
        self.host.process.hub = None;
        self.ha_flow = None;
    }

    /// Forgets the hub (Settings → "Disconnect"; lead wiring): deletes the credentials,
    /// leaves the link idle and shows the first run.
    pub fn forget_hub(&mut self) {
        self.forget_credentials();
        if let Backend::Hub(link) = &self.backend {
            link.replace_routes(Vec::new());
        }
        self.host.first_run = Some(FirstRun::new(&self.device_name));
        self.sync_setup();
        self.host.request_redraw();
    }

    /// Opens the Home Assistant sign-in over the running link, to add the remote route
    /// to a device paired on the LAN (Settings → "Add Home Assistant access"; lead
    /// wiring). `false`: nothing is linked, or the first run already shows.
    pub fn add_ha_access(&mut self) -> bool {
        if !self.linked() || self.host.first_run.is_some() {
            return false;
        }
        self.host.first_run = Some(FirstRun::adding_ha(&self.device_name));
        self.sync_setup();
        self.host.request_redraw();
        true
    }

    /// What the Keychain keeps (tests).
    pub fn credentials(&self) -> &Credentials {
        &self.creds
    }

    /// The first run, while it shows.
    pub fn first_run(&self) -> Option<&FirstRun> {
        self.host.first_run.as_ref()
    }

    /// The first run, to drive its steps (tests).
    pub fn first_run_mut(&mut self) -> Option<&mut FirstRun> {
        self.host.first_run.as_mut()
    }

    fn start_demo(&mut self) {
        // parse first: a failure must not cost the waiting server end
        let house = match floorlight_house::from_ron_str(DEMO_HOUSE_RON) {
            Ok(h) => h,
            Err(e) => {
                tracing::error!(error = %e, "the demo house does not load");
                return;
            }
        };
        let Some((server, _io)) = self.take_waiting() else {
            return;
        };
        let core = DemoCore::new(
            &house,
            floorlight_ui::ds::gallery::builtin_palettes(),
            self.host.unix_ms(),
        );
        // a shell that started without a house (the first run) gets the demo's house as
        // a hub would send it after a pairing
        if self.shell.scene.rev == 0
            && let Err(e) = server.send(floorlight_protocol::ServerMsg::House {
                rev: 1,
                doc: DEMO_HOUSE_RON.into(),
            })
        {
            tracing::warn!(error = %e, "cannot hand the demo house to the shell");
        }
        self.backend = Backend::Demo {
            core: Box::new(core),
            server,
            next_tick_ms: self.now_ms() + floorlight_sources::demo::TICK_MS,
        };
        self.host.first_run = None;
        self.sync_setup();
        self.pump_demo();
        self.host.request_redraw();
    }

    /// The waiting server end, if nothing feeds the shell yet; a running link or demo
    /// stays untouched.
    fn take_waiting(&mut self) -> Option<(ServerEnd, Arc<IoWake>)> {
        if !matches!(self.backend, Backend::Waiting { .. }) {
            return None;
        }
        match std::mem::replace(&mut self.backend, Backend::Switching) {
            Backend::Waiting { server, io } => Some((server, io)),
            other => {
                self.backend = other;
                None
            }
        }
    }

    /// The shell hides its welcome card while the first run shows.
    fn sync_setup(&mut self) {
        self.shell.ui.host_setup = self.host.first_run.is_some();
    }

    fn pump_demo(&mut self) {
        let unix = self.host.unix_ms();
        if let Backend::Demo { core, server, .. } = &mut self.backend {
            core.pump(server, unix);
        }
    }

    // --- graphics -------------------------------------------------------------------

    /// The Metal layer is ready (or has a new size). The first call creates the GPU.
    pub fn attach(&mut self, layer: Layer, size_px: (u32, u32), scale: f64) {
        self.host.layer = Some(layer);
        self.host.size_px = size_px;
        self.host.scale = scale;
        if self.shell.has_gfx() {
            self.resize(size_px, scale);
            return;
        }
        if self.gpu_failed {
            return;
        }
        let instance = create_instance(wgpu::Backends::METAL, None);
        let gpu = crate::surface::create(&instance, layer).and_then(|surface| {
            block_on(GpuContext::with_instance(
                instance,
                GpuOptions {
                    backends: wgpu::Backends::METAL,
                    ..GpuOptions::default()
                },
                Some(&surface),
            ))
            .map(|gpu| (gpu, surface))
            .map_err(|e| e.to_string())
        });
        match gpu {
            Ok((gpu, surface)) => {
                self.shell
                    .attach_gfx(gpu, surface, size_px, scale, &mut self.host);
                self.host.request_redraw();
            }
            Err(e) => {
                tracing::error!(error = %e, "graphics setup failed");
                self.gpu_failed = true;
            }
        }
    }

    /// The drawable's size or the screen scale changed.
    pub fn resize(&mut self, size_px: (u32, u32), scale: f64) {
        self.host.size_px = size_px;
        self.host.scale = scale;
        self.shell.set_scale(scale);
        self.shell.reset_surface_retries();
        if self.lifecycle.may_draw() {
            self.shell.resize(size_px, &mut self.host);
        }
        self.host.request_redraw();
    }

    /// The safe area in UIKit points (notch, home indicator).
    pub fn set_insets(&mut self, top: f32, right: f32, bottom: f32, left: f32) {
        self.shell.set_insets(Insets {
            top,
            right,
            bottom,
            left,
        });
        self.flush();
    }

    /// The system keyboard covers `bottom` points of the view (0: hidden).
    pub fn set_keyboard_inset(&mut self, bottom: f32) {
        let bottom = if bottom.is_finite() {
            bottom.max(0.0)
        } else {
            0.0
        };
        if (bottom - self.host.keyboard_inset).abs() > 0.5 {
            self.host.keyboard_inset = bottom;
            self.host.request_redraw();
        }
    }

    /// Draws a frame if one is due. Returns whether another frame is wanted (keep the
    /// display link running).
    pub fn frame(&mut self) -> bool {
        // the flag clears on every tick, drawn or not: Swift pauses the display link on
        // `false`, so a flag left set would swallow every later request (review I1)
        self.host.redraw_requested = false;
        if !self.lifecycle.may_draw() {
            return false;
        }
        let t0 = Instant::now();
        let now = self.now_ms();
        if self.shell.redraw(now, &mut self.host) {
            self.shell
                .record_frame_ms(t0.elapsed().as_secs_f32() * 1000.0);
        }
        self.after_ui();
        self.host.redraw_requested
    }

    // --- input ----------------------------------------------------------------------

    /// One touch in UIKit points.
    pub fn touch(&mut self, id: u64, phase: TouchPhase, x: f32, y: f32) {
        let now = self.now_ms();
        let zoom = self.shell.ui_zoom().max(f32::EPSILON);
        let pos = Vec2::new(x / zoom, y / zoom);
        self.shell.reset_surface_retries();
        // egui sees every touch first (as egui-winit does in the other hosts)
        self.host
            .touch
            .egui_events(id, phase, egui::pos2(pos.x, pos.y), &mut self.host.events);
        self.host.request_redraw();
        let route = match phase {
            TouchPhase::Began => PointerPhase::Press,
            TouchPhase::Moved => PointerPhase::Move,
            TouchPhase::Ended | TouchPhase::Cancelled => PointerPhase::Release,
        };
        if self.shell.pointer_to_egui(route, pos) {
            return;
        }
        self.shell
            .pointer(shell_event(id, phase, pos), now, &mut self.host);
        self.flush();
    }

    /// Text from the native keyboard.
    pub fn text(&mut self, text: &str) {
        text_events(text, &mut self.host.events);
        self.host.request_redraw();
    }

    /// A special key from the native keyboard.
    pub fn key(&mut self, key: NativeKey) {
        key_events(key, &mut self.host.events);
        self.host.request_redraw();
    }

    // --- events from Swift ----------------------------------------------------------

    /// Server messages or worker results are waiting.
    pub fn wake(&mut self) {
        self.pump_demo();
        let now = self.now_ms();
        self.shell.wake(now, &mut self.host);
        while let Ok(w) = self.work_rx.try_recv() {
            self.work_done(w);
        }
        self.check_link();
        self.flush();
    }

    /// The time from [`MobileApp::next_wake_in_ms`] was reached.
    pub fn timer(&mut self) {
        let now = self.now_ms();
        let unix = self.host.unix_ms();
        if let Backend::Demo {
            core,
            server,
            next_tick_ms,
        } = &mut self.backend
            && *next_tick_ms <= now
        {
            core.tick(server, unix);
            *next_tick_ms = now + floorlight_sources::demo::TICK_MS;
        }
        self.shell.timer(now, &mut self.host);
        self.wake();
    }

    /// Milliseconds until [`MobileApp::timer`] is due; `None`: nothing scheduled.
    pub fn next_wake_in_ms(&self) -> Option<u64> {
        let now = self.now_ms();
        let demo = match &self.backend {
            Backend::Demo { next_tick_ms, .. } if self.lifecycle.may_draw() => Some(*next_tick_ms),
            _ => None,
        };
        let at = match (self.shell.next_wake_ms(), demo) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        at.map(|t| t.saturating_sub(now))
    }

    /// The scene phase changed.
    pub fn set_phase(&mut self, phase: Phase) {
        let a = self.lifecycle.set(phase);
        if a.suspend {
            // no GPU work in the background: the shell suspends its surface
            self.shell.resize((0, 0), &mut self.host);
        }
        if a.resume {
            self.shell.reset_surface_retries();
            self.shell.resize(self.host.size_px, &mut self.host);
            self.shell.exposed(&mut self.host);
            // Swift paused the display link in the background: ask for the first frame
            // even if a request from before is still marked as pending
            self.host.redraw_requested = false;
            self.host.request_redraw();
        }
        if a.reconnect
            && let Backend::Hub(link) = &self.backend
        {
            link.reconnect_now();
        }
    }

    /// The last deep link the UI has not taken yet. The router takes it once the house
    /// is there (`shell().scene.rev > 0`; lead wiring).
    pub fn take_deep_link(&mut self) -> Option<floorlight_core::deeplink::DeepLink> {
        self.pending_link.take()
    }

    /// A deep link (ADR 0073): handed to the shell, which routes it once the house is
    /// loaded; also kept for [`MobileApp::take_deep_link`].
    pub fn open_url(&mut self, url: &str) -> Option<floorlight_core::deeplink::DeepLink> {
        match floorlight_core::deeplink::DeepLink::parse(url) {
            Ok(l) if !l.is_empty() => {
                tracing::info!(?l, "deep link");
                self.pending_link = Some(l.clone());
                // the shell runs it as soon as the house is there (ADR 0073)
                self.shell.open_deep_link(l.clone());
                self.host.request_redraw();
                Some(l)
            }
            Ok(_) => None,
            Err(e) => {
                tracing::warn!(error = %e, "ignoring a deep link");
                None
            }
        }
    }

    /// A native scanner finished.
    pub fn scanned(&mut self, kind: ScanKind, payload: &[u8]) {
        match kind {
            ScanKind::PairingQr => {
                let text = String::from_utf8_lossy(payload);
                if let Some(f) = &mut self.host.first_run
                    && let Some(r) = f.scanned(&text)
                {
                    self.run(r);
                }
            }
            // nothing scanned: the user cancelled the capture
            ScanKind::Room if payload.is_empty() => {}
            ScanKind::Room => {
                self.host.import = Some(
                    floorlight_house::import::import_bytes("scan.roomplan.json", payload)
                        .map_err(|e| e.to_string()),
                );
            }
        }
        self.host.request_redraw();
    }

    /// A native scanner failed (`message`: the platform's text). A room scan ends the
    /// import with the error; a QR scan shows it on the address form (review I5).
    pub fn scan_failed(&mut self, kind: ScanKind, message: &str) {
        match kind {
            ScanKind::Room => self.host.import = Some(Err(message.to_owned())),
            ScanKind::PairingQr => {
                if let Some(f) = &mut self.host.first_run {
                    f.scan_failed(message);
                }
            }
        }
        self.host.request_redraw();
    }

    // --- internals ------------------------------------------------------------------

    fn flush(&mut self) {
        if self.host.first_run_request.is_some() {
            self.after_ui();
        }
    }

    /// Carries out a first-run request (the setup screen's buttons; tests drive it here).
    pub fn submit_first_run(&mut self, r: Request) {
        self.run(r);
    }

    /// Carries out what the first run asked for in the last frame.
    fn after_ui(&mut self) {
        if let Some(r) = self.host.first_run_request.take() {
            self.run(r);
        }
    }

    fn run(&mut self, r: Request) {
        match r {
            Request::Demo => self.start_demo(),
            Request::Scan => self.platform.request_scan(ScanKind::PairingQr),
            Request::Probe(target) => {
                let tx = self.work_tx.clone();
                let platform = self.platform.clone();
                spawn_worker("floorlight-probe", move || {
                    let _ = tx.send(Work::Probed(hub_client::probe_fingerprint(&target)));
                    platform.wake();
                });
            }
            Request::HaLogin {
                url,
                user,
                password,
            } => {
                let tx = self.work_tx.clone();
                let platform = self.platform.clone();
                spawn_worker("floorlight-ha-login", move || {
                    let progress = floorlight_link::ingress::base_url(&url)
                        .map_err(|e| floorlight_ha::login::LoginError::Unexpected(e.to_string()))
                        .and_then(|base| {
                            let agent = floorlight_link::ha_auth::agent(None);
                            floorlight_link::ha_auth::login(&agent, &base, &user, &password)
                        });
                    let result = ha_step(&url, progress);
                    let _ = tx.send(Work::HaLogin {
                        url,
                        result,
                        retry: None,
                    });
                    platform.wake();
                });
            }
            Request::HaMfa { code } => {
                let Some((session, url)) = self.ha_flow.take() else {
                    if let Some(f) = &mut self.host.first_run {
                        f.ha_failed("ha-login-failed-no-login".into());
                    }
                    return;
                };
                let tx = self.work_tx.clone();
                let platform = self.platform.clone();
                spawn_worker("floorlight-ha-mfa", move || {
                    let agent = floorlight_link::ha_auth::agent(None);
                    let progress = floorlight_link::ha_auth::mfa(&agent, session.clone(), &code);
                    // HA keeps the flow after a wrong code: let the user try again (M1)
                    let retry =
                        matches!(progress, Err(floorlight_ha::login::LoginError::InvalidCode))
                            .then_some(session);
                    let result = ha_step(&url, progress);
                    let _ = tx.send(Work::HaLogin { url, result, retry });
                    platform.wake();
                });
            }
            Request::Close => {
                self.host.first_run = None;
                self.ha_flow = None;
                self.sync_setup();
            }
            Request::Pair {
                target,
                fingerprint,
                code,
                name,
            } => {
                let tx = self.work_tx.clone();
                let platform = self.platform.clone();
                spawn_worker("floorlight-pair", move || {
                    let result = hub_client::pair(&target, fingerprint, &code, &name);
                    let _ = tx.send(Work::Paired {
                        target,
                        fingerprint,
                        result,
                    });
                    platform.wake();
                });
            }
        }
        self.host.request_redraw();
    }

    fn work_done(&mut self, w: Work) {
        match w {
            Work::Probed(result) => {
                let next = self.host.first_run.as_mut().and_then(|f| f.probed(result));
                if let Some(r) = next {
                    self.run(r);
                }
            }
            Work::HaLogin { url, result, retry } => self.ha_login_done(url, result, retry),
            Work::Paired {
                target,
                fingerprint,
                result,
            } => match result {
                Ok(res) => {
                    let creds = HubCredentials {
                        target,
                        token: res.token.to_string(),
                        fingerprint,
                    };
                    self.creds.hub = Some(creds.stored());
                    self.platform.save_credentials(Some(&self.creds.to_json()));
                    if let Err(e) = self.start_link() {
                        tracing::error!(error = %e, "cannot start the hub link");
                        if let Some(f) = &mut self.host.first_run {
                            f.pair_failed(e);
                        }
                    } else {
                        tracing::info!("paired with the hub");
                    }
                }
                Err(e) => {
                    tracing::warn!(error = %e, "pairing failed");
                    if let Some(f) = &mut self.host.first_run {
                        f.pair_failed(e);
                    }
                }
            },
        }
        self.host.request_redraw();
    }

    fn ha_login_done(
        &mut self,
        url: String,
        result: Result<HaStep, String>,
        retry: Option<floorlight_link::ha_auth::LoginSession>,
    ) {
        match result {
            Ok(HaStep::NeedMfa(session)) => {
                self.ha_flow = Some((session, url));
                if let Some(f) = &mut self.host.first_run {
                    f.ha_needs_mfa();
                }
            }
            Ok(HaStep::Done { refresh, slug }) => {
                let base = floorlight_link::ingress::base_url(&url).unwrap_or(url);
                // a device paired on the LAN keeps its hub and gains the remote route
                let device = self
                    .creds
                    .remote
                    .as_ref()
                    .map_or_else(|| crate::config::hex(&random_id()), |r| r.device.clone());
                self.creds.remote = Some(StoredRemote {
                    ha_url: base,
                    refresh_token: refresh,
                    slug: Some(slug),
                    device,
                });
                self.platform.save_credentials(Some(&self.creds.to_json()));
                match self.start_link() {
                    Ok(()) => tracing::info!("signed in to Home Assistant"),
                    Err(e) => {
                        if let Some(f) = &mut self.host.first_run {
                            f.ha_failed(e);
                        }
                    }
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "Home Assistant sign-in failed");
                if let Some(session) = retry {
                    self.ha_flow = Some((session, url));
                }
                if let Some(f) = &mut self.host.first_run {
                    f.ha_failed(e);
                }
            }
        }
    }

    /// The shell, for tests.
    pub fn shell(&self) -> &Shell {
        &self.shell
    }

    /// The system keyboard's height over the view, in points.
    pub fn keyboard_inset(&self) -> f32 {
        self.host.keyboard_inset
    }

    /// The host's pending egui events, for tests.
    pub fn pending_events(&self) -> usize {
        self.host.events.len()
    }

    /// Runs one UI pass without a GPU (tests): the first run and the shell's 2D layer.
    pub fn ui_pass_for_test(&mut self) {
        let now = self.now_ms();
        let mut out = self.shell.ui_pass_for_test(now, &mut self.host);
        out.textures_delta.clear();
        self.after_ui();
    }
}

/// Finishes a sign-in step on a worker thread: a second factor, or the proof that the
/// add-on answers through ingress before anything is stored (review phase-13 I3). The
/// error is a message key or an error text. Blocking.
fn ha_step(
    url: &str,
    progress: Result<floorlight_link::ha_auth::LoginProgress, floorlight_ha::login::LoginError>,
) -> Result<HaStep, String> {
    use floorlight_link::ha_auth::LoginProgress;
    use floorlight_link::ingress::{IngressError, base_url, probe_addon};
    match progress {
        Ok(LoginProgress::NeedMfa { session, .. }) => Ok(HaStep::NeedMfa(session)),
        Ok(LoginProgress::Done(tokens)) => {
            let refresh = tokens
                .refresh
                .ok_or_else(|| "ha-login-failed-unexpected".to_owned())?;
            let base = base_url(url).map_err(|_| "ios-setup-ha-bad-url".to_owned())?;
            let slug = probe_addon(&base, tokens.access.expose(), None).map_err(|e| match e {
                IngressError::NoAddon => "ios-setup-ha-no-addon".to_owned(),
                IngressError::NotHttps => "ios-setup-ha-needs-https".to_owned(),
                IngressError::Refused(_) => "ha-login-failed-invalid-auth".to_owned(),
                IngressError::Other(m) => m,
            })?;
            Ok(HaStep::Done {
                refresh: refresh.expose().to_owned(),
                slug,
            })
        }
        Err(e) => Err(format!("ha-login-failed-{}", e.code())),
    }
}

fn device_name(cfg: &StartConfig) -> String {
    if cfg.device_name.trim().is_empty() {
        "iPhone".into()
    } else {
        cfg.device_name.trim().to_owned()
    }
}

/// A random device id (the hub's device profiles, ADR 0054).
fn random_id() -> [u8; 16] {
    use ring::rand::SecureRandom;
    let mut id = [0u8; 16];
    if ring::rand::SystemRandom::new().fill(&mut id).is_err() {
        // never on iOS; a time-based id still tells devices apart
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        id.copy_from_slice(&t.to_le_bytes());
    }
    id
}

fn spawn_worker(name: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(f) {
        tracing::error!(error = %e, "cannot start a worker thread");
    }
}

/// Runs a future to completion on this thread. wgpu's adapter and device requests on
/// Metal are ready at once; the loop only covers a backend that is not.
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::tests::Recorder;

    fn temp(tag: &str) -> String {
        let d = std::env::temp_dir().join(format!("fl-mobile-app-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.display().to_string()
    }

    fn app(cfg: &str) -> (MobileApp, Arc<Recorder>) {
        let rec = Arc::new(Recorder::default());
        let cfg = StartConfig::parse(cfg).unwrap();
        (MobileApp::new(&cfg, rec.clone()).unwrap(), rec)
    }

    fn demo(tag: &str) -> (MobileApp, Arc<Recorder>) {
        app(&format!(r#"{{"data_dir":"{}","demo":true}}"#, temp(tag)))
    }

    #[test]
    fn the_demo_fills_the_replica_without_a_hub() {
        let (mut a, _) = demo("demo");
        assert!(a.in_demo() && !a.in_first_run());
        assert_eq!(a.shell().scene.rev, 1);
        // the shell's Hello goes out with the first wake; the demo answers on the main thread
        for _ in 0..3 {
            a.ui_pass_for_test();
            a.wake();
        }
        assert!(a.shell().state.replica.entities().count() > 0);
        assert!(a.next_wake_in_ms().is_some(), "the demo ticks");
    }

    #[test]
    fn without_credentials_the_first_run_shows_and_the_demo_button_switches() {
        let (mut a, rec) = app(&format!(r#"{{"data_dir":"{}"}}"#, temp("first")));
        assert!(a.in_first_run());
        a.ui_pass_for_test();
        a.run(Request::Demo);
        assert!(a.in_demo() && !a.in_first_run());
        for _ in 0..3 {
            a.ui_pass_for_test();
            a.wake();
        }
        assert_eq!(
            a.shell().scene.rev,
            1,
            "the demo house replaced the empty one"
        );
        a.run(Request::Scan);
        assert!(rec.calls().contains(&"scan:0".to_owned()));
    }

    #[test]
    fn a_touch_reaches_egui_and_asks_swift_for_a_frame() {
        let (mut a, rec) = demo("touch");
        a.host.size_px = (1170, 2532);
        a.host.scale = 3.0;
        a.shell.set_window((1170, 2532), 3.0);
        a.host.redraw_requested = false;
        let before = rec.count("redraw");
        a.touch(1, TouchPhase::Began, 100.0, 300.0);
        a.touch(1, TouchPhase::Ended, 100.0, 300.0);
        assert!(a.pending_events() >= 4);
        assert!(rec.count("redraw") > before);
    }

    #[test]
    fn background_stops_frames_and_foreground_brings_them_back() {
        let (mut a, rec) = demo("phase");
        a.set_phase(Phase::Background);
        a.host.request_redraw();
        assert!(!a.frame(), "no GPU work in the background");
        assert_eq!(
            a.next_wake_in_ms(),
            a.shell()
                .next_wake_ms()
                .map(|t| t.saturating_sub(a.now_ms()))
        );
        let before = rec.count("redraw");
        a.set_phase(Phase::Active);
        assert!(
            rec.count("redraw") > before,
            "coming back asks Swift for a frame"
        );
    }

    #[test]
    fn a_frame_refused_in_the_background_does_not_swallow_later_redraws() {
        let (mut a, rec) = demo("stuck");
        a.set_phase(Phase::Background);
        // a message arrives on the way out: the display link runs once more
        a.host.request_redraw();
        assert!(!a.frame());
        a.set_phase(Phase::Active);
        // Swift drew the resume frame; later input must still reach Swift
        a.host.redraw_requested = false;
        let before = rec.count("redraw");
        a.key(NativeKey::Backspace);
        assert!(rec.count("redraw") > before, "input after resume draws");
        // and a refused frame clears the flag so the next request goes out
        a.set_phase(Phase::Background);
        a.host.request_redraw();
        assert!(!a.frame());
        assert!(!a.host.redraw_requested);
    }

    #[test]
    fn a_cancelled_or_failed_room_scan_ends_the_import_cleanly() {
        let (mut a, _) = demo("roomscan");
        a.scanned(ScanKind::Room, &[]);
        assert!(
            a.host.import.is_none(),
            "an empty scan is a cancel, not an error"
        );
        a.scan_failed(ScanKind::Room, "RoomPlan needs more light");
        assert!(matches!(
            a.host.import.take(),
            Some(Err(e)) if e == "RoomPlan needs more light"
        ));
    }

    /// Owner decision E11 (2026-12-13): without LiDAR, Swift picks a RoomPlan export file
    /// and hands its bytes in as a room scan; the existing importer reads it.
    #[test]
    fn a_picked_roomplan_file_imports_like_a_scan() {
        let (mut a, _) = demo("roomfile");
        for json in [
            &include_bytes!("../../house/tests/fixtures/roomplan/single_room.json")[..],
            &include_bytes!("../../house/tests/fixtures/roomplan/structure_two_rooms.json")[..],
        ] {
            a.scanned(ScanKind::Room, json);
            let imported = a.host.import.take().expect("an import result");
            let import = imported.expect("the file imports");
            assert!(!import.house.floors.is_empty());
        }
        // a file that is not a RoomPlan export says so instead of doing nothing
        a.scanned(ScanKind::Room, b"{\"hello\": 1}");
        assert!(matches!(a.host.import.take(), Some(Err(_))));
    }

    #[test]
    fn deep_links_parse_and_bad_ones_are_ignored() {
        let (mut a, _) = demo("link");
        assert!(a.open_url("floorlight://open?room=kitchen").is_some());
        assert!(a.open_url("floorlight://open").is_none());
        assert!(a.open_url("floorlight://nope?room=x").is_none());
    }

    /// Review phase-13 M6: a link waits until the UI takes it (a cold start, a house
    /// that is still loading).
    #[test]
    fn a_deep_link_waits_for_the_ui() {
        let (mut a, _) = demo("pending");
        a.open_url("floorlight://open?room=kitchen");
        a.open_url("floorlight://open?room=bath");
        let l = a.take_deep_link().expect("the last link waits");
        assert_eq!(l.room.as_deref(), Some("bath"));
        assert!(a.take_deep_link().is_none());
    }

    #[test]
    fn a_second_start_keeps_what_runs() {
        let (mut a, _) = demo("twice");
        a.run(Request::Demo);
        assert!(a.in_demo(), "the running demo stays");
        assert!(a.start_link().is_err());
        assert!(a.in_demo());
    }

    #[test]
    fn a_bad_stored_hub_falls_back_to_the_first_run() {
        let (a, _) = app(&format!(
            r#"{{"data_dir":"{}","hub":{{"address":"x:y","token":"t","fingerprint":"00"}}}}"#,
            temp("badhub")
        ));
        assert!(a.in_first_run() && !a.linked());
    }
}
