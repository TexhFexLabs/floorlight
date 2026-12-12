//! The I/O thread: a tokio `current_thread` runtime that owns the Home Assistant socket,
//! the [`Core`] and the session [`Fanout`]. It serves the in-process UI (`standalone`,
//! `hub+app`) and, in the hub roles, the WebSocket clients of the hub server, which runs
//! on the same runtime and talks to this loop only through channels (plan D1).
//!
//! The UI never blocks on it: UI → I/O uses `try_send` plus an [`IoWake`]; I/O → UI uses
//! the client waker of the in-process pair (an `EventLoopProxy` in the shell).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use floorlight_core::{Core, HaEvents, ServerEnd, Upstream, Waker};
use floorlight_ha::tokio_transport::{self, HaSocket, Received, TlsConfig, TransportError};
use floorlight_ha::{HaClient, HaClientConfig, Input, Outputs, Token};
use floorlight_hub::fanout::{AdminRequest, Fanout, Lane, Routed, SessionId};
use floorlight_hub::registry::Registry;

use crate::hub_cli::unix_ms;
use floorlight_core::alerts::ALERT_TICK_MS;
use floorlight_core::sun::SUN_TICK_MS;
use floorlight_hub::server::{self, HubEvent, ServerConfig, WebSwitch};
use floorlight_protocol::{FieldKey, HubSettings, Notice, Role, SaveOutcome, ServerMsg, SourceId};

use crate::config::HubConfig;

use crate::house_host::HouseHost;
use tokio::sync::{Notify, mpsc};

/// The interval of the HA client's clock tick (pings, missed-pong detection).
const TICK: Duration = Duration::from_secs(1);

/// The id range of the announcement commands (P10.6.5): the hub numbers client commands
/// from 1 up, so the top of the range never meets them.
const ANNOUNCE_ID_TOP: u32 = u32::MAX - 1;
const ANNOUNCE_ID_BOTTOM: u32 = u32::MAX - 1_000_000;

/// The bound on one frame sent to Home Assistant; past it the socket counts as dead, so a
/// stalled HA never holds up the hub's events for longer (review M1).
const HA_SEND_TIMEOUT: Duration = Duration::from_secs(5);

/// A connect to Home Assistant running as its own task, so the loop keeps serving the
/// hub and the UI meanwhile (review M1).
type Connecting = tokio::task::JoinHandle<Result<HaSocket, TransportError>>;

/// A failed token renewal (HA unreachable) is tried again after this long.
const REFRESH_RETRY_MS: u64 = 30_000;

/// Results of the blocking login and refresh calls (P6.2.1).
enum AuthEvent {
    /// The renewal's [`RefreshState::seq`] and its result.
    Refreshed(
        u64,
        Result<floorlight_ha::login::Tokens, floorlight_ha::login::LoginError>,
    ),
    /// The login's sequence number and its step's result.
    Login(
        u64,
        Result<crate::ha_auth::LoginProgress, floorlight_ha::login::LoginError>,
    ),
}

/// A login in progress (phase 6 review I2): only its owner may continue or cancel it, it
/// ends with the owner's session, and an abandoned one expires after [`LOGIN_TIMEOUT_MS`].
struct LoginSlot {
    owner: SessionId,
    url: String,
    /// Tags the worker's results, so a cancelled login's late answer is dropped.
    seq: u64,
    started_ms: u64,
    /// While HA waits for the MFA code: the flow and the module's name.
    flow: Option<(crate::ha_auth::LoginSession, String)>,
}

/// An abandoned login frees the slot after this long.
const LOGIN_TIMEOUT_MS: u64 = 5 * 60_000;

/// The renewal of a login's access token.
struct RefreshState {
    refresh: Token,
    /// Tags the worker's result: a renewal of a replaced login is dropped (Q-APP-1).
    seq: u64,
    /// When the current access token was issued (the loop's monotonic ms).
    issued_ms: u64,
    /// 0: unknown (renew at once).
    expires_in_s: u64,
    inflight: bool,
    retry_at_ms: Option<u64>,
    /// Revoked: wait for a new login.
    dead: bool,
}

/// A finished camera fetch: the camera and its picture or the error.
type CameraFetched = (
    floorlight_protocol::EntityRef,
    Result<crate::camera::Snapshot, String>,
);

/// What the I/O thread connects to.
#[derive(Debug, Clone)]
pub struct IoConfig {
    /// `ws://…/api/websocket` or `wss://…/api/websocket`; empty: no Home Assistant (the
    /// thread still serves the house and the hub).
    pub ha_url: String,
    pub token: Token,
    /// Extra PEM CA certificates trusted for `wss://` (on top of the platform roots).
    pub ca_file: Option<PathBuf>,
    /// A login's refresh token (P6.2.1): `token` is then a short-lived access token that
    /// is renewed in the background.
    pub refresh: Option<Token>,
}

impl RefreshState {
    fn new(refresh: Token, seq: u64, issued_ms: u64, expires_in_s: u64) -> Self {
        Self {
            refresh,
            seq,
            issued_ms,
            expires_in_s,
            inflight: false,
            retry_at_ms: None,
            dead: false,
        }
    }
}

impl IoConfig {
    /// No Home Assistant configured.
    pub fn without_ha() -> Self {
        Self {
            ha_url: String::new(),
            token: Token::new(""),
            ca_file: None,
            refresh: None,
        }
    }
}

/// What runs next to the core besides Home Assistant.
#[derive(Default)]
pub struct IoParts {
    /// The in-process UI (`standalone`, `hub+app`).
    pub local: Option<ServerEnd>,
    /// The hub server (`hub`, `hub+app`).
    pub hub: Option<HubListen>,
    /// The house file this core host owns.
    pub house: Option<HouseHost>,
    /// The core host's settings files.
    pub settings: Option<HostFiles>,
    /// `--demo` (P8.0.2): the demo source stands in for Home Assistant.
    pub demo: Option<floorlight_sources::demo::DemoSource>,
}

/// `hub.toml` with its content, and `credentials.toml` (P3.1.5, P3.1.6).
pub struct HostFiles {
    pub hub_toml: PathBuf,
    pub hub: HubConfig,
    pub credentials: PathBuf,
}

/// The hub server the I/O thread runs next to the core (`hub`, `hub+app`).
pub struct HubListen {
    /// Bound by the caller, so the port is known before the thread starts.
    pub listener: std::net::TcpListener,
    /// The paired devices and pairing codes (`hub/devices.toml`).
    pub registry: Registry,
    /// The content of `hub/cli.secret` (see `floorlight hub pair`).
    pub cli_secret: String,
    /// TLS on the hub port; `None` serves plain HTTP only.
    pub tls: Option<floorlight_hub::server::HubCert>,
    /// `hub/lock`, held while the hub runs (`floorlight import` refuses meanwhile); `None`
    /// when the caller holds it already (`hub+app`, like `standalone`).
    pub lock: Option<std::fs::File>,
    /// The Home Assistant add-on's ingress listener (P8.13.2); `None` elsewhere.
    pub ingress: Option<IngressListen>,
}

/// The add-on's ingress port (ADR 0048).
pub struct IngressListen {
    pub listener: std::net::TcpListener,
    /// The only peer allowed (the Supervisor proxy).
    pub proxy: std::net::IpAddr,
    /// The `admin_users` add-on option.
    pub admin_users: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum IoError {
    #[error("cannot read the CA file {}: {msg}", path.display())]
    CaFile { path: PathBuf, msg: String },
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("cannot start the I/O runtime: {0}")]
    Runtime(String),
}

/// Wakes the I/O runtime: on a UI message (the server-side [`Waker`] of the in-process
/// pair) and on shutdown.
#[derive(Debug, Default)]
pub struct IoWake {
    notify: Notify,
    stop: AtomicBool,
    stop_notify: Notify,
}

impl IoWake {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub(crate) fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    /// Resolves on the next wake-up (a UI message).
    pub(crate) async fn notified(&self) {
        self.notify.notified().await;
    }

    /// Resolves once a stop is requested.
    pub(crate) async fn stopped(&self) {
        if !self.stopping() {
            self.stop_notify.notified().await;
        }
    }

    pub(crate) fn request_stop(&self) {
        self.stop.store(true, Ordering::Release);
        self.stop_notify.notify_one();
        self.notify.notify_one();
    }
}

impl Waker for IoWake {
    fn wake(&self) {
        self.notify.notify_one();
    }
}

/// A running I/O thread. Dropping it stops and joins the thread.
pub struct IoThread {
    handle: Option<JoinHandle<()>>,
    wake: Arc<IoWake>,
}

impl IoThread {
    /// Starts the thread for `standalone`. `wake` must be the server-side waker `server`
    /// was created with.
    pub fn spawn(cfg: IoConfig, server: ServerEnd, wake: Arc<IoWake>) -> Result<Self, IoError> {
        Self::spawn_with(
            cfg,
            IoParts {
                local: Some(server),
                ..IoParts::default()
            },
            wake,
        )
    }

    /// Starts the thread with its parts (UI lane, hub server, house).
    pub fn spawn_with(cfg: IoConfig, parts: IoParts, wake: Arc<IoWake>) -> Result<Self, IoError> {
        let ca = match &cfg.ca_file {
            None => None,
            Some(path) => Some(std::fs::read(path).map_err(|e| IoError::CaFile {
                path: path.clone(),
                msg: e.to_string(),
            })?),
        };
        let tls = tokio_transport::tls_config(ca.as_deref())?;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .map_err(|e| IoError::Runtime(e.to_string()))?;
        let w = wake.clone();
        let handle = std::thread::Builder::new()
            .name("floorlight-io".into())
            .spawn(move || {
                let IoParts {
                    local,
                    hub,
                    house,
                    settings,
                    demo,
                } = parts;
                let mut io = Io::new(cfg, tls, local, house, w);
                if demo.is_some() {
                    // the demo's engines speak like HA's do (the voice picker, 1.2.1)
                    io.tts_voices = floorlight_sources::demo::tts_voices();
                }
                io.demo = demo;
                io.ca_pem = ca;
                io.reset_artwork();
                let dash = settings
                    .as_ref()
                    .map(|s| s.hub.dashboards.clone())
                    .unwrap_or_default();
                io.settings = settings;
                io.open_profiles();
                io.fanout.set_dashboards(dash, &io.core);
                io.load_themes();
                io.rebind_history();
                rt.block_on(io.run(hub));
            })
            .map_err(|e| IoError::Runtime(e.to_string()))?;
        Ok(Self {
            handle: Some(handle),
            wake,
        })
    }

    /// Stops the runtime and waits for the thread.
    pub fn shutdown(mut self) {
        self.stop_and_join();
    }

