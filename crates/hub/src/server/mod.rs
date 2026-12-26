//! The axum glue: HTTP routes and the `/ws` protocol endpoint (feature `server`).
//!
//! The axum tasks never touch the [`Core`](floorlight_core::Core): every connection talks
//! to the I/O loop through a [`HubHandle`] (plan D1). The I/O loop owns the
//! [`Fanout`](crate::fanout::Fanout) and hands each session a [`RemoteOutlet`], a bounded
//! queue that the connection's writer drains onto the socket.
//!
//! The WebSocket upgrade is done by hand with `tokio-tungstenite` 0.30 on the hyper
//! upgrade: axum's `ws` feature would pull a second tungstenite major (ADR 0031 addendum 9).

mod http;
mod ingress;
pub mod listener;
pub mod tls;
pub mod web_api;
pub mod web_assets;

pub use crate::fanout::Transport;
pub use http::SECRET_HEADER;
pub use ingress::{INGRESS_DEVICE, IngressConfig, SUPERVISOR_PROXY, ingress_index, serve_ingress};
pub use listener::ConnInfo;
pub use tls::HubCert;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use floorlight_core::SendError;
use floorlight_protocol::{
    ClientMsg, DeviceId, PairRequest, PairResponse, Role, ServerMsg, decode, encode,
};
use futures_util::{SinkExt, StreamExt};
use hyper_util::rt::TokioIo;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role as WsRole, WebSocketConfig};

use crate::fanout::{Outlet, SESSION_QUEUE, SessionId};
use crate::pairing::{Code, PairError};

/// The default hub port (SPEC §8.2).
pub const HUB_PORT: u16 = 7420;

/// The largest client message, except `SaveHouse`.
pub const MAX_FRAME_BYTES: usize = 1024 * 1024;

/// The largest `SaveHouse` message (a whole house document), also the bound for the other
/// large uploads (`ImportBundle`, `PutAsset`).
pub const MAX_SAVE_BYTES: usize = 16 * 1024 * 1024;

/// Home Assistant's add-on ingress passes WebSocket messages up to this size on every hop
/// (HA core `hassio/ingress.py` and the Supervisor's `api/ingress.py`:
/// `MAX_WEBSOCKET_MESSAGE_SIZE = 16 MiB`, checked 2026-12-13). A client message larger
/// than this never reaches an add-on hub.
pub const HA_INGRESS_MAX_MSG: usize = 16 * 1024 * 1024;

/// A remote session that cannot take a frame for this long is closed (review focus 4).
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(30);

/// How often the hub pings each remote session and sends it a `Heartbeat`.
pub const HEARTBEAT: Duration = Duration::from_secs(10);

/// A remote session that sends nothing (not even a pong) for this long is closed
/// (review I6, review focus 4).
pub const READ_TIMEOUT: Duration = Duration::from_secs(30);

static HEARTBEAT_MS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(HEARTBEAT.as_millis() as u64);
static READ_TIMEOUT_MS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(READ_TIMEOUT.as_millis() as u64);

/// Changes the liveness timings for the whole process (tests shorten them).
pub fn set_liveness(heartbeat: Duration, read_timeout: Duration) {
    use std::sync::atomic::Ordering::Relaxed;
    HEARTBEAT_MS.store(heartbeat.as_millis() as u64, Relaxed);
    READ_TIMEOUT_MS.store(read_timeout.as_millis() as u64, Relaxed);
}

fn liveness() -> (Duration, Duration) {
    use std::sync::atomic::Ordering::Relaxed;
    (
        Duration::from_millis(HEARTBEAT_MS.load(Relaxed).max(1)),
        Duration::from_millis(READ_TIMEOUT_MS.load(Relaxed).max(1)),
    )
}

