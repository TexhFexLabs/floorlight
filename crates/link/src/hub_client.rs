//! The client role (P3.2.1): a UI whose core is on a hub. [`HubLink`] is the I/O thread
//! for this role. It has no `Core` and no HA client; it bridges the hub's WebSocket and
//! the in-process [`ServerEnd`], over TLS pinned to the hub's certificate (ADR 0037).
//!
//! Losing the hub behaves like losing HA (ADR 0010): the UI gets
//! `ConnectionState::Reconnecting` with the HA backoff (1 s → 30 s ±20 %), so it shows the
//! same banner and greyed-out states. A protocol mismatch or a refused token stops the link
//! with a clear message instead of retrying.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use floorlight_core::{SendError, ServerEnd};
use floorlight_ha::backoff::Backoff;
use floorlight_hub::pairing::fp_proof;
use floorlight_hub::pin::{FingerprintProbe, pinned_client_config, probe_client_config};
use floorlight_protocol::{
    ClientMsg, CommandOutcome, ConnectionState, PROTOCOL_VERSION, PairRequest, PairResponse,
    ServerMsg, decode, encode,
};
use futures_util::{SinkExt, StreamExt};
use rustls::pki_types::ServerName;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

use crate::wake::IoWake;

/// Connecting (TCP, TLS, upgrade) must finish within this time.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// [`Liveness::direct_fallback`]'s default: a hub on the LAN finishes TCP, TLS and the
/// WebSocket upgrade well within it (a Pi 4 needs a few hundred milliseconds).
pub const DIRECT_FALLBACK_TIMEOUT: Duration = Duration::from_secs(3);

/// Where the hub is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HubTarget {
    pub host: String,
    pub port: u16,
}

impl HubTarget {
    /// `host:port` (IPv6 hosts in brackets), as stored in `credentials.toml`.
    pub fn address(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    fn server_name(&self) -> Result<ServerName<'static>, String> {
        ServerName::try_from(self.host.clone()).map_err(|e| format!("{}: {e}", self.host))
    }
}

/// Why connecting failed.
#[derive(Debug)]
enum ConnectError {
    /// The hub refused the token (revoked or never paired): pair again, do not retry.
    Refused(String),
    /// The hub presents another certificate than the pinned one: pair again (ADR 0037).
    CertificateChanged,
    /// Anything else: retry with backoff.
    Other(String),
}

type HubSocket = WebSocketStream<TlsStream<TcpStream>>;

async fn tls(
    target: &HubTarget,
    config: Arc<rustls::ClientConfig>,
) -> Result<TlsStream<TcpStream>, String> {
    tls_or_mismatch(target, config).await.map_err(|e| match e {
        ConnectError::CertificateChanged => "the hub's certificate does not match".into(),
        ConnectError::Refused(m) | ConnectError::Other(m) => m,
    })
}

/// [`tls`] that tells a pin mismatch apart from other failures (review M6).
async fn tls_or_mismatch(
    target: &HubTarget,
    config: Arc<rustls::ClientConfig>,
) -> Result<TlsStream<TcpStream>, ConnectError> {
    let tcp = TcpStream::connect((target.host.as_str(), target.port))
        .await
        .map_err(|e| {
            ConnectError::Other(format!("cannot reach the hub at {}: {e}", target.address()))
        })?;
    let _ = tcp.set_nodelay(true);
    let name = target.server_name().map_err(ConnectError::Other)?;
    tokio_rustls::TlsConnector::from(config)
        .connect(name, tcp)
        .await
        .map_err(|e| {
            if is_pin_mismatch(&e) {
                ConnectError::CertificateChanged
            } else {
                ConnectError::Other(format!("TLS with the hub failed: {e}"))
            }
        })
}

/// Whether a handshake failed because the certificate is not the pinned one.
fn is_pin_mismatch(e: &std::io::Error) -> bool {
    e.get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>())
        .is_some_and(|e| matches!(e, rustls::Error::InvalidCertificate(_)))
}