    /// Blocks until the thread ends on its own (the headless `hub` role).
    pub fn join(mut self) {
        if let Some(h) = self.handle.take()
            && h.join().is_err()
        {
            tracing::error!("the I/O thread panicked");
        }
    }

    fn stop_and_join(&mut self) {
        self.wake.request_stop();
        if let Some(h) = self.handle.take()
            && h.join().is_err()
        {
            tracing::error!("the I/O thread panicked");
        }
    }
}

impl Drop for IoThread {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

struct Io {
    url: String,
    tls: TlsConfig,
    wake: Arc<IoWake>,
    start: Instant,
    ha: HaClient,
    core: Core,
    out: Outputs,
    msgs: Vec<ServerMsg>,
    fanout: Fanout,
    /// Started with an in-process UI: when it goes away, the thread ends.
    has_ui: bool,
    hub_rx: Option<mpsc::Receiver<HubEvent>>,
    registry: Option<Registry>,
    /// HA users' roles on the ingress port (the add-on, P8.13.2).
    ingress_roles: Option<floorlight_hub::roles::IngressRoles>,
    /// `hub/lock` while the hub runs.
    hub_lock: Option<std::fs::File>,
    house: Option<HouseHost>,
    settings: Option<HostFiles>,
    /// The `web` hub setting, shared with the server (review M4).
    web: WebSwitch,
    /// Kept to rebuild the HA client when the URL changes.
    token: Token,
    jitter_seed: u64,
    socket: Option<HaSocket>,
    /// The connect in progress, if any.
    connecting: Option<Connecting>,
    open_at_ms: Option<u64>,
    /// The UI end is gone; nothing left to serve.
    ui_gone: bool,
    /// The custom CA file's contents (artwork from the HA origin trusts it too).
    ca_pem: Option<Vec<u8>>,
    /// The 24 h history and its recorder backfill (P4.4.2).
    history: crate::history_host::HistoryHost,
    /// More HA instances and poll data sources from `hub.toml` (P7.8.2, P7.5).
    sources: crate::sources::Sources,
    /// Unix ms of the last sun computation (P5.2.1).
    last_sun_ms: u64,
    /// Media artwork (P4.2.1); fetches run in `spawn_blocking` and report through
    /// `art_tx` into the loop.
    artwork: crate::artwork::Artwork,
    art_tx: tokio::sync::mpsc::UnboundedSender<(u64, Result<crate::artwork::Rgba256, String>)>,
    art_rx: tokio::sync::mpsc::UnboundedReceiver<(u64, Result<crate::artwork::Rgba256, String>)>,
    /// Camera snapshots (1.3, protocol 6); fetches report through `cam_tx`.
    cameras: crate::camera::Cameras,
    cam_tx: tokio::sync::mpsc::UnboundedSender<CameraFetched>,
    cam_rx: tokio::sync::mpsc::UnboundedReceiver<CameraFetched>,
    /// Asset store answers (1.3): decoding and scaling run in `spawn_blocking`.
    asset_tx: tokio::sync::mpsc::UnboundedSender<(SessionId, ServerMsg)>,
    asset_rx: tokio::sync::mpsc::UnboundedReceiver<(SessionId, ServerMsg)>,
    /// The HA login flow and token refresh (P6.2.1): results of the blocking HTTP calls.
    auth_tx: tokio::sync::mpsc::UnboundedSender<AuthEvent>,
    auth_rx: tokio::sync::mpsc::UnboundedReceiver<AuthEvent>,
    refresh: Option<RefreshState>,
    /// The last [`RefreshState::seq`] handed out.
    refresh_seq: u64,
    login: Option<LoginSlot>,
    login_seq: u64,
    /// `--demo` (P8.0.2): answers in place of Home Assistant.
    demo: Option<floorlight_sources::demo::DemoSource>,
    /// The house or the dashboards changed: rebuild what the alert rules watch (P8.5.1).
    alerts_stale: bool,
    /// Entities changed (or the timer fired): re-evaluate the alerts before delivering.
    alerts_dirty: bool,
    /// Unix ms of the last timed alert evaluation.
    last_alert_ms: u64,
    /// Which alerts were announced (P10.6.5).
    announcer: floorlight_core::announce::Announcer,
    /// The core's registry fetch for speakers by HA area was asked for.
    registry_asked: bool,
    /// Home Assistant's TTS engines and their languages (1.2.1); asked after every
    /// snapshot, empty until HA answers.
    tts_voices: Vec<floorlight_protocol::TtsVoice>,
    /// Test announcements waiting for HA's answer, by command id (1.2.1).
    test_pending: Vec<(floorlight_protocol::CommandId, SessionId)>,
    /// HA's first full snapshot arrived: only then the alerts are real (before it, the
    /// alerts present at start would count as new).
    ha_ready: bool,
    /// Ids of the announcement commands; counted down from the top, far from the hub's.
    next_announce_id: u32,
}

impl Io {
    fn new(
        cfg: IoConfig,
        tls: TlsConfig,
        local: Option<ServerEnd>,
        house: Option<HouseHost>,
        wake: Arc<IoWake>,
    ) -> Self {
        let mut fanout = Fanout::new();
        if let Some(h) = &house {
            fanout.set_house(h.rev(), h.doc());
        }
        let has_ui = local.is_some();
        if let Some(end) = local {
            fanout.open(Role::Admin, Lane::Local(end));
        }
        let jitter_seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        let (art_tx, art_rx) = tokio::sync::mpsc::unbounded_channel();
        let (auth_tx, auth_rx) = tokio::sync::mpsc::unbounded_channel();
        let (cam_tx, cam_rx) = tokio::sync::mpsc::unbounded_channel();
        let (asset_tx, asset_rx) = tokio::sync::mpsc::unbounded_channel();
        let cameras = crate::camera::Cameras::new(&cfg.ha_url, cfg.token.clone(), None);
        let artwork = crate::artwork::Artwork::new(
            &cfg.ha_url,
            cfg.token.clone(),
            crate::artwork::ArtworkTrust::default(),
        );
        let mut history = crate::history_host::HistoryHost::new();
        if let Some(h) = &house {
            history.bind(crate::history_host::series_for(h.house(), &[]), 0, 0);
        }
        Self {
            history,
            sources: crate::sources::Sources::none(),
            last_sun_ms: 0,
            ca_pem: None,
            artwork,
            art_tx,
            art_rx,
            cameras,
            cam_tx,
            cam_rx,
            asset_tx,
            asset_rx,
            auth_tx,
            auth_rx,
            // due at once: the stored access token may have expired while we were off
            refresh: cfg.refresh.clone().map(|r| RefreshState::new(r, 0, 0, 0)),
            refresh_seq: 0,
            login: None,
            login_seq: 0,
            demo: None,
            alerts_stale: true,
            alerts_dirty: false,
            last_alert_ms: 0,
            announcer: floorlight_core::announce::Announcer::new(),
            registry_asked: false,
            tts_voices: Vec::new(),
            test_pending: Vec::new(),
            ha_ready: false,
            next_announce_id: ANNOUNCE_ID_TOP,
            url: cfg.ha_url,
            tls,
            wake,
            start: Instant::now(),
            ha: HaClient::new(HaClientConfig {
                token: cfg.token.clone(),
                source: SourceId(0),
                jitter_seed,
            }),
            token: cfg.token,
            jitter_seed,
            settings: None,
            web: WebSwitch::default(),
            core: Core::new(),
            out: Outputs::default(),
            msgs: Vec::new(),
            fanout,
            has_ui,
            hub_rx: None,
            registry: None,
            ingress_roles: None,
            hub_lock: None,
            house,
            socket: None,
            connecting: None,
            open_at_ms: None,
            ui_gone: false,
        }
    }

    /// A new artwork service for the current HA URL, token and CA (cache dropped); the
    /// camera service follows it.
    fn reset_artwork(&mut self) {
        self.cameras =
            crate::camera::Cameras::new(&self.url, self.token.clone(), self.ca_pem.as_deref());
        self.artwork = crate::artwork::Artwork::new(
            &self.url,
            self.token.clone(),
            crate::artwork::ArtworkTrust {
                ha_ca_pem: self.ca_pem.clone(),
                absolute_ca_pem: None,
            },
        );
    }

    /// Binds the history store to dashboard tile entities first, then the house's
    /// climate and station entities (P4.4.2, P4.4.3).
    fn rebind_history(&mut self) {
        // the house or the dashboards changed: so did what the alerts watch (P8.5.1)
        self.alerts_stale = true;
        let first = self
            .fanout
            .dashboards()
            .map(floorlight_protocol::dash::Dashboards::entities)
            .unwrap_or_default();
        let series = match &self.house {
            Some(h) => crate::history_host::series_for(h.house(), &first),
            None => first
                .into_iter()
                .take(floorlight_core::history::MAX_SERIES)
                .collect(),
        };
        let now_ms = self.now_ms();
        self.history.bind(series, now_ms, unix_s());
    }

    /// Saves server dashboards to `hub.toml`, broadcasts them and re-binds the history
    /// (P4.4.3).
    fn set_dashboards(&mut self, d: floorlight_protocol::dash::Dashboards) {
        if let Some(HostFiles {
            hub_toml: path,
            hub: cfg,
            ..
        }) = self.settings.as_mut()
        {
            cfg.dashboards = d.clone();
            if let Err(e) = cfg.save(path) {
                tracing::error!(error = %e, "cannot save hub.toml");
            }
        }
        self.fanout.set_dashboards(d, &self.core);
        self.rebind_history();
    }

    /// Loads the built-in and user themes (`<config>/themes/*.toml` next to `hub.toml`)
    /// and sends the spec for the current hub settings to every session (P5.3.1). A
    /// broken theme only logs a warning.
    /// The access token is due: renew it off the loop (P6.2.1).
    /// Asks HA for its user list when the ingress roles are stale (P8.13.2); only while
    /// connected, so a start before HA is up does not count as a refusal.
    fn ingress_tick(&mut self, now_ms: u64) {
        if self.ha.is_connected()
            && let Some(r) = self.ingress_roles.as_mut()
            && r.take_due(now_ms)
        {
            self.ha.handle(Input::AuthList { now_ms }, &mut self.out);
        }
    }

