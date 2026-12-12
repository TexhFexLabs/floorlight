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
use floorlight_link::hub_client::{self, HubLink, HubTarget, LinkConfig};
use floorlight_render::{GpuContext, GpuOptions, OrbitCamera, gpu::create_instance};
use floorlight_ui::I18n;
use floorlight_ui::app::settings::{ProcessInfo, ProcessRole};
use floorlight_ui::app::shell::{Insets, PointerPhase};
use floorlight_ui::app::state::{AppState, bounds_or_default, home_pose};
use floorlight_ui::app::{Host, Scene, Shell, UiState};
use floorlight_web::demo_core::{DEMO_HOUSE_RON, DemoCore};
use glam::Vec2;

use crate::config::{HubCredentials, StartConfig};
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

/// Results of worker threads.
enum Work {
    Probed(Result<[u8; 32], String>),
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
}

/// An empty house until the hub sends its own (rev 0 = not known yet).
fn empty_house() -> floorlight_house::House {
    floorlight_house::House {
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
        let creds = match cfg.hub.as_ref().map(crate::config::StoredHub::credentials) {
            Some(Ok(c)) => Some(c),
            Some(Err(e)) => {
                tracing::warn!(error = %e, "ignoring the stored hub");
                None
            }
            None => None,
        };
        let process = ProcessInfo {
            role: ProcessRole::Client,
            hub: creds.as_ref().map(|c| c.target.address()),
            system_language: cfg.language(),
            hostname: cfg.device_name.clone(),
            ..ProcessInfo::default()
        };
        let egui_ctx_probe = egui::Context::default();
        let mut host = MobileHost::new(platform.clone(), egui_ctx_probe, data_dir, process);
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
        let (house, rev) = if cfg.demo && creds.is_none() {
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
        };
        match creds {
            Some(c) => app.start_link(&c)?,
            None if cfg.demo => app.start_demo(),
            None => app.host.first_run = Some(FirstRun::new(&device_name(cfg))),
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

    /// Whether a hub link runs.
    pub fn linked(&self) -> bool {
        matches!(self.backend, Backend::Hub(_))
    }

    fn start_link(&mut self, c: &HubCredentials) -> Result<(), String> {
        let Backend::Waiting { server, io } =
            std::mem::replace(&mut self.backend, Backend::Switching)
        else {
            return Err("the hub link already runs".into());
        };
        let link = HubLink::spawn(
            LinkConfig {
                target: c.target.clone(),
                token: c.token.clone(),
                fingerprint: c.fingerprint,
            },
            server,
            io,
        )?;
        self.host.process.hub = Some(c.target.address());
        self.backend = Backend::Hub(link);
        self.host.first_run = None;
        self.sync_setup();
        Ok(())
    }

    fn start_demo(&mut self) {
        let Backend::Waiting { server, .. } =
            std::mem::replace(&mut self.backend, Backend::Switching)
        else {
            return;
        };
        let house = match floorlight_house::from_ron_str(DEMO_HOUSE_RON) {
            Ok(h) => h,
            Err(e) => {
                tracing::error!(error = %e, "the demo house does not load");
                return;
            }
        };
        let core = DemoCore::new(
            &house,
            floorlight_ui::ds::gallery::builtin_palettes(),
            self.host.unix_ms(),
        );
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
        let gpu = crate::surface::create(&instance, layer)
            .map_err(|e| e.to_string())
            .and_then(|surface| {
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
        if !self.lifecycle.may_draw() {
            return false;
        }
        self.host.redraw_requested = false;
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
        }
        if a.reconnect
            && let Backend::Hub(link) = &self.backend
        {
            link.reconnect_now();
        }
    }

    /// A deep link (ADR 0073). Parsed now; routing it is the UI's (lead wiring).
    pub fn open_url(&mut self, url: &str) -> Option<floorlight_core::deeplink::DeepLink> {
        match floorlight_core::deeplink::DeepLink::parse(url) {
            Ok(l) if !l.is_empty() => {
                tracing::info!(?l, "deep link");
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
            ScanKind::Room => {
                self.host.import = Some(
                    floorlight_house::import::import_bytes("scan.roomplan.json", payload)
                        .map_err(|e| e.to_string()),
                );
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
                    self.platform.save_hub(Some(&creds.to_json()));
                    if let Err(e) = self.start_link(&creds) {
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

    /// The shell, for tests.
    pub fn shell(&self) -> &Shell {
        &self.shell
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

fn device_name(cfg: &StartConfig) -> String {
    if cfg.device_name.trim().is_empty() {
        "iPhone".into()
    } else {
        cfg.device_name.trim().to_owned()
    }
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
        let (mut a, _) = demo("phase");
        a.set_phase(Phase::Background);
        a.host.request_redraw();
        assert!(!a.frame(), "no GPU work in the background");
        assert_eq!(
            a.next_wake_in_ms(),
            a.shell()
                .next_wake_ms()
                .map(|t| t.saturating_sub(a.now_ms()))
        );
        a.set_phase(Phase::Active);
        assert!(a.host.redraw_requested, "coming back draws");
    }

    #[test]
    fn deep_links_parse_and_bad_ones_are_ignored() {
        let (mut a, _) = demo("link");
        assert!(a.open_url("floorlight://open?room=kitchen").is_some());
        assert!(a.open_url("floorlight://open").is_none());
        assert!(a.open_url("floorlight://nope?room=x").is_none());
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