async fn connect(
    target: &HubTarget,
    token: &str,
    fingerprint: [u8; 32],
    timeout: Duration,
) -> Result<HubSocket, ConnectError> {
    let other = ConnectError::Other;
    let config = pinned_client_config(fingerprint).map_err(|e| other(e.to_string()))?;
    let fut = async {
        let stream = tls_or_mismatch(target, config).await?;
        let mut req = format!("wss://{}/ws", target.address())
            .into_client_request()
            .map_err(|e| other(e.to_string()))?;
        let auth = format!("Bearer {token}")
            .parse()
            .map_err(|_| other("bad token".into()))?;
        req.headers_mut().insert("authorization", auth);
        match tokio_tungstenite::client_async(req, stream).await {
            Ok((ws, _)) => Ok(ws),
            Err(tokio_tungstenite::tungstenite::Error::Http(r)) if r.status() == 401 => Err(
                ConnectError::Refused("the hub does not know this device (revoked?)".into()),
            ),
            Err(e) => Err(other(e.to_string())),
        }
    };
    tokio::time::timeout(timeout, fut)
        .await
        .map_err(|_| other("connecting to the hub timed out".into()))?
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(|e| e.to_string())
}

/// Reads the hub certificate's fingerprint without trusting it (before pairing only; the
/// user compares it with the hub's line, ADR 0037). Blocking.
pub fn probe_fingerprint(target: &HubTarget) -> Result<[u8; 32], String> {
    runtime()?.block_on(async {
        let probe = Arc::new(FingerprintProbe::default());
        let config = probe_client_config(probe.clone()).map_err(|e| e.to_string())?;
        let fut = tls(target, config);
        // the probe refuses every certificate after recording it: the handshake fails
        let _ = tokio::time::timeout(CONNECT_TIMEOUT, fut).await;
        probe
            .seen()
            .ok_or_else(|| format!("no certificate from {}", target.address()))
    })
}

/// `POST /pair` over a connection pinned to `fingerprint`, with the proof over it.
/// Blocking.
pub fn pair(
    target: &HubTarget,
    fingerprint: [u8; 32],
    code: &str,
    name: &str,
) -> Result<PairResponse, String> {
    runtime()?.block_on(async {
        let config = pinned_client_config(fingerprint).map_err(|e| e.to_string())?;
        let mut s = tls(target, config).await?;
        let body = encode(&PairRequest {
            code: code.trim().into(),
            name: name.into(),
            fp_proof: Some(fp_proof(code.trim(), &fingerprint)),
        });
        let head = format!(
            "POST /pair HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\
             Content-Type: application/octet-stream\r\nContent-Length: {}\r\n\r\n",
            target.address(),
            body.len()
        );
        s.write_all(head.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        s.write_all(&body).await.map_err(|e| e.to_string())?;
        let mut raw = Vec::new();
        let _ = tokio::time::timeout(CONNECT_TIMEOUT, s.read_to_end(&mut raw)).await;
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or("no answer from the hub")?;
        let status: u16 = String::from_utf8_lossy(&raw[..split])
            .split_whitespace()
            .nth(1)
            .and_then(|v| v.parse().ok())
            .ok_or("malformed answer from the hub")?;
        let body = &raw[split + 4..];
        match status {
            200 => decode(body).map_err(|e| e.to_string()),
            429 => Err("pairing is locked for a minute (too many wrong codes)".into()),
            403 => Err("wrong or expired code".into()),
            s => Err(format!(
                "the hub answered {s}: {}",
                String::from_utf8_lossy(body).trim()
            )),
        }
    })
}

/// What the link connects with.
#[derive(Clone)]
pub struct LinkConfig {
    pub target: HubTarget,
    pub token: String,
    pub fingerprint: [u8; 32],
}

/// The hub through Home Assistant's ingress, for a device outside the LAN (ADR 0072).
#[derive(Clone)]
pub struct IngressRoute {
    /// HA's base URL (`https://ha.example.org`).
    pub ha_url: String,
    /// The refresh token from HA's login flow (a secret: never logged).
    pub refresh_token: String,
    /// The add-on's slug, if known; else it is found among HA's panels.
    pub slug: Option<String>,
    /// Extra CA certificates (PEM) for an HA with a private CA.
    pub ca_pem: Option<Vec<u8>>,
    /// This device's id towards the hub's device profiles (`Identify`, ADR 0054).
    pub device: [u8; 16],
    /// The name the hub's Devices tab shows for it.
    pub agent: String,
}

/// One way to reach the hub. The link tries its routes in order and stays on the one that
/// worked last.
#[derive(Clone)]
pub enum Route {
    /// The LAN or a VPN: TLS pinned to the hub's certificate, the device token.
    Direct(LinkConfig),
    /// Home Assistant's ingress.
    Ingress(IngressRoute),
}

impl Route {
    fn describe(&self) -> String {
        match self {
            Self::Direct(c) => c.target.address(),
            Self::Ingress(r) => format!("{} (Home Assistant)", r.ha_url),
        }
    }
}

/// How the link notices a hub that went silent (a pulled cable leaves the TCP connection
/// open): it pings every `ping_every`; nothing received for `timeout` means lost.
#[derive(Clone, Copy, Debug)]
pub struct Liveness {
    pub ping_every: Duration,
    pub timeout: Duration,
    /// How often an ingress session is confirmed with HA
    /// ([`crate::ingress::SESSION_REFRESH_MS`]; tests use less).
    pub session_keep: Duration,
    /// How long a direct (LAN) attempt may take when an ingress route waits behind it
    /// (owner decision E9, 2026-12-13): away from home the LAN address does not answer,
    /// and the phone should not wait the full [`CONNECT_TIMEOUT`] before Home Assistant.
    pub direct_fallback: Duration,
}

impl Default for Liveness {
    fn default() -> Self {
        Self {
            ping_every: Duration::from_secs(5),
            timeout: Duration::from_secs(15),
            session_keep: Duration::from_millis(crate::ingress::SESSION_REFRESH_MS),
            direct_fallback: DIRECT_FALLBACK_TIMEOUT,
        }
    }
}

/// Why a link gave up: every route refused for good. The app must pair or sign in again
/// (review phase-13 I3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkFailure {
    /// The hub refused the device token, or HA the login (revoked).
    Refused,
    /// The hub presents another certificate than the pinned one (ADR 0037).
    CertificateChanged,
}