    fn refresh_tick(&mut self, now_ms: u64) {
        let Some(r) = self.refresh.as_mut() else {
            return;
        };
        if r.inflight || r.dead || self.url.is_empty() {
            return;
        }
        if r.retry_at_ms.is_some_and(|t| now_ms < t) {
            return;
        }
        if r.retry_at_ms.is_none()
            && r.expires_in_s > 0
            && !floorlight_ha::login::refresh_due(r.issued_ms, r.expires_in_s, now_ms)
        {
            return;
        }
        let Some(base) = crate::artwork::http_base(&self.url) else {
            return;
        };
        r.inflight = true;
        let (token, seq) = (r.refresh.clone(), r.seq);
        let (tx, ca) = (self.auth_tx.clone(), self.ca_pem.clone());
        tokio::task::spawn_blocking(move || {
            let agent = crate::ha_auth::agent(ca.as_deref());
            let _ = tx.send(AuthEvent::Refreshed(
                seq,
                crate::ha_auth::refresh(&agent, &base, &token),
            ));
        });
    }

    /// Replaces the login's renewal state; a renewal still running for the old one is
    /// dropped when it answers.
    fn set_refresh(&mut self, refresh: Option<Token>, issued_ms: u64, expires_in_s: u64) {
        self.refresh_seq += 1;
        let seq = self.refresh_seq;
        self.refresh = refresh.map(|r| RefreshState::new(r, seq, issued_ms, expires_in_s));
    }

    fn start_login(&mut self, s: SessionId, url: &str, user: &str, password: String) {
        let fail = |io: &mut Self, code: &str| {
            let msg = ServerMsg::HaLoginState(floorlight_protocol::HaLoginState::Failed {
                code: code.into(),
            });
            io.fanout.send_to(s, msg, &io.core);
        };
        if !self.secrets_allowed(s) {
            return fail(self, "insecure-transport");
        }
        let now_ms = self.now_ms();
        if self
            .login
            .as_ref()
            .is_some_and(|l| now_ms.saturating_sub(l.started_ms) >= LOGIN_TIMEOUT_MS)
        {
            tracing::info!("an abandoned HA login expired");
            self.login = None;
        }
        if self.login.is_some() {
            return fail(self, "busy");
        }
        let url = url.trim().to_owned();
        let Some(base) = crate::args::validate_ha_url(&url)
            .ok()
            .and_then(|()| crate::artwork::http_base(&url))
        else {
            return fail(self, "invalid-url");
        };
        self.login_seq += 1;
        let seq = self.login_seq;
        self.login = Some(LoginSlot {
            owner: s,
            url,
            seq,
            started_ms: now_ms,
            flow: None,
        });
        let (tx, ca, user) = (self.auth_tx.clone(), self.ca_pem.clone(), user.to_owned());
        tokio::task::spawn_blocking(move || {
            let agent = crate::ha_auth::agent(ca.as_deref());
            let r = crate::ha_auth::login(&agent, &base, &user, &password);
            let _ = tx.send(AuthEvent::Login(seq, r));
        });
    }

    fn login_mfa(&mut self, s: SessionId, code: String) {
        // only the session that started the login continues it (review I2)
        let flow = self
            .login
            .as_ref()
            .filter(|l| l.owner == s)
            .and_then(|l| l.flow.clone());
        let Some((flow, _)) = flow else {
            let msg = ServerMsg::HaLoginState(floorlight_protocol::HaLoginState::Failed {
                code: "no-login".into(),
            });
            return self.fanout.send_to(s, msg, &self.core);
        };
        let Some(seq) = self.login.as_ref().map(|l| l.seq) else {
            return;
        };
        let (tx, ca) = (self.auth_tx.clone(), self.ca_pem.clone());
        tokio::task::spawn_blocking(move || {
            let agent = crate::ha_auth::agent(ca.as_deref());
            let _ = tx.send(AuthEvent::Login(
                seq,
                crate::ha_auth::mfa(&agent, flow, &code),
            ));
        });
    }

    /// Ends the login `s` started (a cancel, or its session closed).
    fn end_login_of(&mut self, s: SessionId) {
        if self.login.as_ref().is_some_and(|l| l.owner == s) {
            self.login = None;
        }
    }

    fn on_auth(&mut self, ev: AuthEvent) {
        use floorlight_ha::login::LoginError;
        use floorlight_protocol::HaLoginState;
        let now_ms = self.now_ms();
        match ev {
            AuthEvent::Refreshed(seq, r) => {
                // a renewal of a login that was replaced meanwhile (Q-APP-1)
                let Some(st) = self.refresh.as_mut().filter(|st| st.seq == seq) else {
                    return;
                };
                st.inflight = false;
                match r {
                    Ok(t) => {
                        st.issued_ms = now_ms;
                        st.expires_in_s = t.expires_in_s;
                        st.retry_at_ms = None;
                        tracing::info!(expires_in_s = t.expires_in_s, "HA access token renewed");
                        self.token = t.access.clone();
                        self.ha.set_token(t.access.clone());
                        if let Some(f) = &self.settings
                            && let Some(rt) = &self.refresh
                            && let Err(e) = crate::credentials::save_ha_login(
                                &f.credentials,
                                t.access.expose(),
                                rt.refresh.expose(),
                            )
                        {
                            tracing::warn!(error = %e, "cannot store the renewed HA token");
                        }
                        self.reset_artwork();
                        // a stale token was refused at start: connect with the new one
                        if self.core.connection()
                            == floorlight_protocol::ConnectionState::AuthFailed
                        {
                            let url = self.url.clone();
                            self.restart_ha(url);
                        }
                    }
                    Err(LoginError::InvalidAuth) => {
                        st.dead = true;
                        tracing::error!(
                            "the HA refresh token was revoked; sign in again in the settings"
                        );
                        let msg = ServerMsg::HaLoginState(HaLoginState::Failed {
                            code: "expired".into(),
                        });
                        self.fanout.broadcast(msg, &self.core);
                        self.ha_auth_lost();
                    }
                    Err(e) => {
                        tracing::warn!(error = ?e, "cannot renew the HA token; retrying");
                        st.retry_at_ms = Some(now_ms + REFRESH_RETRY_MS);
                    }
                }
            }
            AuthEvent::Login(seq, r) => {
                // a cancelled or replaced login's late answer
                if self.login.as_ref().is_none_or(|l| l.seq != seq) {
                    return;
                }
                let Some(mut slot) = self.login.take() else {
                    return;
                };
                let (s, url) = (slot.owner, slot.url.clone());
                let reply = match r {
                    Ok(crate::ha_auth::LoginProgress::NeedMfa { session, module }) => {
                        slot.flow = Some((session, module.clone()));
                        self.login = Some(slot);
                        HaLoginState::NeedMfa {
                            module: module.into(),
                        }
                    }
                    // a wrong code: HA keeps the flow open for another try (review I2)
                    Err(floorlight_ha::login::LoginError::InvalidCode) if slot.flow.is_some() => {
                        let module = slot.flow.as_ref().map(|f| f.1.clone()).unwrap_or_default();
                        self.login = Some(slot);
                        self.fanout.send_to(
                            s,
                            ServerMsg::HaLoginState(HaLoginState::Failed {
                                code: "invalid-code".into(),
                            }),
                            &self.core,
                        );
                        HaLoginState::NeedMfa {
                            module: module.into(),
                        }
                    }
                    Ok(crate::ha_auth::LoginProgress::Done(t)) => {
                        match self.store_login(&url, &t) {
                            Ok(()) => {
                                self.token = t.access.clone();
                                self.set_refresh(t.refresh.clone(), now_ms, t.expires_in_s);
                                self.restart_ha(url);
                                HaLoginState::Done
                            }
                            Err(e) => {
                                tracing::error!(error = %e, "cannot store the HA login");
                                HaLoginState::Failed {
                                    code: "write-failed".into(),
                                }
                            }
                        }
                    }
                    Err(e) => HaLoginState::Failed {
                        code: e.code().into(),
                    },
                };
                self.fanout
                    .send_to(s, ServerMsg::HaLoginState(reply), &self.core);
            }
        }
    }

    /// Writes the login's tokens (0600) and the HA URL (`hub.toml`).
    fn store_login(&mut self, url: &str, t: &floorlight_ha::login::Tokens) -> Result<(), String> {
        let files = self.settings.as_mut().ok_or("no config directory")?;
        let refresh = t.refresh.as_ref().ok_or("HA sent no refresh token")?;
        crate::credentials::save_ha_login(&files.credentials, t.access.expose(), refresh.expose())
            .map_err(|e| e.to_string())?;
        files.hub.ha_url = Some(url.into());
        files.hub.save(&files.hub_toml).map_err(|e| e.to_string())
    }

    /// Restores a house backup (P6.1.3); every session gets the restored house.
    fn restore_backup(&mut self, s: SessionId, name: &str) {
        let Some(h) = self.house.as_mut() else {
            return;
        };
        match h.restore(name) {
            Ok(rev) => {
                let doc = h.doc().to_owned();
                self.fanout.house_replaced(rev, &doc, &self.core);
                self.rebind_history();
            }
            Err(e) => {
                tracing::warn!(error = %e, "restore refused");
                let n = floorlight_protocol::Notice::new("backup-restore-failed");
                self.fanout
                    .send_to(s, ServerMsg::RestoreFailed(n), &self.core);
            }
        }
        let list = self
            .house
            .as_ref()
            .map(HouseHost::backups)
            .unwrap_or_default();
        self.fanout.send_to(s, ServerMsg::Backups(list), &self.core);
    }

    /// The houses folder of this core host: `houses_dir` in `hub.toml`, else
    /// `<config>/houses` (like `main.rs` and the bundles).
    fn houses_dir(&self) -> Option<PathBuf> {
        let f = self.settings.as_ref()?;
        Some(
            f.hub
                .houses_dir
                .clone()
                .unwrap_or_else(|| f.hub_toml.parent().unwrap_or(&f.hub_toml).join("houses")),
        )
    }