/// Events from the connection tasks to the I/O loop.
pub enum HubEvent {
    /// A new authenticated connection; the I/O loop opens a session and answers with its
    /// id.
    Open {
        role: Role,
        device: DeviceId,
        transport: Transport,
        /// The HA user's display name on an HA panel (ingress) session (ADR 0054).
        ingress_user: Option<String>,
        outlet: RemoteOutlet,
        reply: oneshot::Sender<SessionId>,
    },
    /// Which device (and role) a bearer token or cookie belongs to.
    Auth {
        token: String,
        reply: oneshot::Sender<Option<(DeviceId, Role)>>,
    },
    /// `POST /pair`. `cert_fp` is, for a native client, the fingerprint of the
    /// certificate this connection was served with (all zeros over plain HTTP), which its
    /// required `fp_proof` must match; `None` for the browser form (no proof).
    Pair {
        req: PairRequest,
        cert_fp: Option<[u8; 32]>,
        reply: oneshot::Sender<Result<PairResponse, PairError>>,
    },
    /// `POST /local/code` from the `floorlight hub pair` command.
    IssueCode {
        role: Role,
        reply: oneshot::Sender<Code>,
    },
    /// The role of the HA user `user` who opened the add-on panel (ingress, P8.13.2).
    IngressRole {
        user: String,
        reply: oneshot::Sender<Role>,
    },
    /// `GET /api/house`: the current house file (P8.H.1); `None` without a house.
    GetHouse {
        reply: oneshot::Sender<Option<String>>,
    },
    /// `PUT /api/house` from an admin device: replace the house (P8.H.1). `Ok` carries
    /// the new revision; every session gets the new house.
    PutHouse {
        doc: String,
        reply: oneshot::Sender<Result<u64, HouseApiError>>,
    },
    /// A decoded client message.
    Msg { session: SessionId, msg: ClientMsg },
    /// The connection ended.
    Closed { session: SessionId },
}

/// Why `PUT /api/house` refused a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HouseApiError {
    /// It does not parse or its geometry is invalid (HTTP 400).
    Invalid(String),
    /// The hub could not store it, or has no house (HTTP 500).
    Failed(String),
}

/// The largest house a `PUT /api/house` accepts (P8.H.1).
pub const HOUSE_API_MAX: usize = 4 * 1024 * 1024;

/// The connection tasks' side of the channel to the I/O loop.
#[derive(Clone)]
pub struct HubHandle {
    tx: mpsc::Sender<HubEvent>,
}

impl HubHandle {
    /// Asks the I/O loop and waits for its answer; `None` if it is gone.
    async fn ask<T>(&self, ev: impl FnOnce(oneshot::Sender<T>) -> HubEvent) -> Option<T> {
        let (tx, rx) = oneshot::channel();
        self.tx.send(ev(tx)).await.ok()?;
        rx.await.ok()
    }

    async fn authenticate(&self, token: String) -> Option<(DeviceId, Role)> {
        self.ask(|reply| HubEvent::Auth { token, reply })
            .await
            .flatten()
    }

    async fn get_house(&self) -> Option<String> {
        self.ask(|reply| HubEvent::GetHouse { reply })
            .await
            .flatten()
    }

    async fn put_house(&self, doc: String) -> Option<Result<u64, HouseApiError>> {
        self.ask(|reply| HubEvent::PutHouse { doc, reply }).await
    }

    async fn ingress_role(&self, user: String) -> Option<Role> {
        self.ask(|reply| HubEvent::IngressRole { user, reply })
            .await
    }
}

/// Events waiting for the I/O loop before connection readers pause.
const EVENT_QUEUE: usize = 1024;

/// Creates the channel between the connection tasks and the I/O loop.
pub fn channel() -> (HubHandle, mpsc::Receiver<HubEvent>) {
    let (tx, rx) = mpsc::channel(EVENT_QUEUE);
    (HubHandle { tx }, rx)
}

/// A session's bounded outgoing queue (capacity [`SESSION_QUEUE`]).
pub struct RemoteOutlet(mpsc::Sender<ServerMsg>);

impl Outlet for RemoteOutlet {
    fn try_send(&mut self, msg: ServerMsg) -> Result<(), SendError> {
        self.0.try_send(msg).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => SendError::Full,
            mpsc::error::TrySendError::Closed(_) => SendError::Closed,
        })
    }
}