impl LinkFailure {
    fn to_raw(f: Option<Self>) -> u8 {
        match f {
            None => 0,
            Some(Self::Refused) => 1,
            Some(Self::CertificateChanged) => 2,
        }
    }

    fn from_raw(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Refused),
            2 => Some(Self::CertificateChanged),
            _ => None,
        }
    }
}

/// What the owner of a [`HubLink`] and its thread share besides the waker.
#[derive(Default)]
struct Control {
    /// [`LinkFailure`] as `u8` (0: none).
    failure: AtomicU8,
    /// New routes for the link, taken at its next attempt.
    routes: Mutex<Option<Vec<Route>>>,
}

/// The client role's I/O thread. Dropping it stops and joins the thread.
pub struct HubLink {
    handle: Option<JoinHandle<()>>,
    wake: Arc<IoWake>,
    control: Arc<Control>,
}

impl HubLink {
    /// Starts the link. `wake` must be the server-side waker `server` was created with.
    pub fn spawn(cfg: LinkConfig, server: ServerEnd, wake: Arc<IoWake>) -> Result<Self, String> {
        Self::spawn_with(cfg, server, wake, Liveness::default())
    }

    /// [`spawn`](Self::spawn) with a custom liveness check (tests use short times).
    pub fn spawn_with(
        cfg: LinkConfig,
        server: ServerEnd,
        wake: Arc<IoWake>,
        liveness: Liveness,
    ) -> Result<Self, String> {
        Self::spawn_routes(vec![Route::Direct(cfg)], server, wake, liveness)
    }

    /// Starts a link that tries `routes` in order (ADR 0072: the LAN first, then Home
    /// Assistant's ingress). At least one route is needed.
    pub fn spawn_routes(
        routes: Vec<Route>,
        server: ServerEnd,
        wake: Arc<IoWake>,
        liveness: Liveness,
    ) -> Result<Self, String> {
        if routes.is_empty() {
            return Err("the hub link needs a route".into());
        }
        let rt = runtime()?;
        let w = wake.clone();
        let control = Arc::new(Control::default());
        let c = control.clone();
        let handle = std::thread::Builder::new()
            .name("floorlight-hub-link".into())
            .spawn(move || rt.block_on(Link::new(routes, server, w, liveness, c).run()))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            handle: Some(handle),
            wake,
            control,
        })
    }
}