    /// Serves the house `stem` of the houses folder (P7.6.3): it is opened like at start
    /// (migration with a backup), becomes a new revision for every session and is stored
    /// in `hub.toml`. An unknown stem or a broken file leaves the served house as it is.
    fn select_house(&mut self, s: SessionId, stem: &str) {
        let refuse = |this: &mut Self, key: &str| {
            let n = Notice::new(key).arg("name", stem);
            this.fanout
                .send_to(s, ServerMsg::HouseRefused(n), &this.core);
        };
        let Some(dir) = self.houses_dir() else {
            return refuse(self, "house-unknown");
        };
        // only a listed stem: never a path, so nothing outside the folder is opened
        if !crate::house_host::house_stems(&dir)
            .iter()
            .any(|h| &**h == stem)
        {
            tracing::warn!(stem, "house switch refused: no such house");
            return refuse(self, "house-unknown");
        }
        let Some(old) = self.house.as_mut() else {
            return refuse(self, "house-switch-failed");
        };
        let path = dir.join(format!("{stem}.ron"));
        if old.path() == path {
            return self.hub_settings(s, None);
        }
        // a starter house or an import lives only in memory until its first save: write
        // it first, so switching away loses nothing
        if !old.on_disk() {
            let doc = old.doc().to_owned();
            if let SaveOutcome::Failed { message } | SaveOutcome::Invalid { message } =
                old.save(old.rev(), &doc)
            {
                tracing::error!(%message, "cannot store the current house before a switch");
                return refuse(self, "house-switch-failed");
            }
        }
        let mut new = match HouseHost::open(&path, old.backups_dir()) {
            Ok(h) => h,
            Err(e) => {
                tracing::warn!(error = %e, "house switch refused");
                return refuse(self, "house-switch-failed");
            }
        };
        new.bump_above(old.rev());
        let (rev, doc) = (new.rev(), new.doc().to_owned());
        tracing::info!(path = %path.display(), rev, "serving another house");
        self.house = Some(new);
        self.sync_house_stem();
        self.fanout.house_replaced(rev, &doc, &self.core);
        self.rebind_history();
        if let Some(f) = self.settings.as_mut() {
            f.hub.house = Some(path);
            if let Err(e) = f.hub.save(&f.hub_toml) {
                tracing::error!(error = %e, "cannot save hub.toml");
            }
        }
        self.hub_settings(s, None);
    }

    /// The files a bundle reads and writes on this core host (P6.1.2).
    fn bundle_paths(&self) -> Option<(PathBuf, PathBuf, PathBuf, PathBuf, PathBuf)> {
        let f = self.settings.as_ref()?;
        let config = f.hub_toml.parent()?.to_path_buf();
        let houses = f
            .hub
            .houses_dir
            .clone()
            .unwrap_or_else(|| config.join("houses"));
        Some((
            houses,
            config.clone(),
            config.join("hub"),
            f.credentials.clone(),
            f.hub_toml.clone(),
        ))
    }

    /// Secrets go over this session only when its transport may carry them.
    fn secrets_allowed(&self, s: SessionId) -> bool {
        self.fanout
            .transport(s)
            .is_some_and(|t| t.credentials_allowed())
    }

    fn export_bundle(&mut self, s: SessionId, with_secrets: bool) {
        let with_secrets = with_secrets && self.secrets_allowed(s);
        let unix_s = unix_ms() / 1000;
        let reply = match self.bundle_paths() {
            Some((h, c, d, cr, ht)) => {
                let to = crate::import::ImportTargets {
                    houses_dir: &h,
                    config_dir: &c,
                    hub_dir: &d,
                    credentials: &cr,
                    hub_toml: &ht,
                };
                match crate::bundle::export(&to, with_secrets, unix_s) {
                    Ok(bytes) => ServerMsg::Bundle {
                        name: format!(
                            "floorlight-{}.floorlight",
                            &crate::bundle::rfc3339(unix_s)[..10]
                        )
                        .into(),
                        bytes,
                    },
                    Err(e) => {
                        tracing::warn!(error = %e, "bundle export failed");
                        ServerMsg::BundleApplied {
                            ok: false,
                            notes: vec![Notice::new("bundle-error-export")],
                        }
                    }
                }
            }
            None => ServerMsg::BundleApplied {
                ok: false,
                notes: vec![Notice::new("bundle-error-no-config")],
            },
        };
        self.fanout.send_to(s, reply, &self.core);
    }

    fn import_bundle(&mut self, s: SessionId, bytes: &[u8], with_secrets: bool, apply: bool) {
        let secrets_ok = self.secrets_allowed(s);
        let reply = match (crate::bundle::read(bytes), self.bundle_paths()) {
            (Err(e), _) => {
                tracing::info!(error = %e, "bundle refused");
                ServerMsg::BundleApplied {
                    ok: false,
                    notes: vec![e.notice()],
                }
            }
            (Ok(_), None) => ServerMsg::BundleApplied {
                ok: false,
                notes: vec![Notice::new("bundle-error-no-config")],
            },
            (Ok(b), Some((h, c, d, cr, ht))) => {
                let to = crate::import::ImportTargets {
                    houses_dir: &h,
                    config_dir: &c,
                    hub_dir: &d,
                    credentials: &cr,
                    hub_toml: &ht,
                };
                if !apply {
                    ServerMsg::BundlePreview(crate::bundle::diff(&b, &to))
                } else {
                    let mut notes = Vec::new();
                    if with_secrets && !secrets_ok {
                        notes.push(Notice::new("bundle-note-credentials-insecure"));
                    }
                    match crate::bundle::apply(
                        &b,
                        with_secrets && secrets_ok,
                        &to,
                        unix_ms() / 1000,
                    ) {
                        Ok(n) => {
                            notes.extend(n);
                            self.load_themes();
                            if self.reload_after_bundle() {
                                self.sync_profile_defaults();
                                notes.push(Notice::new("bundle-note-reloaded"));
                            }
                            notes.push(Notice::new("bundle-note-restart"));
                            ServerMsg::BundleApplied { ok: true, notes }
                        }
                        Err(e) => {
                            notes.push(e);
                            ServerMsg::BundleApplied { ok: false, notes }
                        }
                    }
                }
            }
        };
        self.fanout.send_to(s, reply, &self.core);
    }

    /// After a bundle was applied (phase 6 review I3): the imported `hub.toml` and
    /// credentials replace the ones in memory, and Home Assistant reconnects with them, so
    /// a later settings save or token refresh cannot write the old ones back. Settings
    /// read only at start (port, TLS, folders) still need the restart. Returns whether it
    /// reloaded.
    fn reload_after_bundle(&mut self) -> bool {
        let Some(files) = self.settings.as_mut() else {
            return false;
        };
        match crate::config::HubConfig::load(&files.hub_toml) {
            Ok(hub) => files.hub = hub,
            Err(e) => {
                tracing::warn!(error = %e, "cannot reload the imported hub.toml");
                return false;
            }
        }
        let url = files.hub.ha_url.clone().unwrap_or_default();
        match crate::credentials::load_credentials(&files.credentials) {
            Ok(c) => {
                self.token = c.ha_token;
                self.set_refresh(c.ha_refresh, 0, 0);
            }
            Err(e) => tracing::info!(error = %e, "no credentials after the bundle import"),
        }
        // a running login belongs to the old setup
        self.login = None;
        self.restart_ha(url);
        // imported [[sources]] take effect now (review M6)
        self.start_sources();
        // and the imported [alerts] thresholds (P8.5.1)
        self.alerts_stale = true;
        true
    }

    /// A theme file from the settings (P6.1.1): stored next to `hub.toml`, then every
    /// session gets the new theme list.
    fn import_theme(&mut self, s: SessionId, text: &str) {
        let dir = self
            .settings
            .as_ref()
            .and_then(|f| f.hub_toml.parent())
            .map(|d| d.join("themes"));
        let result = match dir {
            Some(d) => crate::themes::import_theme(&d, text),
            None => Err(crate::themes::ThemeImportError::NoConfig),
        };
        let reply = match result {
            Ok(path) => {
                tracing::info!(path = %path.display(), "theme imported");
                self.load_themes();
                ServerMsg::ThemeImported {
                    ok: true,
                    error: None,
                }
            }
            Err(e) => {
                tracing::warn!(error = ?e, "theme import refused");
                ServerMsg::ThemeImported {
                    ok: false,
                    error: Some(e.notice()),
                }
            }
        };
        self.fanout.send_to(s, reply, &self.core);
    }

    fn load_themes(&mut self) {
        let dir = self
            .settings
            .as_ref()
            .and_then(|f| f.hub_toml.parent())
            .map(|d| d.join("themes"));
        // ADR 0041: the removed Blueprint themes become Blueprint Nacht and Papier, saved
        // once so the log line does not repeat
        if let Some(files) = self.settings.as_mut() {
            let mut changed = false;
            for name in files
                .hub
                .device_defaults
                .iter_mut()
                .filter(|(k, _)| {
                    [FieldKey::ThemeDark, FieldKey::ThemeLight]
                        .iter()
                        .any(|f| f.as_str() == k.as_str())
                })
                .map(|(_, v)| v)
            {
                let new = crate::themes::migrate_theme_name(name);
                if new != name.as_str() {
                    tracing::info!(old = %name, new, "theme renamed in phase 8; setting migrated");
                    *name = new.to_owned();
                    changed = true;
                }
            }
            if changed && let Err(e) = files.hub.save(&files.hub_toml) {
                tracing::error!(error = %e, "cannot save hub.toml");
            }
        }
        let (lib, mut warnings) = crate::themes::ThemeLibrary::load(dir.as_deref());
        let settings = self
            .settings
            .as_ref()
            .map_or_else(HubConfig::default, |f| f.hub.clone())
            .settings(false, false);
        let (spec, w) = lib.spec(&settings);
        warnings.extend(w);
        for w in warnings {
            tracing::warn!(theme = %w, "theme");
        }
        self.fanout.set_theme(spec, &self.core);
        // the quick access list rides along: it changes with the hub settings (P8.11.2)
        let quick = self
            .settings
            .as_ref()
            .map(|f| f.hub.quick.refs())
            .unwrap_or_default();
        self.fanout.set_quick(quick, &self.core);
    }

    /// Rebuilds the alert bindings when the house or the dashboards changed, otherwise
    /// re-evaluates after entity changes or every [`ALERT_TICK_MS`]; the core appends
    /// `Alerts` only when the list changed (P8.5.1, ADR 0043).
    fn update_alerts(&mut self) {
        let now = unix_ms();
        if now.saturating_sub(self.last_alert_ms) >= ALERT_TICK_MS {
            self.last_alert_ms = now;
            self.alerts_dirty = true;
        }
        if std::mem::take(&mut self.alerts_stale) {
            self.alerts_dirty = false;
            let cfg = self
                .settings
                .as_ref()
                .map(|f| f.hub.alerts)
                .unwrap_or_default();
            let b = crate::alerts_host::alert_bindings(
                self.house.as_ref().map(HouseHost::house),
                self.fanout.dashboards(),
            );
            self.core
                .configure_alerts(cfg.to_core(), b, now, &mut self.msgs);
        } else if std::mem::take(&mut self.alerts_dirty) {
            self.core.evaluate_alerts(now, &mut self.msgs);
        }
        self.announce(now);
    }