/// How the hub listens.
pub struct ServerConfig {
    /// Already bound, so the caller knows the port before the server runs.
    pub listener: std::net::TcpListener,
    /// The content of `hub/cli.secret`: `POST /local/code` needs it in
    /// `X-Floorlight-Secret`, so only the hub's OS user can mint codes (plan D6).
    pub cli_secret: String,
    /// The certificate for TLS on the same port; `None` serves plain HTTP only.
    pub tls: Option<HubCert>,
    /// The `web` hub setting: serve the browser client and its pairing form.
    pub web: WebSwitch,
}

/// The `web` hub setting as the server sees it; the I/O loop flips it when an admin
/// changes the setting (review M4). The default is on.
#[derive(Clone, Debug)]
pub struct WebSwitch(Arc<std::sync::atomic::AtomicBool>);

impl Default for WebSwitch {
    fn default() -> Self {
        Self::new(true)
    }
}

impl WebSwitch {
    pub fn new(on: bool) -> Self {
        Self(Arc::new(std::sync::atomic::AtomicBool::new(on)))
    }

    pub fn set(&self, on: bool) {
        self.0.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn is_on(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }
}

#[derive(Clone)]
struct AppState {
    hub: HubHandle,
    cli_secret: Arc<str>,
    web: WebSwitch,
    /// The certificate this server presents (`None`: plain HTTP only).
    fingerprint: Option<[u8; 32]>,
}

/// Runs the hub's HTTP server until the I/O loop goes away.
pub async fn serve(cfg: ServerConfig, hub: HubHandle) -> std::io::Result<()> {
    cfg.listener.set_nonblocking(true)?;
    let listener = tokio::net::TcpListener::from_std(cfg.listener)?;
    let tls = match &cfg.tls {
        Some(cert) => {
            let config = cert
                .server_config()
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            Some((tokio_rustls::TlsAcceptor::from(config), cert.fingerprint()))
        }
        None => None,
    };
    let app = router(AppState {
        hub: hub.clone(),
        cli_secret: cfg.cli_secret.into(),
        web: cfg.web,
        fingerprint: tls.as_ref().map(|(_, fp)| *fp),
    });
    let closed = hub.tx.clone();
    listener::accept_loop(listener, tls, app, async move { closed.closed().await }).await;
    Ok(())
}

fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/ws", get(ws_upgrade))
        .route("/ws/web", get(ws_web_upgrade))
        .route("/", get(http::root))
        .route("/auth", get(http::auth))
        .route("/pair", post(http::pair).get(http::pair_page))
        .route("/fonts/{name}", get(http::font))
        .route("/local/code", post(http::local_code))
        .route(
            "/api/house",
            get(api_house_get)
                .put(api_house_put)
                .layer(axum::extract::DefaultBodyLimit::max(HOUSE_API_MAX)),
        )
        .route(
            "/api/web/geometry",
            get(api_web_geometry_get)
                .post(api_web_geometry_post)
                .layer(axum::extract::DefaultBodyLimit::max(HOUSE_API_MAX)),
        )
        .route("/api/web/presets", get(api_web_presets))
        .fallback(get(http::asset))
        .layer(axum::extract::DefaultBodyLimit::max(http::MAX_BODY))
        .with_state(state)
}

fn header_has(headers: &HeaderMap, name: header::HeaderName, token: &str) -> bool {
    headers
        .get_all(name)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|t| t.trim().eq_ignore_ascii_case(token))
}

impl Transport {
    /// How a request reached the hub (review focus 3):
    /// - `secure`: TLS on this connection, or a loopback peer (a proxy on the hub
    ///   machine) that says `X-Forwarded-Proto: https`;
    /// - `local`: a loopback peer **without** `X-Forwarded-For` (not proxied).
    ///
    /// Forwarding headers from any other peer are ignored: anyone can send them.
    pub fn of(tls: bool, peer: std::net::IpAddr, headers: &HeaderMap) -> Self {
        let loopback = peer.is_loopback()
            || matches!(peer, std::net::IpAddr::V6(v6) if v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()));
        let forwarded = headers.contains_key("x-forwarded-for");
        let proxied_https = headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("https"));
        Self {
            secure: tls || (loopback && proxied_https),
            local: loopback && !forwarded,
        }
    }
}