impl HubLink {
    /// Drops the current session (or cuts a backoff wait short) and connects again at
    /// once; the new session resyncs with a fresh snapshot (ADR 0071: an app back from
    /// the background, whose socket the OS may have killed).
    pub fn reconnect_now(&self) {
        self.wake.request_reconnect();
    }

    /// Why the link gave up, if it did (every route refused for good).
    pub fn failure(&self) -> Option<LinkFailure> {
        LinkFailure::from_raw(self.control.failure.load(Ordering::Acquire))
    }

    /// Replaces the routes (new credentials after pairing again, or a route added) and
    /// connects with them at once. A link that gave up starts over; an empty list leaves
    /// it idle and offline.
    pub fn replace_routes(&self, routes: Vec<Route>) {
        if let Ok(mut r) = self.control.routes.lock() {
            *r = Some(routes);
        }
        self.control.failure.store(0, Ordering::Release);
        self.wake.request_reconnect();
    }
}

impl Drop for HubLink {
    fn drop(&mut self) {
        self.wake.request_stop();
        if let Some(h) = self.handle.take()
            && h.join().is_err()
        {
            tracing::error!("the hub link panicked");
        }
    }
}

/// The ingress route's tokens and session, kept across reconnects.
#[derive(Default)]
struct IngressState {
    access: Option<(String, tokio::time::Instant)>,
    session: Option<crate::ingress::Session>,
}

/// A connected hub socket.
enum Socket {
    Direct(HubSocket),
    Ingress(floorlight_ha::tokio_transport::HaSocket),
}

/// An access token valid for a while: `cached` while it lasts, else a fresh one through
/// HA's login flow. Apart from `Link`, so the keep-alive can run beside the session.
async fn access_token(
    cached: Option<(String, tokio::time::Instant)>,
    r: &IngressRoute,
) -> Result<(String, tokio::time::Instant), ConnectError> {
    if let Some((token, until)) = cached
        && tokio::time::Instant::now() < until
    {
        return Ok((token, until));
    }
    let base =
        crate::ingress::base_url(&r.ha_url).map_err(|e| ConnectError::Other(e.to_string()))?;
    let refresh = floorlight_ha::Token::new(&r.refresh_token);
    let ca = r.ca_pem.clone();
    let res = tokio::task::spawn_blocking(move || {
        let agent = crate::ha_auth::agent(ca.as_deref());
        crate::ha_auth::refresh(&agent, &base, &refresh)
    })
    .await
    .map_err(|e| ConnectError::Other(e.to_string()))?;
    match res {
        Ok(t) => {
            let margin = floorlight_ha::login::REFRESH_MARGIN_MS / 1000;
            let valid = Duration::from_secs(t.expires_in_s.saturating_sub(margin).max(30));
            Ok((
                t.access.expose().to_owned(),
                tokio::time::Instant::now() + valid,
            ))
        }
        Err(floorlight_ha::login::LoginError::InvalidAuth) => Err(ConnectError::Refused(
            "Home Assistant revoked this device's login".into(),
        )),
        Err(e) => Err(ConnectError::Other(format!("Home Assistant login: {e:?}"))),
    }
}

/// What one ingress keep-alive found out.
struct KeepOutcome {
    /// The access token it used, for the cache.
    access: Option<(String, tokio::time::Instant)>,
    /// `false`: HA no longer knows the session (reconnect for a new one).
    alive: bool,
}