    /// Announces new alerts on the speakers of the devices that want them (P10.6.5).
    /// Every stored device counts, online or not: the alert concerns the house.
    fn announce(&mut self, unix_ms: u64) {
        // every evaluation, so the announcer knows when an alert ended (review M5)
        let new = self.announcer.note(self.core.alerts(), unix_ms);
        if !self.ha_ready || self.demo.is_some() || !new {
            return;
        }
        let views = self.fanout.device_views();
        if self.core.registry().is_none()
            && !self.registry_asked
            && views.iter().any(crate::announce_host::wants_auto)
        {
            // speakers by HA area need the registry; the first list only primes, so it is
            // there before the first announcement
            self.registry_asked = true;
            let now_ms = self.now_ms();
            self.ha.handle(
                Input::ListRegistry {
                    req: floorlight_core::core::INTERNAL_LIST_REQ,
                    now_ms,
                },
                &mut self.out,
            );
        }
        let house = self.house.as_ref().map(HouseHost::house);
        let lang = crate::announce_host::hub_language();
        let configured = self
            .settings
            .as_ref()
            .and_then(|f| f.hub.tts_engine.as_deref());
        let engine = crate::announce_host::engine(configured, self.core.entities().map(|(e, _)| e))
            .map(str::to_owned);
        let voice = self.voice(engine.as_deref());
        let listeners: Vec<_> = views
            .iter()
            .filter_map(|v| {
                crate::announce_host::listener(v, house, self.core.registry(), lang, voice)
            })
            .collect();
        if engine.is_none() && !listeners.is_empty() {
            tracing::info!("no TTS engine in Home Assistant; alerts are not announced");
        }
        let minute =
            (crate::local_time::day_ms(unix_ms, crate::local_time::offset_s()) / 60_000) as u16;
        let (de, en) = (
            floorlight_ui::I18n::new("de"),
            floorlight_ui::I18n::new("en"),
        );
        let core = &self.core;
        let cmds = self.announcer.on_alerts(
            core.alerts(),
            &listeners,
            minute,
            unix_ms,
            engine.as_deref(),
            &mut |a, l| {
                let i18n = if l == "de" { &de } else { &en };
                crate::announce_host::speech(a, core.entity(&a.entity), i18n, unix_ms)
            },
        );
        for cmd in cmds {
            tracing::info!(target = %cmd.target().id.as_str(), "announcing an alert");
            self.send_announcement(cmd);
        }
    }

    /// The hub's voice settings for `engine` (1.2.1): the set language and the languages
    /// HA says the engine speaks.
    fn voice(&self, engine: Option<&str>) -> crate::announce_host::Voice<'_> {
        crate::announce_host::Voice {
            language: self
                .settings
                .as_ref()
                .and_then(|f| f.hub.tts_language.as_deref()),
            supported: engine.and_then(|e| {
                self.tts_voices
                    .iter()
                    .find(|v| &*v.engine == e)
                    .map(|v| v.languages.as_slice())
            }),
        }
    }

    /// Sends one announcement command to HA (the demo has no speakers); its id, if sent.
    fn send_announcement(
        &mut self,
        cmd: floorlight_protocol::Command,
    ) -> Option<floorlight_protocol::CommandId> {
        if self.demo.is_some() {
            return None;
        }
        let id = floorlight_protocol::CommandId(self.next_announce_id);
        self.next_announce_id = self
            .next_announce_id
            .checked_sub(1)
            .filter(|&n| n > ANNOUNCE_ID_BOTTOM)
            .unwrap_or(ANNOUNCE_ID_TOP);
        let now_ms = self.now_ms();
        self.ha.handle(
            Input::Command {
                id,
                cmd: &cmd,
                now_ms,
            },
            &mut self.out,
        );
        Some(id)
    }

    /// A test announcement on the speaker of the device that asked (P10.6.5); its mode
    /// does not matter, so the speaker can be tried before turning announcements on.
    fn test_announce(&mut self, session: SessionId, view: &floorlight_protocol::ProfileView) {
        let house = self.house.as_ref().map(HouseHost::house);
        let speaker = crate::announce_host::speaker(view, house, self.core.registry());
        let configured = self
            .settings
            .as_ref()
            .and_then(|f| f.hub.tts_engine.as_deref());
        let engine = crate::announce_host::engine(configured, self.core.entities().map(|(e, _)| e))
            .map(str::to_owned);
        let (Some(speaker), Some(engine)) = (speaker, engine) else {
            tracing::info!("test announcement: no speaker or no TTS engine");
            self.fanout.send_to(
                session,
                ServerMsg::Refused {
                    what: "test-announce-no-speaker".into(),
                },
                &self.core,
            );
            return;
        };
        let device = match view.current(floorlight_protocol::FieldKey::Language).0 {
            Some("de") => "de",
            Some("en") => "en",
            _ => crate::announce_host::hub_language(),
        };
        let (lang, code) = self.voice(Some(&engine)).resolve(device);
        let text = floorlight_ui::I18n::new(&lang)
            .t("announce-test")
            .into_owned();
        let cmd = floorlight_core::announce::play_media(&speaker, &engine, &text, code.as_deref());
        tracing::info!(target = %speaker.id.as_str(), language = ?code, "test announcement");
        match self.send_announcement(cmd) {
            Some(id) => {
                // one answer per session is enough; a quick second press replaces the first
                self.test_pending.retain(|(_, s)| *s != session);
                self.test_pending.push((id, session));
            }
            None => self.fanout.send_to(
                session,
                ServerMsg::TestAnnounceResult { error: None },
                &self.core,
            ),
        }
    }

    /// HA's answers to announcements (1.2.1): a test's goes back to the device that
    /// asked; a failed alert announcement is logged (it used to fail silently).
    fn announcement_results(&mut self) {
        for (id, outcome) in &self.out.results {
            if id.0 <= ANNOUNCE_ID_BOTTOM {
                continue;
            }
            let error = match outcome {
                floorlight_protocol::CommandOutcome::Ok => None,
                floorlight_protocol::CommandOutcome::Err { code, message } => {
                    tracing::warn!(%code, %message, "Home Assistant did not play an announcement");
                    Some(if message.is_empty() {
                        code.clone()
                    } else {
                        message.clone()
                    })
                }
            };
            if let Some(i) = self.test_pending.iter().position(|(t, _)| t == id) {
                let (_, session) = self.test_pending.swap_remove(i);
                self.fanout
                    .send_to(session, ServerMsg::TestAnnounceResult { error }, &self.core);
            }
        }
    }

    /// Recomputes the sun every [`SUN_TICK_MS`]; the core sends it only when it moved
    /// ≥ 1° or day/night flipped, so the clients draw nothing on most ticks (P5.2.1).
    fn sun_tick(&mut self, unix_ms: u64) {
        if sun_due(self.last_sun_ms, unix_ms) {
            self.last_sun_ms = unix_ms;
            self.core.tick(unix_ms, &mut self.msgs);
        }
    }

    /// Sends the next recorder batch, if one may go now (P4.4.2).
    fn request_history(&mut self, now_ms: u64) {
        if let Some((req, entities, start, end)) = self.history.next_request(now_ms) {
            if let Some(demo) = &self.demo {
                let rows = demo.backfill(&entities, start, end);
                self.history.on_result(req, Ok(rows));
                return;
            }
            self.ha.handle(
                Input::History {
                    req,
                    entities: &entities,
                    start_unix_s: start,
                    end_unix_s: end,
                    now_ms,
                },
                &mut self.out,
            );
        }
    }

    /// Starts the queued artwork fetches off the loop.
    fn spawn_artwork(&mut self) {
        for job in self.artwork.take_jobs() {
            let tx = self.art_tx.clone();
            tokio::task::spawn_blocking(move || {
                let result = crate::artwork::fetch(&job);
                // the loop is gone: nobody waits for the image any more
                let _ = tx.send((job.key, result));
            });
        }
    }