/// Whether a browser's `Origin` is exactly the hub as the browser reached it:
/// `http(s)://<Host>`, with the scheme the connection (or the proxy in front) used.
pub(crate) fn same_origin(origin: &HeaderValue, host: Option<&HeaderValue>, secure: bool) -> bool {
    let (Ok(origin), Some(Ok(host))) = (origin.to_str(), host.map(HeaderValue::to_str)) else {
        return false;
    };
    let scheme = if secure { "https" } else { "http" };
    origin
        .strip_prefix(scheme)
        .and_then(|o| o.strip_prefix("://"))
        .is_some_and(|o| !host.is_empty() && o.eq_ignore_ascii_case(host))
}

/// `GET /api/house` with any device token: the house as RON text (P8.H.1). Bearer only,
/// no cookie, so a page on another site cannot use a browser's pairing.
async fn api_house_get(State(st): State<AppState>, headers: HeaderMap) -> Response {
    let Some(token) = bearer(&headers).map(str::to_owned) else {
        return (
            StatusCode::UNAUTHORIZED,
            "send Authorization: Bearer <device token>",
        )
            .into_response();
    };
    if st.hub.authenticate(token).await.is_none() {
        return (StatusCode::UNAUTHORIZED, "unknown or revoked device").into_response();
    }
    match st.hub.get_house().await {
        Some(doc) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            doc,
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "this hub has no house").into_response(),
    }
}

/// `PUT /api/house` with an admin device token: replace the house (P8.H.1).
async fn api_house_put(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let Some(token) = bearer(&headers).map(str::to_owned) else {
        return (
            StatusCode::UNAUTHORIZED,
            "send Authorization: Bearer <device token>",
        )
            .into_response();
    };
    match st.hub.authenticate(token).await {
        None => return (StatusCode::UNAUTHORIZED, "unknown or revoked device").into_response(),
        Some((_, role)) if role != Role::Admin => {
            return (
                StatusCode::FORBIDDEN,
                "replacing the house needs an admin device",
            )
                .into_response();
        }
        Some(_) => {}
    }
    let Ok(doc) = String::from_utf8(body.to_vec()) else {
        return (StatusCode::BAD_REQUEST, "the house file must be UTF-8 text").into_response();
    };
    match st.hub.put_house(doc).await {
        Some(Ok(rev)) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            format!("{{\"rev\":{rev}}}"),
        )
            .into_response(),
        Some(Err(HouseApiError::Invalid(m))) => (StatusCode::BAD_REQUEST, m).into_response(),
        Some(Err(HouseApiError::Failed(m))) => {
            (StatusCode::INTERNAL_SERVER_ERROR, m).into_response()
        }
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The token from `Authorization: Bearer <token>`.
fn bearer(headers: &HeaderMap) -> Option<&str> {
    let v = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = v.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| token.trim())
        .filter(|t| !t.is_empty())
}

async fn ws_upgrade(
    State(st): State<AppState>,
    axum::Extension(conn): axum::Extension<ConnInfo>,
    req: Request,
) -> Response {
    let headers = req.headers();
    let transport = Transport::of(conn.tls, conn.peer.ip(), headers);
    let Some(key) = upgrade_key(headers) else {
        return (StatusCode::BAD_REQUEST, "expected a WebSocket upgrade").into_response();
    };
    let token = match headers.get(header::ORIGIN) {
        // a browser (review focus 1): only pages of this very origin may connect, so a
        // page elsewhere cannot use the owner's cookie (cross-site WebSocket hijacking)
        Some(origin) => {
            if !same_origin(origin, headers.get(header::HOST), transport.secure) {
                return (StatusCode::FORBIDDEN, "foreign origin").into_response();
            }
            http::cookie_token(headers).or_else(|| bearer(headers))
        }
        // native clients send no Origin and always a bearer token
        None => bearer(headers),
    };
    let Some(token) = token.map(str::to_string) else {
        return (StatusCode::UNAUTHORIZED, "pair this device first").into_response();
    };
    let Some((device, role)) = st.hub.authenticate(token).await else {
        return (StatusCode::UNAUTHORIZED, "unknown or revoked device").into_response();
    };
    accept_upgrade(req, &key, role, device, transport, None, st.hub)
}

