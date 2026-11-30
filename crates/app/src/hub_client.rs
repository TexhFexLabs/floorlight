//! The client role (P3.2.1): a UI whose core is on a hub. [`HubLink`] is the I/O thread
//! for this role. It has no `Core` and no HA client; it bridges the hub's WebSocket and
//! the in-process [`ServerEnd`], over TLS pinned to the hub's certificate (ADR 0037).
//!
//! Losing the hub behaves like losing HA (ADR 0010): the UI gets
//! `ConnectionState::Reconnecting` with the HA backoff (1 s → 30 s ±20 %), so it shows the
//! same banner and greyed-out states. A protocol mismatch or a refused token stops the link
//! with a clear message instead of retrying.

use std::sync::Arc;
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

use crate::io_thread::IoWake;

/// Connecting (TCP, TLS, upgrade) must finish within this time.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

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
    tokio::time::timeout(CONNECT_TIMEOUT, fut)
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

/// `floorlight pair` (no window): reads the hub's fingerprint, checks it against
/// `expected` or asks `confirm` with it (formatted as the hub prints it), then pairs and
/// stores `[hub]` in `credentials`. Nothing is sent before the fingerprint is accepted.
pub fn pair_headless(
    target: &HubTarget,
    code: &str,
    name: &str,
    expected: Option<[u8; 32]>,
    confirm: impl FnOnce(&str) -> bool,
    credentials: &std::path::Path,
) -> Result<floorlight_protocol::Role, String> {
    let fp = probe_fingerprint(target)?;
    let shown = floorlight_hub::pairing::format_fingerprint(&fp);
    match expected {
        Some(e) if e != fp => {
            return Err(format!(
                "the hub's certificate {shown} does not match the given fingerprint"
            ));
        }
        Some(_) => {}
        None if !confirm(&shown) => return Err("pairing cancelled".into()),
        None => {}
    }
    let res = pair(target, fp, code, name)?;
    crate::credentials::save_hub(
        credentials,
        &crate::credentials::HubCredentials {
            address: target.address(),
            token: res.token.to_string(),
            fingerprint: fp,
        },
    )
    .map_err(|e| e.to_string())?;
    Ok(res.role)
}

/// What the link connects with.
#[derive(Clone)]
pub struct LinkConfig {
    pub target: HubTarget,
    pub token: String,
    pub fingerprint: [u8; 32],
}

/// How the link notices a hub that went silent (a pulled cable leaves the TCP connection
/// open): it pings every `ping_every`; nothing received for `timeout` means lost.
#[derive(Clone, Copy, Debug)]
pub struct Liveness {
    pub ping_every: Duration,
    pub timeout: Duration,
}

impl Default for Liveness {
    fn default() -> Self {
        Self {
            ping_every: Duration::from_secs(5),
            timeout: Duration::from_secs(15),
        }
    }
}

/// The client role's I/O thread. Dropping it stops and joins the thread.
pub struct HubLink {
    handle: Option<JoinHandle<()>>,
    wake: Arc<IoWake>,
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
        let rt = runtime()?;
        let w = wake.clone();
        let handle = std::thread::Builder::new()
            .name("floorlight-hub-link".into())
            .spawn(move || rt.block_on(Link::new(cfg, server, w, liveness).run()))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            handle: Some(handle),
            wake,
        })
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

struct Link {
    cfg: LinkConfig,
    ui: ServerEnd,
    wake: Arc<IoWake>,
    backoff: Backoff,
    attempt: u32,
    liveness: Liveness,
    /// Stop retrying (version mismatch, refused token); the UI keeps the message.
    fatal: bool,
}

impl Link {
    fn new(cfg: LinkConfig, ui: ServerEnd, wake: Arc<IoWake>, liveness: Liveness) -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        Self {
            cfg,
            ui,
            wake,
            backoff: Backoff::new(seed),
            attempt: 0,
            liveness,
            fatal: false,
        }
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
            if self.fatal {
                // nothing to do but wait for the window to close
                tokio::select! {
                    () = self.wake.notified() => self.drain_offline(),
                    () = self.wake.stopped() => return,
                }
                continue;
            }
            let res = tokio::select! {
                r = connect(&self.cfg.target, &self.cfg.token, self.cfg.fingerprint) => r,
                () = self.wake.stopped() => return,
            };
            match res {
                Ok(ws) => {
                    self.backoff.reset();
                    self.attempt = 0;
                    tracing::info!(hub = %self.cfg.target.address(), "connected to the hub");
                    self.to_ui(ServerMsg::HubLink(ConnectionState::Connected));
                    self.session(ws).await;
                    if self.fatal || self.wake.stopping() {
                        continue;
                    }
                }
                Err(ConnectError::Refused(msg)) => {
                    tracing::error!(%msg, "the hub refused this device");
                    self.fatal = true;
                    self.link_state(ConnectionState::AuthFailed);
                    continue;
                }
                Err(ConnectError::CertificateChanged) => {
                    tracing::error!(
                        "the hub's certificate changed; pair this device again (ADR 0037)"
                    );
                    self.fatal = true;
                    self.link_state(ConnectionState::CertificateChanged);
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
                    () = self.wake.notified() => self.drain_offline(),
                    () = self.wake.stopped() => return,
                }
            }
        }
    }

    /// One connected session until the socket closes.
    async fn session(&mut self, ws: HubSocket) {
        let (mut sink, mut stream) = ws.split();
        let hello = encode(&ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        });
        if sink.send(Message::Binary(hello.into())).await.is_err() {
            return;
        }
        let mut ping = tokio::time::interval(self.liveness.ping_every);
        ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut last_seen = tokio::time::Instant::now();
        loop {
            tokio::select! {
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