    /// Starts the queued camera fetches off the loop (1.3).
    fn spawn_cameras(&mut self) {
        for job in self.cameras.take_jobs() {
            let tx = self.cam_tx.clone();
            tokio::task::spawn_blocking(move || {
                let unix_ms = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0));
                let result = crate::camera::fetch(&job, unix_ms);
                // the loop is gone: nobody waits for the picture any more
                let _ = tx.send((job.entity, result));
            });
        }
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    async fn run(mut self, hub: Option<HubListen>) {
        if let Some(hub) = hub {
            let (handle, rx) = server::channel();
            self.hub_rx = Some(rx);
            // held until the I/O thread ends
            self.hub_lock = hub.lock;
            let mut registry = hub.registry;
            registry.set_fingerprint(hub.tls.as_ref().map(|c| c.fingerprint()));
            self.registry = Some(registry);
            let web_on = self
                .settings
                .as_ref()
                .is_none_or(|f| f.hub.web.unwrap_or(true));
            self.web.set(web_on);
            let cfg = ServerConfig {
                listener: hub.listener,
                cli_secret: hub.cli_secret,
                tls: hub.tls,
                web: self.web.clone(),
            };
            if let Some(ing) = hub.ingress {
                self.ingress_roles = Some(floorlight_hub::roles::IngressRoles::new(
                    ing.admin_users.iter().map(String::as_str),
                ));
                let cfg = server::IngressConfig {
                    listener: ing.listener,
                    proxy: ing.proxy,
                    web: self.web.clone(),
                };
                let handle = handle.clone();
                tokio::spawn(async move {
                    if let Err(e) = server::serve_ingress(cfg, handle).await {
                        tracing::error!(error = %e, "the ingress listener stopped");
                    }
                });
            }
            tokio::spawn(async move {
                if let Err(e) = server::serve(cfg, handle).await {
                    tracing::error!(error = %e, "the hub server stopped");
                }
            });
        }
        self.start_sources();
        self.start_demo();
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let now = self.now_ms();
        if self.demo.is_some() {
            tracing::info!("demo mode: the demo source stands in for Home Assistant");
        } else if self.url.is_empty() {
            tracing::warn!("no Home Assistant URL; serving the house only");
        } else {
            self.ha.start(now, &mut self.out);
        }
        loop {
            self.flush().await;
            if self.wake.stopping() || self.ui_gone {
                break;
            }
            let reconnect_due = (self.socket.is_none() && self.connecting.is_none())
                .then_some(self.open_at_ms)
                .flatten()
                .map(|ms| tokio::time::Instant::from_std(self.start + Duration::from_millis(ms)));
            tokio::select! {
                r = recv_opt(&mut self.socket) => {
                    let now_ms = self.now_ms();
                    match r {
                        Received::Text(text) => {
                            self.ha.handle(Input::Text { text: &text, now_ms }, &mut self.out);
                        }
                        Received::Closed => {
                            self.socket = None;
                            self.ha.handle(Input::Closed { now_ms }, &mut self.out);
                        }
                    }
                }
                () = self.wake.notify.notified() => self.drain_ui(),
                ev = recv_hub(&mut self.hub_rx) => match ev {
                    Some(ev) => self.on_hub(ev),
                    None => self.hub_rx = None,
                },
                _ = tick.tick() => {
                    let now_ms = self.now_ms();
                    self.ha.handle(Input::Tick { now_ms }, &mut self.out);
                    self.demo_tick();
                    self.request_history(now_ms);
                    self.fanout.resync(&self.core);
                    self.sun_tick(unix_ms());
                    self.refresh_tick(now_ms);
                    self.ingress_tick(now_ms);
                }
                () = sleep_until_opt(reconnect_due) => {
                    self.open_at_ms = None;
                    let (url, tls) = (self.url.clone(), self.tls.clone());
                    self.connecting = Some(tokio::spawn(async move {
                        tokio_transport::connect(&url, &tls).await
                    }));
                }
                r = join_opt(&mut self.connecting) => {
                    self.connecting = None;
                    self.on_connected(r);
                }
                Some(ev) = self.auth_rx.recv() => self.on_auth(ev),
                Some(ev) = self.sources.events.recv() => self.on_source(ev),
                Some((key, result)) = self.art_rx.recv() => {
                    let now_ms = self.now_ms();
                    for (s, msg) in self.artwork.on_fetched(key, result, now_ms) {
                        self.fanout.send_to(s, msg, &self.core);
                    }
                    self.spawn_artwork();
                }
                Some((session, msg)) = self.asset_rx.recv() => {
                    self.fanout.send_to(session, msg, &self.core);
                }
                Some((entity, result)) = self.cam_rx.recv() => {
                    let now_ms = self.now_ms();
                    for (s, msg) in self.cameras.on_fetched(&entity, result, now_ms) {
                        self.fanout.send_to(s, msg, &self.core);
                    }
                    self.spawn_cameras();
                }
            }
        }
        // the UI's last messages (the save on window close) are handled even if the stop
        // came while the loop was busy, for example connecting to an unreachable HA
        // (review I4); what they would send to HA is dropped with the connection
        self.drain_ui();
        if let Some(c) = self.connecting.take() {
            c.abort();
        }
        if let Some(s) = self.socket.take() {
            tokio_transport::close(s).await;
        }
    }

    /// `--demo` (P8.0.2): the demo's entities as a complete HA session, and its location
    /// for the sun.
    fn start_demo(&mut self) {
        let Some(demo) = &self.demo else { return };
        let snapshot = demo.snapshot();
        let (latitude, longitude, elevation_m) = floorlight_sources::demo::LOCATION;
        self.core.on_ha(
            HaEvents {
                diffs: &snapshot,
                snapshot_complete: true,
                results: &[],
                state: Some(floorlight_protocol::ConnectionState::Connected),
                events: &[],
                location: Some(floorlight_core::sun::Location {
                    latitude,
                    longitude,
                    elevation_m,
                }),
            },
            &mut self.msgs,
        );
        self.core.set_ha_version("2026.11.0", &mut self.msgs);
        let now = unix_ms();
        self.core.tick(now, &mut self.msgs);
        self.last_sun_ms = now;
        self.history.on_ha(&snapshot, true, self.now_ms(), unix_s());
    }

    /// The demo's live values (P8.0.2).
    fn demo_tick(&mut self) {
        let Some(demo) = self.demo.as_mut() else {
            return;
        };
        let diffs = demo.tick(unix_ms());
        if !diffs.is_empty() {
            self.demo_apply(&diffs, &[]);
        }
    }

    /// Hands the demo's changes to the core and the history like HA's.
    fn demo_apply(
        &mut self,
        diffs: &[floorlight_protocol::EntityDiff],
        results: &[(
            floorlight_protocol::CommandId,
            floorlight_protocol::CommandOutcome,
        )],
    ) {
        self.core.on_ha(
            HaEvents {
                diffs,
                snapshot_complete: false,
                results,
                state: None,
                events: &[],
                location: None,
            },
            &mut self.msgs,
        );
        self.history.on_ha(diffs, false, self.now_ms(), unix_s());
        self.alerts_dirty = true;
    }

    /// (Re)starts the extra sources from `hub.toml` (P7.8.2); the old tasks end when their
    /// `Sources` is dropped.
    fn start_sources(&mut self) {
        self.sources = crate::sources::Sources::none();
        if let Some(files) = &self.settings
            && !files.hub.sources.is_empty()
        {
            self.core.set_source_names(
                files
                    .hub
                    .sources
                    .iter()
                    .map(|c| {
                        let name = if c.name.is_empty() {
                            format!("#{}", c.id)
                        } else {
                            c.name.clone()
                        };
                        (SourceId(c.id), name.into())
                    })
                    .collect(),
            );
            self.sources = crate::sources::Sources::spawn(
                &files.hub.sources,
                Some(&files.credentials),
                &self.tls,
                self.ca_pem.as_deref(),
            );
        }
    }

    /// An extra source reported (P7.8.2, P7.5).
    fn on_source(&mut self, ev: crate::sources::SourceEvent) {
        // a lost connection must not leave stale values on screen (review I2)
        if let Some(state) = ev.state
            && state != floorlight_protocol::ConnectionState::Connected
        {
            self.core
                .mark_unavailable(ev.source, unix_ms() as f64 / 1000.0, &mut self.msgs);
        }
        self.core.on_source(
            ev.source,
            &ev.diffs,
            ev.snapshot_complete,
            &ev.results,
            &mut self.msgs,
        );
        // their numbers feed the 24 h history like HA sensors (dashboards, sparklines)
        self.history
            .on_ha(&ev.diffs, false, self.now_ms(), unix_s());
        self.alerts_dirty = true;
    }

    /// The connect task finished (or panicked, which counts as a failed connect).
    fn on_connected(&mut self, result: Result<Result<HaSocket, TransportError>, String>) {
        let now_ms = self.now_ms();
        match result.and_then(|r| r.map_err(|e| e.to_string())) {
            Ok(socket) => {
                self.socket = Some(socket);
                self.ha.handle(Input::Opened { now_ms }, &mut self.out);
            }
            Err(e) => {
                tracing::warn!(error = %e, "cannot reach Home Assistant");
                self.ha.handle(Input::Closed { now_ms }, &mut self.out);
            }
        }
    }

    fn drain_ui(&mut self) {
        while let Some((session, msg)) = self.fanout.recv_local() {
            let up = self.fanout.on_client(&mut self.core, session, msg);
            self.forward(up);
        }
    }

    fn on_hub(&mut self, ev: HubEvent) {
        match ev {
            HubEvent::Open {
                role,
                device,
                transport,
                ingress_user,
                outlet,
                reply,
            } => {
                // revoked between the token check and now: dropping the reply ends the
                // connection before it becomes a session (review M7)
                let ingress = device == server::INGRESS_DEVICE;
                if !ingress && self.registry.as_ref().is_some_and(|r| !r.is_paired(device)) {
                    tracing::info!(device = device.0, "refused a session of a revoked device");
                    return;
                }
                let s = self.fanout.open(role, Lane::Remote(Box::new(outlet)));
                if ingress {
                    // an HA user through the panel: no paired device behind it; the
                    // marker lets a role change close these sessions (review I4)
                    self.fanout.bind_device(s, device);
                    self.fanout
                        .set_ingress(s, ingress_user.as_deref().unwrap_or_default());
                } else if let Some(info) =
                    self.registry.as_ref().and_then(|r| r.device_info(device))
                {
                    self.fanout.set_device_info(s, info);
                } else {
                    self.fanout.bind_device(s, device);
                }
                self.fanout.set_transport(s, transport);
                tracing::info!(
                    session = s.0,
                    device = device.0,
                    ?role,
                    "hub client connected"
                );
                if reply.send(s).is_err() {
                    self.fanout.close(s);
                }
            }
            HubEvent::IngressRole { user, reply } => {
                let role = self
                    .ingress_roles
                    .as_ref()
                    .map_or(Role::Controller, |r| r.role(&user));
                let _ = reply.send(role);
            }
            HubEvent::Auth { token, reply } => {
                let found = self
                    .registry
                    .as_mut()
                    .and_then(|r| r.authenticate(&token, unix_ms()));
                let _ = reply.send(found);
            }
            HubEvent::Pair {
                req,
                cert_fp,
                reply,
            } => {
                if let Some(r) = self.registry.as_mut() {
                    let _ = reply.send(r.pair(&req, cert_fp.as_ref(), unix_ms()));
                }
            }
            HubEvent::IssueCode { role, reply } => {
                if let Some(r) = self.registry.as_mut() {
                    let code = r.issue(role, unix_ms());
                    tracing::info!(?role, "pairing code issued from the command line");
                    let _ = reply.send(code);
                }
            }
            HubEvent::GetHouse { reply } => {
                let _ = reply.send(self.house.as_ref().map(|h| h.doc().to_owned()));
            }
            HubEvent::PutHouse { doc, reply } => {
                let _ = reply.send(self.put_house(&doc));
            }
            HubEvent::Msg { session, msg } => {
                let up = self.fanout.on_client(&mut self.core, session, msg);
                self.forward(up);
            }
            HubEvent::Closed { session } => {
                tracing::info!(session = session.0, "hub client disconnected");
                self.end_login_of(session);
                self.fanout.close(session);
            }
        }
    }

    /// `PUT /api/house` (P8.H.1): a valid house replaces the current one on top of its
    /// revision, and every session gets it.
    fn put_house(&mut self, doc: &str) -> Result<u64, floorlight_hub::server::HouseApiError> {
        use floorlight_hub::server::HouseApiError;
        let house = floorlight_house::model::from_ron_str(doc)
            .map_err(|e| HouseApiError::Invalid(e.to_string()))?;
        floorlight_house::build_geometry(&house)
            .map_err(|e| HouseApiError::Invalid(e.to_string()))?;
        let Some(h) = self.house.as_mut() else {
            return Err(HouseApiError::Failed("this hub has no house file".into()));
        };
        match h.save(h.rev(), doc) {
            SaveOutcome::Saved { rev } => {
                tracing::info!(rev, "house replaced through the API");
                self.fanout.house_replaced(rev, h.doc(), &self.core);
                self.rebind_history();
                Ok(rev)
            }
            SaveOutcome::Invalid { message } => Err(HouseApiError::Invalid(message.into())),
            SaveOutcome::Failed { message } => Err(HouseApiError::Failed(message.into())),
            SaveOutcome::Conflict { .. } => {
                Err(HouseApiError::Failed("the house changed; try again".into()))
            }
        }
    }

    /// A save from `session` on top of `base`: the sender gets the result, everyone else
    /// the new revision.
    fn save_house(&mut self, session: SessionId, base: u64, doc: &str) {
        let outcome = match self.house.as_mut() {
            Some(h) => h.save(base, doc),
            None => SaveOutcome::Failed {
                message: "this core has no house file".into(),
            },
        };
        let saved = match &outcome {
            SaveOutcome::Saved { rev } => Some(*rev),
            _ => None,
        };
        self.fanout.send_to(
            session,
            ServerMsg::SaveResult {
                base_revision: base,
                outcome,
            },
            &self.core,
        );
        if let (Some(rev), Some(h)) = (saved, &self.house) {
            self.fanout.house_saved(session, rev, h.doc(), &self.core);
            // new climate or station entities get a series (P4.4.2)
            self.rebind_history();
        }
    }

    /// Hub-wide settings (`hub.toml`), never with the token.
    fn hub_settings(&mut self, s: SessionId, change: Option<HubSettings>) {
        let has_token = !self.token.expose().is_empty();
        let allowed = self
            .fanout
            .transport(s)
            .is_some_and(|t| t.credentials_allowed());
        let Some(HostFiles {
            hub_toml: path,
            hub: cfg,
            ..
        }) = self.settings.as_mut()
        else {
            let reply = HubConfig::default().settings(has_token, allowed);
            self.fanout
                .send_to(s, ServerMsg::HubSettings(reply), &self.core);
            return;
        };
        let changed = change.is_some();
        if let Some(new) = change {
            match cfg.apply(&new) {
                Ok(()) => {
                    self.web.set(cfg.web.unwrap_or(true));
                    // new alert thresholds take effect at once (P8.6.3)
                    self.alerts_stale = true;
                    if let Err(e) = cfg.save(path) {
                        tracing::error!(error = %e, "cannot save hub.toml");
                    }
                }
                Err(e) => tracing::warn!(error = %e, "hub settings refused"),
            }
        }
        let mut reply = cfg.settings(has_token, allowed);
        reply.tts_voices.clone_from(&self.tts_voices);
        // the add-on connects through the Supervisor's proxy (P8.G.3)
        reply.addon = self.url == crate::addon::SUPERVISOR_WS;
        if let Some(dir) = self.houses_dir() {
            reply.house = self
                .house
                .as_ref()
                .and_then(|h| crate::house_host::stem_in(h.path(), &dir));
            reply.houses = crate::house_host::house_stems(&dir);
        }
        if changed {
            // theme mode or picks may have changed: user theme files are read again too
            self.load_themes();
            self.sync_profile_defaults();
        }
        self.fanout
            .send_to(s, ServerMsg::HubSettings(reply), &self.core);
    }

    /// `SetHaCredentials`: only over TLS or from the hub machine itself (ADR 0009). The
    /// token goes to `credentials.toml` (0600), the URL to `hub.toml`; then HA restarts.
    fn set_credentials(&mut self, s: SessionId, url: &str, token: &str) {
        let allowed = self
            .fanout
            .transport(s)
            .is_some_and(|t| t.credentials_allowed());
        let result = if !allowed {
            Err("insecure-transport")
        } else if crate::args::validate_ha_url(url.trim()).is_err() || token.trim().is_empty() {
            Err("invalid-url")
        } else {
            match self.settings.as_mut() {
                None => Err("write-failed"),
                Some(files) => {
                    let saved = crate::credentials::save_ha_token(&files.credentials, token.trim())
                        .map_err(|e| e.to_string())
                        .and_then(|()| {
                            files.hub.ha_url = Some(url.trim().into());
                            files.hub.save(&files.hub_toml).map_err(|e| e.to_string())
                        });
                    saved.map_err(|e| {
                        tracing::error!(error = %e, "cannot store the HA credentials");
                        "write-failed"
                    })
                }
            }
        };
        let ok = result.is_ok();
        if let Err(code) = result {
            tracing::warn!(code, "HA credentials refused");
        }
        let reply = ServerMsg::CredentialsResult {
            ok,
            error: result.err().map(Into::into),
        };
        self.fanout.send_to(s, reply, &self.core);
        if ok {
            self.token = Token::new(token.trim());
            // a long-lived token replaces a login (P6.2.1)
            self.set_refresh(None, 0, 0);
            self.restart_ha(url.trim().to_string());
        }
    }

    /// The login was revoked (phase 6 review I6): HA is dropped and the connection state
    /// becomes `AuthFailed`, so every client, also one that connects later, shows the
    /// "sign in again" banner. A new login or token reconnects.
    fn ha_auth_lost(&mut self) {
        let url = self.url.clone();
        self.restart_ha(String::new());
        self.url = url;
        self.out.state = Some(floorlight_protocol::ConnectionState::AuthFailed);
    }

    /// Drops the HA connection and starts over with `url` (empty: no HA).
    fn restart_ha(&mut self, url: String) {
        tracing::info!(%url, "Home Assistant URL changed; reconnecting");
        let now_ms = self.now_ms();
        // pending commands fail now instead of timing out
        self.ha.handle(Input::Closed { now_ms }, &mut self.out);
        self.out.open_socket_at_ms = None;
        self.out.close_socket = false;
        self.socket = None;
        if let Some(c) = self.connecting.take() {
            c.abort();
        }
        self.open_at_ms = None;
        self.url = url;
        self.reset_artwork();
        self.ha = HaClient::new(HaClientConfig {
            token: self.token.clone(),
            source: SourceId(0),
            jitter_seed: self.jitter_seed,
        });
        if !self.url.is_empty() {
            self.ha.start(now_ms, &mut self.out);
        }
    }

    /// Answers a device-management request from an admin session.
    fn admin(&mut self, s: SessionId, req: AdminRequest) {
        match req {
            AdminRequest::GetHubSettings => return self.hub_settings(s, None),
            AdminRequest::SetHubSettings(new) => return self.hub_settings(s, Some(new)),
            AdminRequest::SetHaCredentials { url, token } => {
                return self.set_credentials(s, &url, &token.0);
            }
            AdminRequest::SetDashboards(d) => return self.set_dashboards(d),
            AdminRequest::ImportTheme { text, .. } => return self.import_theme(s, &text),
            AdminRequest::HaLogin {
                url,
                username,
                password,
            } => return self.start_login(s, &url, &username, password.0.into()),
            AdminRequest::HaLoginMfa(code) => return self.login_mfa(s, code.0.into()),
            AdminRequest::HaLoginCancel => return self.end_login_of(s),
            AdminRequest::ListBackups => {
                let list = self
                    .house
                    .as_ref()
                    .map(HouseHost::backups)
                    .unwrap_or_default();
                self.fanout.send_to(s, ServerMsg::Backups(list), &self.core);
                return;
            }
            AdminRequest::RestoreBackup(name) => return self.restore_backup(s, &name),
            AdminRequest::SelectHouse(stem) => return self.select_house(s, &stem),
            AdminRequest::ExportBundle { with_secrets } => {
                return self.export_bundle(s, with_secrets);
            }
            AdminRequest::ImportBundle {
                bytes,
                with_secrets,
                apply,
            } => return self.import_bundle(s, &bytes, with_secrets, apply),
            AdminRequest::ListProfiles => {
                let paired = self
                    .registry
                    .as_ref()
                    .map(Registry::devices)
                    .unwrap_or_default();
                let rows = self.fanout.profile_entries(&paired);
                self.fanout
                    .send_to(s, ServerMsg::Profiles(rows), &self.core);
                return;
            }
            _ => {}
        }
        let (reply, revoked) = match self.registry.as_mut() {
            Some(r) => r.admin(req, unix_ms()),
            // standalone: no hub, no paired devices
            None => (ServerMsg::Devices(Vec::new()), None),
        };
        self.fanout.send_to(s, reply, &self.core);
        if let Some(device) = revoked {
            self.fanout.close_device(device);
            self.fanout
                .remove_profile(floorlight_protocol::DeviceKey::Paired(device), &self.core);
        }
    }

    /// Serves the device profiles from `hub/device-profiles.toml` next to `hub.toml`
    /// (ADR 0054), with the admin defaults from `hub.toml`. Without settings files
    /// (tests) or with an unreadable store the profile requests are refused.
    fn open_profiles(&mut self) {
        let Some(files) = self.settings.as_ref() else {
            return;
        };
        let Some(dir) = files.hub_toml.parent() else {
            return;
        };
        let path = dir.join("hub").join("device-profiles.toml");
        match floorlight_hub::profiles::ProfileStore::open(path) {
            Ok(mut store) => {
                store.load_defaults(files.hub.device_default_values());
                self.fanout.set_profiles(store, unix_ms);
            }
            Err(e) => tracing::error!(error = %e, "device profiles unavailable"),
        }
        self.sync_house_stem();
    }

    /// Per-house profile values belong to the served house's file stem.
    fn sync_house_stem(&mut self) {
        let stem = self
            .house
            .as_ref()
            .and_then(|h| h.path().file_stem()?.to_str().map(str::to_owned));
        if let Some(stem) = stem {
            self.fanout.set_house_stem(&stem, &self.core);
        }
    }

    /// `hub.toml`'s `[device_defaults]` changed on this host (hub settings, a bundle):
    /// every session gets its new profile.
    fn sync_profile_defaults(&mut self) {
        if let Some(files) = self.settings.as_ref() {
            let values = files.hub.device_default_values();
            self.fanout.set_profile_defaults(values, &self.core);
        }
    }

    /// An admin changed the defaults for every device: they go to `hub.toml`, and the
    /// themes follow (the theme defaults are among them).
    fn save_profile_defaults(&mut self, values: &floorlight_protocol::Values) {
        let Some(files) = self.settings.as_mut() else {
            return;
        };
        files.hub.set_device_default_values(values);
        if let Err(e) = files.hub.save(&files.hub_toml) {
            tracing::error!(error = %e, "cannot save the device defaults to hub.toml");
        }
        self.load_themes();
    }

    /// Hands a client request to the HA client or the hub host.
    fn forward(&mut self, routed: Option<Routed>) {
        let now_ms = self.now_ms();
        let up = match routed {
            Some(Routed::Admin(s, req)) => return self.admin(s, req),
            Some(Routed::Defaults(values)) => return self.save_profile_defaults(&values),
            Some(Routed::TestAnnounce { session, view }) => {
                return self.test_announce(session, &view);
            }
            Some(Routed::SaveHouse { session, base, doc }) => {
                return self.save_house(session, base, &doc);
            }
            Some(Routed::History { session, entities }) => {
                let reply = ServerMsg::History(self.history.answer(&entities));
                self.fanout.send_to(session, reply, &self.core);
                return;
            }
            Some(Routed::Artwork { session, entity }) => {
                if let Some(reply) = self.artwork.request(session, &entity, &self.core, now_ms) {
                    self.fanout.send_to(session, reply, &self.core);
                }
                return self.spawn_artwork();
            }
            Some(Routed::PutAsset {
                session,
                req,
                bytes,
            }) => {
                let Some(store) = self
                    .house
                    .as_ref()
                    .map(|h| crate::assets::AssetStore::beside(h.path()))
                else {
                    let reply = ServerMsg::AssetStored {
                        req,
                        result: Err(floorlight_protocol::Notice::new("asset-store-failed")),
                    };
                    return self.fanout.send_to(session, reply, &self.core);
                };
                let tx = self.asset_tx.clone();
                tokio::task::spawn_blocking(move || {
                    let result = store.put(&bytes);
                    let _ = tx.send((session, ServerMsg::AssetStored { req, result }));
                });
                return;
            }
            Some(Routed::GetAsset { session, id }) => {
                let store = self
                    .house
                    .as_ref()
                    .map(|h| crate::assets::AssetStore::beside(h.path()));
                let tx = self.asset_tx.clone();
                tokio::task::spawn_blocking(move || {
                    let (px, luma) = store
                        .and_then(|s| s.get(&id))
                        .unwrap_or(((0, 0), Vec::new()));
                    let _ = tx.send((session, ServerMsg::Asset { id, px, luma }));
                });
                return;
            }
            Some(Routed::Camera { session, entity }) if self.demo.is_some() => {
                // `--demo`: a synthetic picture, no Home Assistant to ask (1.3)
                let unix_ms = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0));
                let (size, rgb) = if entity.domain() == "camera" {
                    floorlight_sources::demo::camera_picture(unix_ms)
                } else {
                    ((0, 0), Vec::new())
                };
                let reply = ServerMsg::CameraSnapshot {
                    entity,
                    size,
                    rgb,
                    taken_ms: unix_ms,
                };
                self.fanout.send_to(session, reply, &self.core);
                return;
            }
            Some(Routed::Camera { session, entity }) => {
                if let Some(reply) = self.cameras.request(session, &entity, &self.core, now_ms) {
                    self.fanout.send_to(session, reply, &self.core);
                }
                return self.spawn_cameras();
            }
            Some(Routed::Upstream(up)) => Some(up),
            None => None,
        };
        match up {
            // another source's entity (P7.8.2)
            Some(Upstream::Command(id, cmd)) if cmd.target().source != SourceId(0) => {
                if !self.sources.command(id, cmd) {
                    let outcome = floorlight_protocol::CommandOutcome::Err {
                        code: "unknown_source".into(),
                        message: "this entity's source is not configured or takes no commands"
                            .into(),
                    };
                    self.core
                        .on_source(SourceId(0), &[], false, &[(id, outcome)], &mut self.msgs);
                }
            }
            Some(Upstream::Command(id, cmd)) if self.demo.is_some() => {
                if let Some(demo) = self.demo.as_mut() {
                    let (outcome, diffs) = demo.command(&cmd, unix_ms() as f64 / 1000.0);
                    self.demo_apply(&diffs, &[(id, outcome)]);
                }
            }
            Some(Upstream::ListEntities(req)) if self.demo.is_some() => {
                if let Some(demo) = &self.demo {
                    self.core
                        .on_entity_list(req, Ok(demo.entity_list()), &mut self.msgs);
                }
            }
            Some(Upstream::Command(id, cmd)) => self.ha.handle(
                Input::Command {
                    id,
                    cmd: &cmd,
                    now_ms,
                },
                &mut self.out,
            ),
            Some(Upstream::ListEntities(req)) => {
                self.ha
                    .handle(Input::ListRegistry { req, now_ms }, &mut self.out);
            }
            None => {}
        }
    }

    /// Acts on the HA client's outputs until none are left: frames to send, messages for
    /// the UI, socket open and close requests.
    async fn flush(&mut self) {
        loop {
            if let Some(state) = self.out.state {
                tracing::info!(?state, "Home Assistant connection");
            }
            let new_location = self.out.core_config.is_some();
            self.alerts_dirty |= !self.out.diffs.is_empty();
            if self.out.snapshot_complete && !self.ha_ready {
                // the first evaluation after the snapshot primes the announcer
                self.ha_ready = true;
                self.alerts_dirty = true;
            }
            if self.out.snapshot_complete && self.demo.is_none() {
                // the engines' languages, so announcements send a code they know (1.2.1)
                let now_ms = self.now_ms();
                self.ha.handle(Input::TtsEngines { now_ms }, &mut self.out);
            }
            if let Some(r) = self.out.tts_engines.take() {
                match r {
                    Ok(engines) => {
                        tracing::info!(engines = engines.len(), "TTS engines from Home Assistant");
                        self.tts_voices = engines
                            .into_iter()
                            .map(|e| floorlight_protocol::TtsVoice {
                                engine: e.id,
                                languages: e.languages,
                            })
                            .collect();
                    }
                    Err(code) => {
                        tracing::warn!(%code, "Home Assistant did not list its TTS engines")
                    }
                }
            }
            self.announcement_results();
            if let Some(v) = self.out.ha_version.take() {
                self.core.set_ha_version(&v, &mut self.msgs);
            }
            self.core.on_ha(
                HaEvents {
                    diffs: &self.out.diffs,
                    snapshot_complete: self.out.snapshot_complete,
                    results: &self.out.results,
                    state: self.out.state,
                    events: &self.out.events,
                    location: self.out.core_config.as_ref().map(|c| {
                        floorlight_core::sun::Location {
                            latitude: c.latitude,
                            longitude: c.longitude,
                            elevation_m: c.elevation,
                        }
                    }),
                },
                &mut self.msgs,
            );
            if new_location {
                // HA's location arrived (`get_config`): send the sun now (P5.2.1)
                let now = unix_ms();
                self.core.tick(now, &mut self.msgs);
                self.last_sun_ms = now;
            }
            self.history.on_ha(
                &self.out.diffs,
                self.out.snapshot_complete,
                self.now_ms(),
                unix_s(),
            );
            if let Some((req, r)) = self.out.history.take() {
                self.history.on_result(req, r);
            }
            if let Some((req, result)) = self.out.entity_list.take() {
                self.core.on_entity_list(req, result, &mut self.msgs);
            }
            let now = self.now_ms();
            if let Some(r) = self.out.auth_list.take()
                && let Some(roles) = self.ingress_roles.as_mut()
            {
                match r {
                    Ok(users) => {
                        tracing::info!(users = users.len(), "HA user list for the panel roles");
                        // a role changed (or the first list came after an admin opened
                        // the panel): the panels reconnect and get their role (review I4)
                        if roles.set_users(users.into_iter().map(|u| (u.id, u.admin)), now) {
                            tracing::info!("panel roles changed; the open panels reconnect");
                            self.fanout.close_device(server::INGRESS_DEVICE);
                        }
                    }
                    Err(code) => {
                        tracing::warn!(%code, "HA refused the user list; the admin_users option decides");
                        roles.refused(now);
                    }
                }
            }
            if let Some(at) = self.out.open_socket_at_ms {
                self.open_at_ms = Some(at);
            }
            let mut close = self.out.close_socket;
            let sends = std::mem::take(&mut self.out.send);
            self.out.clear();

            if let Some(socket) = self.socket.as_mut() {
                for text in sends {
                    let sent =
                        tokio::time::timeout(HA_SEND_TIMEOUT, tokio_transport::send(socket, text))
                            .await;
                    if let Err(e) = sent
                        .map_err(|_| "timed out".to_string())
                        .and_then(|r| r.map_err(|e| e.to_string()))
                    {
                        tracing::debug!(error = %e, "send to Home Assistant failed");
                        close = true;
                        break;
                    }
                }
            }
            self.update_alerts();
            self.fanout.deliver(&self.core, &mut self.msgs);
            if self.has_ui && !self.fanout.has_local() {
                self.ui_gone = true;
            }
            match self.socket.take() {
                Some(socket) if close => {
                    tokio_transport::close(socket).await;
                    let now_ms = self.now_ms();
                    self.ha.handle(Input::Closed { now_ms }, &mut self.out);
                }
                other => {
                    self.socket = other;
                    // an announcement queued frames after the send above
                    if self.out.send.is_empty() || self.socket.is_none() {
                        break;
                    }
                }
            }
        }
    }
}