async fn ws_web_upgrade(
    State(st): State<AppState>,
    axum::Extension(conn): axum::Extension<ConnInfo>,
    req: Request,
) -> Response {
    if !st.web.is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let headers = req.headers();
    let transport = Transport::of(conn.tls, conn.peer.ip(), headers);
    let Some(key) = upgrade_key(headers) else {
        return (StatusCode::BAD_REQUEST, "expected a WebSocket upgrade").into_response();
    };
    let token = match headers.get(header::ORIGIN) {
        Some(origin) => {
            if !same_origin(origin, headers.get(header::HOST), transport.secure) {
                return (StatusCode::FORBIDDEN, "foreign origin").into_response();
            }
            http::cookie_token(headers).or_else(|| bearer(headers))
        }
        None => bearer(headers),
    };
    let Some(token) = token.map(str::to_string) else {
        return (StatusCode::UNAUTHORIZED, "pair this device first").into_response();
    };
    let Some((device, role)) = st.hub.authenticate(token).await else {
        return (StatusCode::UNAUTHORIZED, "unknown or revoked device").into_response();
    };
    web_api::accept_web_upgrade(req, &key, role, device, transport, None, st.hub)
}

async fn api_web_geometry_get(
    State(st): State<AppState>,
    axum::Extension(conn): axum::Extension<ConnInfo>,
    uri: axum::http::Uri,
    headers: HeaderMap,
) -> Response {
    if !st.web.is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let secure = Transport::of(conn.tls, conn.peer.ip(), &headers).secure;
    if let Err(e) = web_api::authenticate_web_http(&st.hub, &headers, secure).await {
        return e.into_response();
    }
    web_api::geometry_get_response(&st.hub, uri.query()).await
}

async fn api_web_geometry_post(
    State(st): State<AppState>,
    axum::Extension(conn): axum::Extension<ConnInfo>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if !st.web.is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let secure = Transport::of(conn.tls, conn.peer.ip(), &headers).secure;
    if let Err(e) = web_api::authenticate_web_http(&st.hub, &headers, secure).await {
        return e.into_response();
    }
    web_api::geometry_post_response(&body)
}

async fn api_web_presets(
    State(st): State<AppState>,
    axum::Extension(conn): axum::Extension<ConnInfo>,
    headers: HeaderMap,
) -> Response {
    if !st.web.is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let secure = Transport::of(conn.tls, conn.peer.ip(), &headers).secure;
    if let Err(e) = web_api::authenticate_web_http(&st.hub, &headers, secure).await {
        return e.into_response();
    }
    web_api::presets_response()
}

/// The client's `Sec-WebSocket-Key` when the request is a version-13 WebSocket upgrade.
fn upgrade_key(headers: &HeaderMap) -> Option<HeaderValue> {
    headers
        .get(header::SEC_WEBSOCKET_KEY)
        .filter(|_| {
            header_has(headers, header::UPGRADE, "websocket")
                && header_has(headers, header::CONNECTION, "upgrade")
                && headers
                    .get(header::SEC_WEBSOCKET_VERSION)
                    .is_some_and(|v| v == "13")
        })
        .cloned()
}