/// Confirms an ingress session with HA. It may refresh the access token and opens its own
/// HA WebSocket, which can take seconds: the session polls it beside the hub socket
/// instead of awaiting it inline (review I6).
async fn keep_alive(
    r: IngressRoute,
    session: crate::ingress::Session,
    cached: Option<(String, tokio::time::Instant)>,
) -> KeepOutcome {
    let gone = KeepOutcome {
        access: None,
        alive: false,
    };
    let (Ok(base), Ok(tls)) = (crate::ingress::base_url(&r.ha_url), Link::ingress_tls(&r)) else {
        return gone;
    };
    let Ok((access, until)) = access_token(cached, &r).await else {
        // HA unreachable for the refresh: keep the session while the socket lives
        return KeepOutcome {
            access: None,
            alive: true,
        };
    };
    let alive = match crate::ingress::validate_session(&base, &access, &session.id, &tls).await {
        Ok(alive) => alive,
        Err(e) => {
            tracing::debug!(error = %e, "cannot confirm the ingress session");
            true
        }
    };
    KeepOutcome {
        access: Some((access, until)),
        alive,
    }
}

/// A keep-alive in flight (polled by the session's `select!`; dropped with it).
type KeepFuture = std::pin::Pin<Box<dyn std::future::Future<Output = KeepOutcome>>>;

struct Link {
    routes: Vec<Route>,
    /// Routes that refused us for good (revoked token, changed certificate).
    dead: Vec<bool>,
    /// The route to try first.
    next: usize,
    ingress: IngressState,
    ui: ServerEnd,
    wake: Arc<IoWake>,
    backoff: Backoff,
    attempt: u32,
    liveness: Liveness,
    /// Stop retrying (version mismatch, refused token); the UI keeps the message.
    fatal: bool,
    control: Arc<Control>,
}