async fn recv_opt(socket: &mut Option<HaSocket>) -> Received {
    match socket {
        Some(s) => tokio_transport::recv(s).await,
        None => std::future::pending().await,
    }
}

/// The result of the connect task; pending while none runs.
async fn join_opt(
    task: &mut Option<Connecting>,
) -> Result<Result<HaSocket, TransportError>, String> {
    match task {
        Some(t) => t.await.map_err(|e| e.to_string()),
        None => std::future::pending().await,
    }
}

async fn recv_hub(rx: &mut Option<mpsc::Receiver<HubEvent>>) -> Option<HubEvent> {
    match rx {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

async fn sleep_until_opt(at: Option<tokio::time::Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

/// `true` once [`SUN_TICK_MS`] passed since `last` (or the wall clock jumped back).
fn sun_due(last: u64, now: u64) -> bool {
    now < last || now - last >= SUN_TICK_MS
}

/// Wall-clock time in Unix seconds (the recorder period; the sans-io crates get it passed).
fn unix_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sun_ticks_every_minute() {
        assert!(sun_due(0, 1_782_036_000_000), "the first tick computes");
        let t = 1_782_036_000_000;
        assert!(!sun_due(t, t + SUN_TICK_MS - 1));
        assert!(sun_due(t, t + SUN_TICK_MS));
        assert!(sun_due(t, t - 1), "the clock jumped back");
    }

    /// Quality Q-APP-1: a renewal that answers after a new login neither sets its token
    /// nor marks the new login dead.
    #[tokio::test]
    async fn a_late_refresh_does_not_touch_a_newer_login() {
        use floorlight_ha::login::{LoginError, Tokens};
        let tls = tokio_transport::tls_config(None).expect("tls");
        let cfg = IoConfig {
            token: Token::new("old-access"),
            refresh: Some(Token::new("old-refresh")),
            ..IoConfig::without_ha()
        };
        let mut io = Io::new(cfg, tls, None, None, IoWake::new());
        let old = io.refresh.as_ref().expect("a login").seq;
        io.set_refresh(Some(Token::new("new-refresh")), 0, 1800);
        io.token = Token::new("new-access");

        let stale = Tokens {
            access: Token::new("stale-access"),
            refresh: None,
            expires_in_s: 1800,
        };
        io.on_auth(AuthEvent::Refreshed(old, Ok(stale)));
        assert_eq!(io.token.expose(), "new-access");
        io.on_auth(AuthEvent::Refreshed(old, Err(LoginError::InvalidAuth)));
        assert!(!io.refresh.as_ref().expect("still a login").dead);
    }
}