/// Answers an authenticated upgrade with `101` and runs the session on the upgraded
/// connection.
fn accept_upgrade(
    mut req: Request,
    key: &HeaderValue,
    role: Role,
    device: DeviceId,
    transport: Transport,
    ingress_user: Option<String>,
    hub: HubHandle,
) -> Response {
    let accept = derive_accept_key(key.as_bytes());
    let upgrade = hyper::upgrade::on(&mut req);
    tokio::spawn(async move {
        match upgrade.await {
            Ok(io) => {
                let config = WebSocketConfig::default()
                    .max_message_size(Some(MAX_SAVE_BYTES))
                    .max_frame_size(Some(MAX_SAVE_BYTES));
                let ws = WebSocketStream::from_raw_socket(
                    TokioIo::new(io),
                    WsRole::Server,
                    Some(config),
                )
                .await;
                run_session(ws, role, device, transport, ingress_user, hub).await;
            }
            Err(e) => tracing::debug!(error = %e, "WebSocket upgrade failed"),
        }
    });
    let mut res = Response::new(Body::empty());
    *res.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    let h = res.headers_mut();
    h.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
    h.insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
    if let Ok(v) = HeaderValue::from_str(&accept) {
        h.insert(header::SEC_WEBSOCKET_ACCEPT, v);
    }
    res
}

/// Decodes one binary frame; `None` closes the session (garbage, or too large for its kind).
fn decode_frame(bytes: &[u8]) -> Option<ClientMsg> {
    let msg = match decode::<ClientMsg>(bytes) {
        Ok(m) => m,
        Err(e) => {
            tracing::info!(error = %e, "undecodable client frame; closing the session");
            return None;
        }
    };
    // the house save and the uploads (bundles, floor plans ≤ 8 MiB) may use the whole
    // message limit (owner decision E6: a plan above 1 MiB closed the session)
    let large_ok = matches!(
        msg,
        ClientMsg::SaveHouse { .. } | ClientMsg::ImportBundle { .. } | ClientMsg::PutAsset { .. }
    );
    if bytes.len() > MAX_FRAME_BYTES && !large_ok {
        tracing::info!(
            bytes = bytes.len(),
            "oversized client frame; closing the session"
        );
        return None;
    }
    Some(msg)
}