impl Link {
    fn new(
        routes: Vec<Route>,
        ui: ServerEnd,
        wake: Arc<IoWake>,
        liveness: Liveness,
        control: Arc<Control>,
    ) -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        Self {
            dead: vec![false; routes.len()],
            routes,
            next: 0,
            ingress: IngressState::default(),
            ui,
            wake,
            backoff: Backoff::new(seed),
            attempt: 0,
            liveness,
            fatal: false,
            control,
        }
    }

    /// Takes routes the owner handed over: forget the old ones and their state, and start
    /// over. `true`: there were new routes.
    fn take_new_routes(&mut self) -> bool {
        let Some(routes) = self.control.routes.lock().ok().and_then(|mut r| r.take()) else {
            return false;
        };
        tracing::info!(routes = routes.len(), "the hub link got new routes");
        self.dead = vec![false; routes.len()];
        self.routes = routes;
        self.next = 0;
        self.ingress = IngressState::default();
        self.backoff.reset();
        self.attempt = 0;
        self.fatal = self.routes.is_empty();
        if self.fatal {
            self.link_state(ConnectionState::Disconnected);
        } else {
            self.link_state(ConnectionState::Connecting);
        }
        true
    }

    /// Gives up for good: the UI shows `state`, the owner learns `failure`.
    fn give_up(&mut self, failure: LinkFailure, state: ConnectionState) {
        self.fatal = true;
        self.control
            .failure
            .store(LinkFailure::to_raw(Some(failure)), Ordering::Release);
        self.link_state(state);
    }

    /// A link-local message for the UI (connection states, offline answers); a full queue
    /// drops it.
    /// The link's own state: the UI's connection banner and, for the settings, `HubLink`
    /// (P6.1.1).
    fn link_state(&self, state: ConnectionState) {
        self.to_ui(ServerMsg::HubLink(state));
        self.to_ui(ServerMsg::ConnectionState(state));
    }

    fn to_ui(&self, msg: ServerMsg) {
        let _ = self.deliver(msg);
    }

    /// Hands a message to the UI. `false`: the UI queue was full and the message is lost.
    fn deliver(&self, msg: ServerMsg) -> bool {
        match self.ui.send(msg) {
            Ok(()) | Err(SendError::Closed) => true,
            Err(SendError::Full) => {
                tracing::debug!("UI queue refused a hub message");
                false
            }
        }
    }

    /// UI messages while there is no hub: commands fail at once, the rest waits for the
    /// next session (the UI's own `Hello` is replaced by ours on every connect).
    fn drain_offline(&self) {
        while let Some(msg) = self.ui.try_recv() {
            match msg {
                ClientMsg::Command { id, .. } => self.to_ui(ServerMsg::CommandResult {
                    id,
                    outcome: CommandOutcome::Err {
                        code: "disconnected".into(),
                        message: "the hub is not reachable".into(),
                    },
                }),
                // a save fails at once, so the editor can save again later (review I3)
                ClientMsg::SaveHouse { base_revision, .. } => self.to_ui(ServerMsg::SaveResult {
                    base_revision,
                    outcome: floorlight_protocol::SaveOutcome::Failed {
                        message: "the hub is not reachable; save again".into(),
                    },
                }),
                _ => {}
            }
        }
    }

    async fn run(mut self) {
        self.link_state(ConnectionState::Connecting);
        while !self.wake.stopping() {
            self.take_new_routes();
            if self.fatal {
                // nothing to do but wait for new routes or the window to close
                tokio::select! {
                    () = self.wake.notified() => self.drain_offline(),
                    () = self.wake.stopped() => return,
                }
                continue;
            }
            // a request from before this attempt is fulfilled by the attempt itself
            if self.wake.take_reconnect() {
                self.prefer_direct();
            }
            let wake = self.wake.clone();
            let res = tokio::select! {
                r = self.connect_any() => r,
                () = wake.stopped() => return,
            };
            match res {
                Ok((socket, i)) => {
                    self.backoff.reset();
                    self.attempt = 0;
                    self.next = i;
                    tracing::info!(hub = %self.routes[i].describe(), "connected to the hub");
                    self.to_ui(ServerMsg::HubLink(ConnectionState::Connected));
                    match socket {
                        Socket::Direct(ws) => self.session(ws, None).await,
                        Socket::Ingress(ws) => self.session(ws, Some(i)).await,
                    }
                    if self.fatal || self.wake.stopping() {
                        continue;
                    }
                }
                Err(ConnectError::Refused(msg)) => {
                    tracing::error!(%msg, "the hub refused this device");
                    self.give_up(LinkFailure::Refused, ConnectionState::AuthFailed);
                    continue;
                }
                Err(ConnectError::CertificateChanged) => {
                    tracing::error!(
                        "the hub's certificate changed; pair this device again (ADR 0037)"
                    );
                    self.give_up(
                        LinkFailure::CertificateChanged,
                        ConnectionState::CertificateChanged,
                    );
                    continue;
                }
                Err(ConnectError::Other(e)) => {
                    tracing::warn!(error = %e, "cannot reach the hub");
                }
            }
            self.attempt += 1;
            let delay = self.backoff.next_delay_ms();
            self.link_state(ConnectionState::Reconnecting {
                attempt: self.attempt,
                retry_in_ms: u32::try_from(delay).unwrap_or(u32::MAX),
            });
            let until = tokio::time::Instant::now() + Duration::from_millis(delay);
            loop {
                tokio::select! {
                    () = tokio::time::sleep_until(until) => break,
                    () = self.wake.notified() => {
                        self.drain_offline();
                        if self.wake.take_reconnect() {
                            self.prefer_direct();
                            break;
                        }
                    }
                    () = self.wake.stopped() => return,
                }
            }
        }
    }

    /// A direct attempt's timeout: short while a live ingress route can take over (E9).
    fn direct_timeout(&self) -> Duration {
        let fallback = self
            .routes
            .iter()
            .zip(&self.dead)
            .any(|(r, dead)| !dead && matches!(r, Route::Ingress(_)));
        if fallback {
            self.liveness.direct_fallback.min(CONNECT_TIMEOUT)
        } else {
            CONNECT_TIMEOUT
        }
    }

    /// A reconnect was asked for (the app back from the background, ADR 0071): start at
    /// the first live direct route, even if the last session went through ingress, so a
    /// phone at home is back on the faster LAN path (owner decision E9, review phase-13 M2).
    fn prefer_direct(&mut self) {
        if let Some(i) = self
            .routes
            .iter()
            .zip(&self.dead)
            .position(|(r, dead)| !dead && matches!(r, Route::Direct(_)))
        {
            self.next = i;
        }
    }

    /// Tries every live route, the last good one first.
    async fn connect_any(&mut self) -> Result<(Socket, usize), ConnectError> {
        let n = self.routes.len();
        let mut last = ConnectError::Other("no route to the hub".into());
        for k in 0..n {
            let i = (self.next + k) % n;
            if self.dead[i] {
                continue;
            }
            let route = self.routes[i].clone();
            let res = match &route {
                Route::Direct(c) => {
                    connect(&c.target, &c.token, c.fingerprint, self.direct_timeout())
                        .await
                        .map(Socket::Direct)
                }
                Route::Ingress(r) => self.connect_ingress(r).await.map(Socket::Ingress),
            };
            match res {
                Ok(s) => return Ok((s, i)),
                Err(e @ (ConnectError::Refused(_) | ConnectError::CertificateChanged)) => {
                    tracing::warn!(route = %route.describe(), "route refused for good");
                    self.dead[i] = true;
                    last = e;
                }
                Err(ConnectError::Other(m)) => {
                    tracing::debug!(route = %route.describe(), error = %m, "route failed");
                    if !matches!(
                        last,
                        ConnectError::Refused(_) | ConnectError::CertificateChanged
                    ) {
                        last = ConnectError::Other(m);
                    }
                }
            }
        }
        // fatal only when every route refused for good; otherwise retry with backoff
        if self.dead.iter().all(|d| *d) {
            return Err(match last {
                ConnectError::Other(_) => ConnectError::Refused("every route refused".into()),
                e => e,
            });
        }
        Err(match last {
            ConnectError::Other(m) => ConnectError::Other(m),
            _ => ConnectError::Other("no route to the hub works right now".into()),
        })
    }

    /// A fresh access token for the ingress route (refreshed through HA's login flow
    /// when the cached one is about to expire).
    async fn ingress_access(&mut self, r: &IngressRoute) -> Result<String, ConnectError> {
        let (token, until) = access_token(self.ingress.access.clone(), r).await?;
        self.ingress.access = Some((token.clone(), until));
        Ok(token)
    }

    fn ingress_tls(
        r: &IngressRoute,
    ) -> Result<floorlight_ha::tokio_transport::TlsConfig, ConnectError> {
        floorlight_ha::tokio_transport::tls_config(r.ca_pem.as_deref())
            .map_err(|e| ConnectError::Other(e.to_string()))
    }

    async fn connect_ingress(
        &mut self,
        r: &IngressRoute,
    ) -> Result<floorlight_ha::tokio_transport::HaSocket, ConnectError> {
        use crate::ingress::{IngressError, base_url, connect_hub, open_session};
        let map = |e: IngressError| match e {
            IngressError::Refused(m) => ConnectError::Refused(m),
            e => ConnectError::Other(e.to_string()),
        };
        let base = base_url(&r.ha_url).map_err(map)?;
        let tls = Self::ingress_tls(r)?;
        // a kept session first; a refused one is replaced once
        for fresh in [false, true] {
            let session = match (&self.ingress.session, fresh) {
                (Some(s), false) => s.clone(),
                _ => {
                    let access = self.ingress_access(r).await?;
                    let slug: Option<String> = r
                        .slug
                        .clone()
                        .or_else(|| self.ingress.session.as_ref().map(|s| s.slug.clone()));
                    let slug = slug.as_deref();
                    let s = match open_session(&base, &access, slug, &tls).await {
                        Err(IngressError::Refused(_)) => {
                            // the cached access token may be stale: refresh once
                            self.ingress.access = None;
                            let access = self.ingress_access(r).await?;
                            open_session(&base, &access, slug, &tls)
                                .await
                                .map_err(map)?
                        }
                        other => other.map_err(map)?,
                    };
                    self.ingress.session = Some(s.clone());
                    s
                }
            };
            match connect_hub(&base, &session, &tls).await {
                Ok(ws) => return Ok(ws),
                Err(IngressError::Refused(_)) if !fresh => {
                    self.ingress.session = None;
                }
                Err(e) => {
                    // the proxy refusing a brand-new session is not the device's fault
                    return Err(ConnectError::Other(e.to_string()));
                }
            }
        }
        Err(ConnectError::Other("no ingress session".into()))
    }

    /// One connected session until the socket closes. `ingress`: the index of the ingress
    /// route the socket came through (it identifies the device and keeps the session).
    async fn session<S>(&mut self, ws: WebSocketStream<S>, ingress: Option<usize>)
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    {
        let (mut sink, mut stream) = ws.split();
        let hello = encode(&ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        });
        if sink.send(Message::Binary(hello.into())).await.is_err() {
            return;
        }
        // through ingress the hub knows the HA user, not the device: name it (ADR 0054)
        if let Some(Route::Ingress(r)) = ingress.and_then(|i| self.routes.get(i)) {
            let identify = encode(&ClientMsg::Identify {
                browser: r.device,
                agent: r.agent.as_str().into(),
            });
            if sink.send(Message::Binary(identify.into())).await.is_err() {
                return;
            }
        }
        let mut ping = tokio::time::interval(self.liveness.ping_every);
        ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let keep_every = self.liveness.session_keep;
        let mut keep =
            tokio::time::interval_at(tokio::time::Instant::now() + keep_every, keep_every);
        keep.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut keeping: Option<KeepFuture> = None;
        let mut last_seen = tokio::time::Instant::now();
        loop {
            tokio::select! {
                _ = keep.tick(), if ingress.is_some() && keeping.is_none() => {
                    let route = ingress.and_then(|i| self.routes.get(i)).cloned();
                    let Some((Route::Ingress(r), Some(session))) =
                        route.map(|r| (r, self.ingress.session.clone()))
                    else {
                        tracing::warn!("no ingress session to keep; reconnecting");
                        let _ = sink.close().await;
                        return;
                    };
                    keeping = Some(Box::pin(keep_alive(r, session, self.ingress.access.clone())));
                }
                out = async {
                    match keeping.as_mut() {
                        Some(f) => f.await,
                        None => std::future::pending().await,
                    }
                }, if keeping.is_some() => {
                    keeping = None;
                    if let Some(a) = out.access {
                        self.ingress.access = Some(a);
                    }
                    if !out.alive {
                        self.ingress.session = None;
                        tracing::warn!("Home Assistant dropped the ingress session; reconnecting");
                        let _ = sink.close().await;
                        return;
                    }
                }
                _ = ping.tick() => {
                    if last_seen.elapsed() > self.liveness.timeout {
                        tracing::warn!("the hub stopped answering; reconnecting");
                        return;
                    }
                    // a send into a dead connection may block: bound it by the timeout
                    let sent = tokio::time::timeout(
                        self.liveness.timeout,
                        sink.send(Message::Ping(Vec::new().into())),
                    )
                    .await;
                    if !matches!(sent, Ok(Ok(()))) {
                        return;
                    }
                }
                frame = stream.next() => match frame.inspect(|f| if f.is_ok() { last_seen = tokio::time::Instant::now(); }) {
                    Some(Ok(Message::Binary(b))) => match decode::<ServerMsg>(&b) {
                        Ok(ServerMsg::Hello { error: Some(e), .. }) => {
                            tracing::error!(error = %e, "the hub speaks another protocol version");
                            self.fatal = true;
                            self.to_ui(ServerMsg::Hello { version: PROTOCOL_VERSION, error: Some(e) });
                            self.link_state(ConnectionState::Disconnected);
                            return;
                        }
                        Ok(msg) => {
                            // a lost message leaves the replica wrong: drop the session, so
                            // the reconnect brings a fresh snapshot and house (review M2)
                            if !self.deliver(msg) {
                                tracing::warn!("the UI fell behind; reconnecting to resync");
                                let _ = sink.close().await;
                                return;
                            }
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "undecodable frame from the hub");
                            return;
                        }
                    },
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                    Some(Ok(_)) => {}
                },
                () = self.wake.notified() => {
                    if self.wake.take_reconnect() {
                        tracing::info!("reconnecting to the hub on request");
                        self.prefer_direct();
                        let _ = tokio::time::timeout(Duration::from_millis(500), sink.close()).await;
                        return;
                    }
                    while let Some(msg) = self.ui.try_recv() {
                        if matches!(msg, ClientMsg::Hello { .. }) {
                            continue;
                        }
                        if sink.send(Message::Binary(encode(&msg).into())).await.is_err() {
                            return;
                        }
                    }
                }
                () = self.wake.stopped() => {
                    let _ = sink.close().await;
                    return;
                }
            }
        }
    }
}