async fn run_session<S>(
    ws: WebSocketStream<S>,
    role: Role,
    device: DeviceId,
    transport: Transport,
    ingress_user: Option<String>,
    hub: HubHandle,
) where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let (out_tx, mut out_rx) = mpsc::channel(SESSION_QUEUE);
    let (reply, id) = oneshot::channel();
    let open = HubEvent::Open {
        role,
        device,
        transport,
        ingress_user,
        outlet: RemoteOutlet(out_tx),
        reply,
    };
    if hub.tx.send(open).await.is_err() {
        return;
    }
    let Ok(session) = id.await else { return };
    let (mut sink, mut stream) = ws.split();
    let (heartbeat, read_timeout) = liveness();
    let writer = async {
        let mut beat = tokio::time::interval(heartbeat);
        beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        beat.tick().await;
        let heartbeat_frame = encode(&ServerMsg::Heartbeat);
        loop {
            // ends when the fan-out closes the session (its outlet is dropped) after
            // draining
            let frames = tokio::select! {
                msg = out_rx.recv() => match msg {
                    Some(msg) => [Some(Message::Binary(encode(&msg).into())), None],
                    None => break,
                },
                // a ping for native clients (and the pong that proves the peer reads),
                // a Heartbeat for browsers, which cannot see pings (review I6)
                _ = beat.tick() => [
                    Some(Message::Ping(Default::default())),
                    Some(Message::Binary(heartbeat_frame.clone().into())),
                ],
            };
            for frame in frames.into_iter().flatten() {
                match tokio::time::timeout(WRITE_TIMEOUT, sink.send(frame)).await {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => {
                        tracing::debug!(session = session.0, error = %e, "send failed");
                        return;
                    }
                    Err(_) => {
                        tracing::info!(session = session.0, "client stalled; closing the session");
                        return;
                    }
                }
            }
        }
        let _ = tokio::time::timeout(Duration::from_secs(1), sink.close()).await;
    };
    let reader = async {
        loop {
            let frame = match tokio::time::timeout(read_timeout, stream.next()).await {
                Ok(Some(frame)) => frame,
                Ok(None) => return,
                Err(_) => {
                    tracing::info!(session = session.0, "client silent; closing the session");
                    return;
                }
            };
            let msg = match frame {
                Ok(Message::Binary(bytes)) => match decode_frame(&bytes) {
                    Some(m) => m,
                    None => return,
                },
                Ok(Message::Ping(_) | Message::Pong(_)) => continue,
                Ok(Message::Close(_)) => return,
                Ok(Message::Text(_) | Message::Frame(_)) => {
                    tracing::info!(session = session.0, "non-binary frame; closing the session");
                    return;
                }
                Err(e) => {
                    tracing::debug!(session = session.0, error = %e, "receive failed");
                    return;
                }
            };
            if hub.tx.send(HubEvent::Msg { session, msg }).await.is_err() {
                return;
            }
        }
    };
    tokio::select! {
        () = writer => {}
        () = reader => {}
    }
    let _ = hub.tx.send(HubEvent::Closed { session }).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bearer_is_parsed() {
        let mut h = HeaderMap::new();
        assert_eq!(bearer(&h), None);
        h.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer abc"),
        );
        assert_eq!(bearer(&h), Some("abc"));
        h.insert(header::AUTHORIZATION, HeaderValue::from_static("Basic abc"));
        assert_eq!(bearer(&h), None);
        h.insert(header::AUTHORIZATION, HeaderValue::from_static("bearer  "));
        assert_eq!(bearer(&h), None);
    }

    #[test]
    fn oversized_frames_are_refused_unless_they_save_the_house() {
        let big = vec![0u8; MAX_FRAME_BYTES + 1];
        assert_eq!(decode_frame(&big), None, "a 1 MiB+ hello is refused");
        let save = encode(&ClientMsg::SaveHouse {
            base_revision: 1,
            doc: "x".repeat(MAX_FRAME_BYTES + 1).into(),
        });
        assert!(matches!(
            decode_frame(&save),
            Some(ClientMsg::SaveHouse { .. })
        ));
        assert_eq!(decode_frame(&[0xff, 0xff]), None);
    }

    #[test]
    fn a_two_mib_bundle_import_keeps_the_session() {
        let bundle = encode(&ClientMsg::ImportBundle {
            bytes: vec![7u8; 2 << 20],
            with_secrets: false,
            apply: false,
        });
        assert!(matches!(
            decode_frame(&bundle),
            Some(ClientMsg::ImportBundle { .. })
        ));
        // the upload limit leaves room for the frame's own bytes
        let max = encode(&ClientMsg::ImportBundle {
            bytes: vec![7u8; floorlight_protocol::MAX_UPLOAD_BYTES],
            with_secrets: true,
            apply: true,
        });
        assert!(max.len() <= MAX_SAVE_BYTES);
    }

    /// Owner decision E6 (2026-12-13): a floor-plan upload up to `ASSET_MAX_UPLOAD` (8 MiB)
    /// is one frame; it closed the session above 1 MiB. Home Assistant's ingress passes
    /// WebSocket messages up to 16 MiB, so the hub's own limit was the real one.
    #[test]
    fn a_large_floor_plan_upload_keeps_the_session() {
        let plan = encode(&ClientMsg::PutAsset {
            req: 1,
            name: "plan.png".into(),
            bytes: vec![7u8; 2 << 20],
        });
        assert!(matches!(
            decode_frame(&plan),
            Some(ClientMsg::PutAsset { .. })
        ));
        let max = encode(&ClientMsg::PutAsset {
            req: u32::MAX,
            name: "x".repeat(255).into(),
            bytes: vec![7u8; floorlight_protocol::ASSET_MAX_UPLOAD],
        });
        assert!(max.len() <= MAX_SAVE_BYTES);
        assert!(
            max.len() <= HA_INGRESS_MAX_MSG,
            "fits Home Assistant's ingress"
        );
        // other requests keep the 1 MiB limit
        let command = encode(&ClientMsg::GetHistory {
            entities: vec![floorlight_protocol::EntityRef::new(
                floorlight_protocol::SourceId(0),
                &"x".repeat(MAX_FRAME_BYTES + 1),
            )],
        });
        assert_eq!(decode_frame(&command), None);
    }
}
