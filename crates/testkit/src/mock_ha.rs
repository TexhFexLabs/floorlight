//! A scriptable mock of the Home Assistant WebSocket API on `127.0.0.1`.
//!
//! One listener thread accepts clients; each client gets its own thread. Tests stay
//! synchronous. Supported: `auth`, `subscribe_entities` (compressed format), `get_config`,
//! `ping`, `call_service` (`turn_on` / `turn_off` / `toggle` mutate on/off state).

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};
use tungstenite::{Message, WebSocket};

use crate::scenario::{Faults, MockEntity, Scenario};

const POLL: Duration = Duration::from_millis(2);

/// A service call the mock received.
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceCall {
    pub domain: String,
    pub service: String,
    pub entity_id: String,
    pub data: Value,
}

struct Entity {
    state: String,
    attributes: Map<String, Value>,
    last_changed: f64,
}

struct Shared {
    token: String,
    ha_version: String,
    faults: Faults,
    entities: Mutex<BTreeMap<String, Entity>>,
    calls: Mutex<Vec<ServiceCall>>,
    /// Subscribed clients: subscription id and their outbound queue.
    subscribers: Mutex<Vec<(u64, Sender<String>)>>,
    connections: AtomicU32,
    kick_generation: AtomicU64,
    shutdown: AtomicBool,
    /// Plain HTTP routes on the same port (artwork, P4.2.1): path → response.
    http_routes: Mutex<BTreeMap<String, HttpRoute>>,
    /// Every HTTP request: path and `Authorization` header.
    http_requests: Mutex<Vec<(String, Option<String>)>>,
    /// `subscribe_events` subscriptions: event type, subscription id, outbound queue.
    event_subscribers: Mutex<Vec<(String, u64, Sender<String>)>>,
    /// The canned recorder history and the history requests seen (entity ids).
    history: Vec<(String, Vec<(f64, String)>)>,
    history_requests: Mutex<Vec<Vec<String>>>,
    /// The login flow (P6.2.1).
    auth: Mutex<AuthState>,
    users: Vec<crate::scenario::MockUser>,
    auth_list: Vec<(String, bool)>,
    tts_engines: Vec<(String, Vec<String>)>,
    access_ttl_s: u64,
    /// The add-on behind HA's ingress proxy (ADR 0072), once a test enables it.
    ingress: Mutex<Option<MockIngress>>,
    /// Ingress sessions issued and still valid.
    ingress_sessions: Mutex<Vec<String>>,
    /// `/ingress/validate_session` calls seen.
    ingress_validations: AtomicU32,
}

/// The floorlight add-on as HA's Supervisor exposes it through ingress (ADR 0072).
#[derive(Clone, Debug)]
pub struct MockIngress {
    /// The add-on slug (`<repo hash>_floorlight`).
    pub slug: String,
    /// The ingress token in `/api/hassio_ingress/<token>`.
    pub token: String,
    /// `host:port` of the add-on's ingress listener (the hub).
    pub upstream: String,
    /// The HA user the proxy forwards (`X-Remote-User-Id`).
    pub user_id: String,
    pub user_name: String,
}

/// Login flows, codes and tokens the mock issued (P6.2.1).
#[derive(Default)]
struct AuthState {
    next: u64,
    /// flow id → (user index once known, waiting for the MFA code)
    flows: BTreeMap<String, (Option<usize>, bool)>,
    codes: BTreeMap<String, usize>,
    access: Vec<String>,
    refresh: Vec<String>,
    /// `grant_type` of every `/auth/token` request.
    token_requests: Vec<String>,
}

/// A scripted HTTP response.
#[derive(Clone, Debug)]
pub struct HttpRoute {
    pub content_type: String,
    pub body: Vec<u8>,
    /// Waits this long before answering.
    pub delay_ms: u64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

impl Shared {
    /// Sets an entity's state (and attributes) and pushes a `c` diff to every subscriber.
    fn change(&self, entity_id: &str, state: Option<&str>, attrs: &Map<String, Value>) {
        let mut plus = Map::new();
        {
            let mut entities = lock(&self.entities);
            let e = entities
                .entry(entity_id.to_string())
                .or_insert_with(|| Entity {
                    state: String::new(),
                    attributes: Map::new(),
                    last_changed: 0.0,
                });
            if let Some(s) = state
                && s != e.state
            {
                e.state = s.to_string();
                e.last_changed = now_secs();
                plus.insert("s".into(), json!(s));
                plus.insert("lc".into(), json!(e.last_changed));
            }
            if !attrs.is_empty() {
                for (k, v) in attrs {
                    e.attributes.insert(k.clone(), v.clone());
                }
                plus.insert("a".into(), Value::Object(attrs.clone()));
                if !plus.contains_key("lc") {
                    plus.insert("lu".into(), json!(now_secs()));
                }
            }
        }
        if plus.is_empty() {
            return;
        }
        let diff = json!({ entity_id: { "+": plus } });
        lock(&self.subscribers).retain(|(sub, tx)| {
            tx.send(json!({"id": sub, "type": "event", "event": {"c": diff}}).to_string())
                .is_ok()
        });
    }

    fn full_state(&self) -> Value {
        let entities = lock(&self.entities);
        let a: Map<String, Value> = entities
            .iter()
            .map(|(id, e)| {
                (
                    id.clone(),
                    json!({"s": e.state, "a": e.attributes, "c": "01MOCK", "lc": e.last_changed}),
                )
            })
            .collect();
        json!({ "a": a })
    }
}

/// Starts mock Home Assistant servers.
pub struct MockHa;

impl MockHa {
    /// Binds `127.0.0.1:<free port>` and serves the scenario until the handle is dropped.
    pub fn start(scenario: Scenario) -> MockHaHandle {
        Self::start_with(scenario, None)
    }

    /// Like [`Self::start`], but serves `wss://` with the given PEM certificate chain and
    /// private key. The URL uses the host name `localhost`.
    pub fn start_tls(scenario: Scenario, cert_pem: &[u8], key_pem: &[u8]) -> MockHaHandle {
        use rustls::pki_types::pem::PemObject;
        use rustls::pki_types::{CertificateDer, PrivateKeyDer};
        let certs = CertificateDer::pem_slice_iter(cert_pem)
            .collect::<Result<Vec<_>, _>>()
            .expect("certificate PEM");
        let key = PrivateKeyDer::from_pem_slice(key_pem).expect("private key PEM");
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("TLS versions")
            .with_no_client_auth()
            .with_single_cert(certs, key)
            .expect("server certificate");
        Self::start_with(scenario, Some(Arc::new(config)))
    }

    fn start_with(scenario: Scenario, tls: Option<Arc<rustls::ServerConfig>>) -> MockHaHandle {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock HA");
        let port = listener.local_addr().expect("local addr").port();
        listener
            .set_nonblocking(true)
            .expect("nonblocking listener");

        let t = now_secs();
        let mut entities: BTreeMap<String, Entity> = scenario
            .entities
            .iter()
            .map(
                |MockEntity {
                     entity_id,
                     state,
                     attributes,
                 }| {
                    (
                        entity_id.clone(),
                        Entity {
                            state: state.clone(),
                            attributes: attributes.clone(),
                            last_changed: t,
                        },
                    )
                },
            )
            .collect();
        if let Some((id, _)) = scenario.noise.as_ref().and_then(|n| n.live.as_ref()) {
            entities.entry(id.clone()).or_insert_with(|| Entity {
                state: "21.0".into(),
                attributes: [("unit_of_measurement".to_string(), json!("°C"))]
                    .into_iter()
                    .collect(),
                last_changed: t,
            });
        }
        if let Some(noise) = &scenario.noise {
            for i in 0..noise.entity_count {
                entities.insert(
                    format!("{}{i}", noise.entity_prefix),
                    Entity {
                        state: "0".into(),
                        attributes: Map::new(),
                        last_changed: t,
                    },
                );
            }
        }
        let shared = Arc::new(Shared {
            token: scenario.token,
            ha_version: scenario.ha_version,
            faults: scenario.faults,
            entities: Mutex::new(entities),
            calls: Mutex::new(Vec::new()),
            subscribers: Mutex::new(Vec::new()),
            connections: AtomicU32::new(0),
            kick_generation: AtomicU64::new(0),
            shutdown: AtomicBool::new(false),
            http_routes: Mutex::new(BTreeMap::new()),
            http_requests: Mutex::new(Vec::new()),
            event_subscribers: Mutex::new(Vec::new()),
            history: scenario.history,
            history_requests: Mutex::new(Vec::new()),
            auth: Mutex::new(AuthState::default()),
            users: scenario.users,
            auth_list: scenario.auth_list,
            tts_engines: scenario.tts_engines,
            access_ttl_s: scenario.access_ttl_s,
            ingress: Mutex::new(None),
            ingress_sessions: Mutex::new(Vec::new()),
            ingress_validations: AtomicU32::new(0),
        });

        let mut threads = Vec::new();
        let s = shared.clone();
        let scheme = if tls.is_some() {
            "wss://localhost"
        } else {
            "ws://127.0.0.1"
        };
        threads.push(std::thread::spawn(move || {
            accept_loop(&listener, &s, tls.as_ref())
        }));
        if let Some((id, rate)) = scenario
            .noise
            .as_ref()
            .and_then(|n| n.live.clone())
            .filter(|(_, r)| *r > 0)
        {
            let s = shared.clone();
            threads.push(std::thread::spawn(move || {
                let period = Duration::from_secs_f64(1.0 / f64::from(rate));
                let start = Instant::now();
                // a reproducible random walk in 0.1 steps around 21.0
                let mut tenths: i64 = 210;
                let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
                let mut n: u64 = 1;
                while !s.shutdown.load(Ordering::Acquire) {
                    let due = start + period.mul_f64(n as f64);
                    let now = Instant::now();
                    if now < due {
                        std::thread::sleep((due - now).min(POLL * 5));
                        continue;
                    }
                    seed = seed
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1_442_695_040_888_963_407);
                    let up = (seed >> 63) == 1;
                    tenths = (tenths + if up { 1 } else { -1 }).clamp(150, 300);
                    let value = format!("{}.{}", tenths / 10, tenths % 10);
                    s.change(&id, Some(&value), &Map::new());
                    n += 1;
                }
            }));
        }
        if let Some(noise) = scenario
            .noise
            .filter(|n| n.changes_per_sec > 0 && n.entity_count > 0)
        {
            let s = shared.clone();
            threads.push(std::thread::spawn(move || {
                let period = Duration::from_secs_f64(1.0 / f64::from(noise.changes_per_sec));
                let start = Instant::now();
                let mut n: u64 = 0;
                while !s.shutdown.load(Ordering::Acquire) {
                    let due = start + period.mul_f64(n as f64);
                    let now = Instant::now();
                    if now < due {
                        std::thread::sleep((due - now).min(POLL * 5));
                        continue;
                    }
                    let id = format!(
                        "{}{}",
                        noise.entity_prefix,
                        n % u64::from(noise.entity_count)
                    );
                    s.change(&id, Some(&n.to_string()), &Map::new());
                    n += 1;
                }
            }));
        }
        MockHaHandle {
            url: format!("{scheme}:{port}/api/websocket"),
            shared,
            threads,
        }
    }
}

/// A running mock. Dropping it stops the server.
pub struct MockHaHandle {
    pub url: String,
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl MockHaHandle {
    /// The HTTP origin of the mock (`http://127.0.0.1:<port>` or `https://localhost:<port>`).
    pub fn http_base(&self) -> String {
        let rest = self.url.split_once("://").map_or("", |(_, r)| r);
        let host = rest.split('/').next().unwrap_or(rest);
        let scheme = if self.url.starts_with("wss://") {
            "https"
        } else {
            "http"
        };
        format!("{scheme}://{host}")
    }

    /// Serves `body` at `path` (with the query) over plain HTTP on the same port.
    pub fn serve_http(&self, path: &str, content_type: &str, body: Vec<u8>, delay_ms: u64) {
        lock(&self.shared.http_routes).insert(
            path.into(),
            HttpRoute {
                content_type: content_type.into(),
                body,
                delay_ms,
            },
        );
    }

    /// Fires an HA event to every connection subscribed to `event_type`.
    pub fn fire_event(&self, event_type: &str, data: Value) {
        let fired = "2026-11-29T12:00:00.000000+00:00";
        lock(&self.shared.event_subscribers).retain(|(ty, sub, tx)| {
            ty != event_type
                || tx
                    .send(
                        json!({"id": sub, "type": "event", "event": {
                            "event_type": event_type, "data": data, "origin": "LOCAL",
                            "time_fired": fired
                        }})
                        .to_string(),
                    )
                    .is_ok()
        });
    }

    /// The entity ids of every recorder history request so far.
    pub fn history_requests(&self) -> Vec<Vec<String>> {
        lock(&self.shared.history_requests).clone()
    }

    /// Every HTTP request so far: path and `Authorization` header.
    pub fn http_requests(&self) -> Vec<(String, Option<String>)> {
        lock(&self.shared.http_requests).clone()
    }

    /// Changes an entity as if something outside floorlight did it.
    pub fn set_state(&self, entity_id: &str, state: &str) {
        self.shared.change(entity_id, Some(state), &Map::new());
    }

    /// The mock's current value of attribute `key` of `entity_id`.
    pub fn attr_of(&self, entity_id: &str, key: &str) -> Option<Value> {
        lock(&self.shared.entities)
            .get(entity_id)
            .and_then(|e| e.attributes.get(key).cloned())
    }

    pub fn state_of(&self, entity_id: &str) -> Option<String> {
        lock(&self.shared.entities)
            .get(entity_id)
            .map(|e| e.state.clone())
    }

    pub fn service_calls(&self) -> Vec<ServiceCall> {
        lock(&self.shared.calls).clone()
    }

    /// WebSocket connections accepted so far.
    pub fn connection_count(&self) -> u32 {
        self.shared.connections.load(Ordering::Acquire)
    }

    /// Drops every connected client (they may reconnect).
    pub fn kick_clients(&self) {
        self.shared.kick_generation.fetch_add(1, Ordering::AcqRel);
    }

    /// The token the mock accepts.
    pub fn token(&self) -> &str {
        &self.shared.token
    }

    /// Puts the floorlight add-on behind the mock's ingress proxy (ADR 0072): `get_panels`
    /// lists it, `supervisor/api` answers its info and sessions, and
    /// `/api/hassio_ingress/<token>/…` is proxied to `ingress.upstream` for a valid
    /// `ingress_session` cookie.
    pub fn enable_ingress(&self, ingress: MockIngress) {
        *lock(&self.shared.ingress) = Some(ingress);
    }

    /// Forgets every ingress session (HA's 15-minute expiry, or a restart).
    pub fn expire_ingress_sessions(&self) {
        lock(&self.shared.ingress_sessions).clear();
    }

    /// How many `/ingress/validate_session` calls arrived.
    pub fn ingress_validations(&self) -> u32 {
        self.shared.ingress_validations.load(Ordering::Acquire)
    }

    /// Revokes every refresh token the login flow issued (P6.2.1).
    pub fn revoke_refresh_tokens(&self) {
        lock(&self.shared.auth).refresh.clear();
    }

    /// The `grant_type` of every `/auth/token` request so far.
    pub fn token_requests(&self) -> Vec<String> {
        lock(&self.shared.auth).token_requests.clone()
    }

    /// The access tokens the login flow issued, oldest first.
    pub fn issued_access_tokens(&self) -> Vec<String> {
        lock(&self.shared.auth).access.clone()
    }
}

impl Drop for MockHaHandle {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::Release);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

fn accept_loop(
    listener: &TcpListener,
    shared: &Arc<Shared>,
    tls: Option<&Arc<rustls::ServerConfig>>,
) {
    while !shared.shutdown.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((tcp, _)) => {
                let s = shared.clone();
                let stream = match tls {
                    None => Stream::Plain(tcp),
                    Some(cfg) => match rustls::ServerConnection::new(cfg.clone()) {
                        Ok(conn) => Stream::Tls(Box::new(rustls::StreamOwned::new(conn, tcp))),
                        Err(_) => continue,
                    },
                };
                std::thread::spawn(move || serve(stream, &s));
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => std::thread::sleep(POLL),
            Err(_) => std::thread::sleep(POLL),
        }
    }
}

/// A client socket, plain or TLS.
enum Stream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ServerConnection, TcpStream>>),
}

impl Stream {
    fn tcp(&self) -> &TcpStream {
        match self {
            Self::Plain(s) => s,
            Self::Tls(s) => &s.sock,
        }
    }
}

impl std::io::Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            Self::Tls(s) => s.read(buf),
        }
    }
}

impl std::io::Write for Stream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.write(buf),
            Self::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(s) => s.flush(),
            Self::Tls(s) => s.flush(),
        }
    }
}

struct Conn {
    ws: WebSocket<Replay>,
    sent: u32,
    drop_after: Option<u32>,
    alive: bool,
    /// The kick generation at accept time; a newer one drops this connection.
    kick: u64,
}

impl Conn {
    fn send(&mut self, text: String) {
        if !self.alive {
            return;
        }
        if self.ws.send(Message::text(text)).is_err() {
            self.alive = false;
            return;
        }
        self.sent += 1;
        if self.drop_after.is_some_and(|n| self.sent >= n) {
            self.kill();
        }
    }

    fn send_json(&mut self, v: Value) {
        self.send(v.to_string());
    }

    fn kill(&mut self) {
        let _ = self.ws.get_ref().tcp().shutdown(Shutdown::Both);
        self.alive = false;
    }
}

/// A stream that first replays the request head already read from it.
struct Replay {
    head: Vec<u8>,
    pos: usize,
    inner: Stream,
}

impl Replay {
    fn tcp(&self) -> &TcpStream {
        self.inner.tcp()
    }
}

impl std::io::Read for Replay {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.pos < self.head.len() {
            let n = buf.len().min(self.head.len() - self.pos);
            buf[..n].copy_from_slice(&self.head[self.pos..self.pos + n]);
            self.pos += n;
            return Ok(n);
        }
        self.inner.read(buf)
    }
}

impl std::io::Write for Replay {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// Reads up to the end of the request head (at most 16 KiB).
fn read_head(stream: &mut Stream) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut head = Vec::new();
    let mut buf = [0u8; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut buf).ok()?;
        if n == 0 || head.len() > 16 * 1024 {
            return None;
        }
        head.extend_from_slice(&buf[..n]);
    }
    Some(head)
}

/// Answers a plain HTTP request from the scripted routes and closes.
fn serve_http(mut stream: Stream, head: &[u8], shared: &Shared) {
    use std::io::Write;
    let text = String::from_utf8_lossy(head);
    let path = text
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("")
        .to_string();
    let auth = text.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim()
            .eq_ignore_ascii_case("authorization")
            .then(|| v.trim().to_string())
    });
    lock(&shared.http_requests).push((path.clone(), auth));
    let route = lock(&shared.http_routes).get(&path).cloned();
    let reply = match route {
        Some(r) => {
            std::thread::sleep(Duration::from_millis(r.delay_ms));
            let mut out = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                r.content_type,
                r.body.len()
            )
            .into_bytes();
            out.extend_from_slice(&r.body);
            out
        }
        None => {
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
        }
    };
    let _ = stream.write_all(&reply);
    let _ = stream.flush();
}

/// HA's ingress proxy (ADR 0072): checks the `ingress_session` cookie, strips the
/// `/api/hassio_ingress/<token>` prefix, adds the Supervisor's user headers and pipes the
/// connection (WebSocket upgrades included) to the add-on. Plain sockets only.
fn serve_ingress(stream: Stream, head: &[u8], shared: &Shared) {
    use std::io::{Read, Write};
    let reply = |mut s: Stream, status: &str| {
        let _ = write!(
            s,
            "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
    };
    let text = String::from_utf8_lossy(head).into_owned();
    let Some(ingress) = lock(&shared.ingress).clone() else {
        return reply(stream, "404 Not Found");
    };
    let mut lines = text.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let (method, path, version) = (
        parts.next().unwrap_or("GET"),
        parts.next().unwrap_or("/"),
        parts.next().unwrap_or("HTTP/1.1"),
    );
    let prefix = format!("/api/hassio_ingress/{}", ingress.token);
    let Some(rest) = path.strip_prefix(&prefix) else {
        return reply(stream, "401 Unauthorized");
    };
    let headers: Vec<&str> = lines.take_while(|l| !l.is_empty()).collect();
    let session_ok = headers.iter().any(|h| {
        let Some((k, v)) = h.split_once(':') else {
            return false;
        };
        k.trim().eq_ignore_ascii_case("cookie")
            && v.split(';').any(|c| {
                c.trim()
                    .strip_prefix("ingress_session=")
                    .is_some_and(|s| lock(&shared.ingress_sessions).iter().any(|x| x == s))
            })
    });
    if !session_ok {
        return reply(stream, "401 Unauthorized");
    }
    let Stream::Plain(client) = stream else {
        return;
    };
    let Ok(mut upstream) = TcpStream::connect(&ingress.upstream) else {
        return reply(Stream::Plain(client), "502 Bad Gateway");
    };
    let mut out = format!(
        "{method} {} {version}\r\n",
        if rest.is_empty() { "/" } else { rest }
    );
    for h in &headers {
        let name = h
            .split(':')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        // the proxy owns these; a client cannot pose as another HA user
        if !name.starts_with("x-remote-user") && name != "x-ingress-path" && name != "cookie" {
            out.push_str(h);
            out.push_str("\r\n");
        }
    }
    out.push_str(&format!(
        "X-Remote-User-Id: {}\r\nX-Remote-User-Name: {}\r\nX-Ingress-Path: {prefix}\r\n\r\n",
        ingress.user_id, ingress.user_name
    ));
    if upstream.write_all(out.as_bytes()).is_err() {
        return;
    }
    let (Ok(mut c2), Ok(mut u2)) = (client.try_clone(), upstream.try_clone()) else {
        return;
    };
    let mut client = client;
    let up = std::thread::spawn(move || {
        let mut buf = [0u8; 16 * 1024];
        while let Ok(n) = client.read(&mut buf) {
            if n == 0 || upstream.write_all(&buf[..n]).is_err() {
                break;
            }
        }
        let _ = upstream.shutdown(Shutdown::Write);
    });
    let mut buf = [0u8; 16 * 1024];
    while let Ok(n) = u2.read(&mut buf) {
        if n == 0 || c2.write_all(&buf[..n]).is_err() {
            break;
        }
    }
    let _ = c2.shutdown(Shutdown::Both);
    let _ = up.join();
}

fn serve(mut stream: Stream, shared: &Arc<Shared>) {
    let _ = stream.tcp().set_nonblocking(false);
    let _ = stream.tcp().set_nodelay(true);
    let Some(head) = read_head(&mut stream) else {
        return;
    };
    if String::from_utf8_lossy(&head)
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .is_some_and(|p| p.starts_with("/api/hassio_ingress/"))
    {
        serve_ingress(stream, &head, shared);
        return;
    }
    let upgrade = String::from_utf8_lossy(&head)
        .to_ascii_lowercase()
        .contains("upgrade: websocket");
    if !upgrade {
        let text = String::from_utf8_lossy(&head);
        if text.starts_with("POST /auth/") {
            serve_auth(stream, head, shared);
        } else {
            serve_http(stream, &head, shared);
        }
        return;
    }
    let stream = Replay {
        head,
        pos: 0,
        inner: stream,
    };
    let Ok(ws) = tungstenite::accept(stream) else {
        return;
    };
    let _ = ws.get_ref().tcp().set_read_timeout(Some(POLL));
    shared.connections.fetch_add(1, Ordering::AcqRel);
    let kick = shared.kick_generation.load(Ordering::Acquire);
    let (tx, rx) = mpsc::channel::<String>();
    let mut conn = Conn {
        ws,
        sent: 0,
        drop_after: shared.faults.drop_after_frames,
        alive: true,
        kick,
    };
    let mut authed = false;

    conn.send_json(json!({"type": "auth_required", "ha_version": shared.ha_version}));
    while conn.alive {
        if shared.shutdown.load(Ordering::Acquire)
            || shared.kick_generation.load(Ordering::Acquire) != kick
        {
            conn.kill();
            break;
        }
        match conn.ws.read() {
            Ok(Message::Text(text)) => {
                let Ok(msg) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                handle(&msg, shared, &mut conn, &mut authed, &tx, &rx);
            }
            Ok(Message::Close(_)) => break,
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
        drain(&mut conn, &rx);
    }
}

fn drain(conn: &mut Conn, rx: &Receiver<String>) {
    while let Ok(m) = rx.try_recv() {
        conn.send(m);
    }
}

fn handle(
    msg: &Value,
    shared: &Shared,
    conn: &mut Conn,
    authed: &mut bool,
    tx: &Sender<String>,
    rx: &Receiver<String>,
) {
    let ty = msg["type"].as_str().unwrap_or("");
    let id = msg["id"].as_u64();
    if ty == "auth" {
        let given = msg["access_token"].as_str().unwrap_or("");
        let issued = lock(&shared.auth).access.iter().any(|t| t == given);
        if !shared.faults.bad_auth && (given == shared.token || issued) {
            *authed = true;
            conn.send_json(json!({"type": "auth_ok", "ha_version": shared.ha_version}));
        } else {
            conn.send_json(
                json!({"type": "auth_invalid", "message": "Invalid access token or password"}),
            );
            conn.kill();
        }
        return;
    }
    if !*authed {
        return;
    }
    let Some(id) = id else { return };
    match ty {
        "subscribe_entities" => {
            conn.send_json(json!({"id": id, "type": "result", "success": true, "result": null}));
            // Register before snapshotting so no change falls between the two.
            lock(&shared.subscribers).push((id, tx.clone()));
            let snapshot = shared.full_state();
            conn.send_json(json!({"id": id, "type": "event", "event": snapshot}));
        }
        "history/history_during_period" => {
            let ids: Vec<String> = msg["entity_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
            lock(&shared.history_requests).push(ids.clone());
            std::thread::sleep(Duration::from_millis(shared.faults.history_delay_ms));
            if shared.faults.history_error {
                conn.send_json(json!({
                    "id": id, "type": "result", "success": false,
                    "error": {"code": "unknown_error", "message": "recorder unavailable"}
                }));
            } else {
                let result: Map<String, Value> = shared
                    .history
                    .iter()
                    .filter(|(e, _)| ids.contains(e))
                    .map(|(e, pts)| {
                        let rows: Vec<Value> =
                            pts.iter().map(|(t, s)| json!({"s": s, "lu": t})).collect();
                        (e.clone(), Value::Array(rows))
                    })
                    .collect();
                conn.send_json(json!({"id": id, "type": "result", "success": true, "result": result}));
            }
        }
        "subscribe_events" => {
            let ty = msg["event_type"].as_str().unwrap_or("").to_owned();
            lock(&shared.event_subscribers).push((ty, id, tx.clone()));
            conn.send_json(json!({"id": id, "type": "result", "success": true, "result": null}));
        }
        "get_config" => conn.send_json(json!({
            "id": id, "type": "result", "success": true,
            "result": {"latitude": 52.52, "longitude": 13.405, "elevation": 34, "time_zone": "Europe/Berlin",
                       "version": shared.ha_version, "location_name": "Mock Home"}
        })),
        "ping" => conn.send_json(json!({"id": id, "type": "pong"})),
        "call_service" => call_service(id, msg, shared, conn, rx),
        "config/entity_registry/list"
        | "config/device_registry/list"
        | "config/area_registry/list"
            if shared.faults.deny_registry =>
        {
            conn.send_json(json!({
                "id": id, "type": "result", "success": false,
                "error": {"code": "unauthorized", "message": "Unauthorized"}
            }));
        }
        "config/entity_registry/list" => {
            let list: Vec<Value> = lock(&shared.entities)
                .iter()
                .map(|(entity_id, e)| {
                    json!({
                        "entity_id": entity_id,
                        "name": null,
                        "original_name": e.attributes.get("friendly_name"),
                        "device_id": null,
                    })
                })
                .collect();
            conn.send_json(json!({"id": id, "type": "result", "success": true, "result": list}));
        }
        "config/device_registry/list" | "config/area_registry/list" => {
            conn.send_json(json!({"id": id, "type": "result", "success": true, "result": []}));
        }
        "tts/engine/list" => {
            let providers: Vec<Value> = shared
                .tts_engines
                .iter()
                .map(|(e, l)| json!({"engine_id": e, "supported_languages": l}))
                .collect();
            conn.send_json(json!({"id": id, "type": "result", "success": true,
                "result": {"providers": providers}}));
        }
        "get_panels" => {
            let mut panels = json!({"lovelace": {"component_name": "lovelace", "config": {"mode": "storage"}}});
            if let Some(i) = lock(&shared.ingress).as_ref() {
                panels[&i.slug] = json!({
                    "component_name": "custom", "url_path": i.slug, "title": "floorlight",
                    "require_admin": false,
                    "config": {"ingress": i.slug, "_panel_custom": {"name": "hassio-main", "embed_iframe": true}}
                });
            }
            conn.send_json(json!({"id": id, "type": "result", "success": true, "result": panels}));
        }
        "supervisor/api" => {
            let endpoint = msg["endpoint"].as_str().unwrap_or("");
            let ingress = lock(&shared.ingress).clone();
            let reply = match (endpoint, ingress) {
                ("/ingress/session", Some(_)) => {
                    let n = lock(&shared.ingress_sessions).len() + 1;
                    let session = format!("{:064x}", now_secs().to_bits() ^ n as u64);
                    lock(&shared.ingress_sessions).push(session.clone());
                    Ok(json!({"session": session}))
                }
                ("/ingress/validate_session", Some(_)) => {
                    shared.ingress_validations.fetch_add(1, Ordering::AcqRel);
                    let given = msg["data"]["session"].as_str().unwrap_or("");
                    if lock(&shared.ingress_sessions).iter().any(|s| s == given) {
                        Ok(Value::Null)
                    } else {
                        Err("Invalid session")
                    }
                }
                (e, Some(i)) if e == format!("/addons/{}/info", i.slug) => Ok(json!({
                    "slug": i.slug, "name": "floorlight", "ingress": true,
                    "ingress_entry": format!("/api/hassio_ingress/{}", i.token),
                    "ingress_url": format!("/api/hassio_ingress/{}/", i.token),
                })),
                _ => Err("Not found"),
            };
            conn.send_json(match reply {
                Ok(r) => json!({"id": id, "type": "result", "success": true, "result": r}),
                Err(m) => json!({"id": id, "type": "result", "success": false,
                                 "error": {"code": "unknown_error", "message": m}}),
            });
        }
        "config/auth/list" if shared.auth_list.is_empty() => conn.send_json(json!({
            "id": id, "type": "result", "success": false,
            "error": {"code": "unauthorized", "message": "Unauthorized"}
        })),
        "config/auth/list" => {
            let list: Vec<Value> = shared
                .auth_list
                .iter()
                .map(|(uid, admin)| {
                    json!({
                        "id": uid, "name": uid, "is_owner": false, "system_generated": false,
                        "group_ids": [if *admin { "system-admin" } else { "system-users" }],
                    })
                })
                .collect();
            conn.send_json(json!({"id": id, "type": "result", "success": true, "result": list}));
        }
        _ => conn.send_json(json!({
            "id": id, "type": "result", "success": false,
            "error": {"code": "unknown_command", "message": "Unknown command."}
        })),
    }
}

fn call_service(id: u64, msg: &Value, shared: &Shared, conn: &mut Conn, rx: &Receiver<String>) {
    let domain = msg["domain"].as_str().unwrap_or("").to_string();
    let service = msg["service"].as_str().unwrap_or("").to_string();
    let entity_id = msg["target"]["entity_id"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let data = msg
        .get("service_data")
        .cloned()
        .unwrap_or(Value::Object(Map::new()));
    lock(&shared.calls).push(ServiceCall {
        domain: domain.clone(),
        service: service.clone(),
        entity_id: entity_id.clone(),
        data: data.clone(),
    });

    if shared.faults.delay_ms > 0 {
        // Sleep in slices so a kick during the delay drops the call unanswered, like a
        // socket that dies while HA is still working on the service.
        let until = Instant::now() + Duration::from_millis(shared.faults.delay_ms);
        while Instant::now() < until {
            if shared.shutdown.load(Ordering::Acquire)
                || shared.kick_generation.load(Ordering::Acquire) != conn.kick
            {
                conn.kill();
                return;
            }
            std::thread::sleep(POLL);
        }
    }
    if let Some(lang) = unsupported_tts_language(&data, &shared.tts_engines) {
        conn.send_json(json!({
            "id": id, "type": "result", "success": false,
            "error": {"code": "home_assistant_error", "message": format!("Language {lang} is not supported")}
        }));
        return;
    }
    if shared.faults.reject_services.contains(&domain) {
        conn.send_json(json!({
            "id": id, "type": "result", "success": false,
            "error": {"code": "home_assistant_error", "message": format!("Service {domain}.{service} rejected by mock")}
        }));
        return;
    }
    let current = lock(&shared.entities)
        .get(&entity_id)
        .map(|e| e.state.clone());
    let position = data.get("position").and_then(Value::as_f64);
    let next = match service.as_str() {
        "turn_on" => Some("on"),
        "turn_off" => Some("off"),
        "toggle" => Some(if current.as_deref() == Some("on") {
            "off"
        } else {
            "on"
        }),
        "open_cover" => Some("open"),
        "close_cover" => Some("closed"),
        "set_cover_position" => Some(if position.unwrap_or(0.0) > 0.0 {
            "open"
        } else {
            "closed"
        }),
        _ => None,
    };
    let mut attrs = if service == "turn_on" {
        data.as_object().cloned().unwrap_or_default()
    } else {
        Map::new()
    };
    // like HA: a brightness in percent is reported as `brightness` 0–255, a cover reports
    // its position (1.3 direct manipulation)
    if let Some(pct) = attrs.remove("brightness_pct").and_then(|v| v.as_f64()) {
        attrs.insert("brightness".into(), json!((pct * 255.0 / 100.0).round()));
    }
    match service.as_str() {
        "set_cover_position" => {
            attrs.insert("current_position".into(), json!(position.unwrap_or(0.0)));
        }
        "open_cover" => {
            attrs.insert("current_position".into(), json!(100));
        }
        "close_cover" => {
            attrs.insert("current_position".into(), json!(0));
        }
        _ => {}
    }
    shared.change(&entity_id, next, &attrs);
    // Like HA: the state change reaches subscribers before the service result.
    drain(conn, rx);
    conn.send_json(json!({"id": id, "type": "result", "success": true, "result": {"context": {"id": "01MOCK"}}}));
}

/// The `language` of a `media-source://tts/<engine>?…` id that `<engine>` does not
/// speak (1.2.1); `None` for other ids, unknown engines and ids without a language.
fn unsupported_tts_language(data: &Value, engines: &[(String, Vec<String>)]) -> Option<String> {
    let id = data["media_content_id"].as_str()?;
    let (engine, query) = id.strip_prefix("media-source://tts/")?.split_once('?')?;
    let (_, langs) = engines.iter().find(|(e, _)| e == engine)?;
    let lang = query
        .split('&')
        .find_map(|kv| kv.strip_prefix("language="))?;
    (!langs.iter().any(|l| l == lang)).then(|| lang.to_owned())
}

/// `/auth/login_flow`, `/auth/login_flow/<id>` and `/auth/token` (P6.2.1), shaped like
/// Home Assistant's answers.
fn serve_auth(mut stream: Stream, mut head: Vec<u8>, shared: &Shared) {
    use std::io::{Read, Write};
    let end = head
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map_or(head.len(), |p| p + 4);
    let text = String::from_utf8_lossy(&head[..end]).into_owned();
    let path = text.split_whitespace().nth(1).unwrap_or("").to_owned();
    let len: usize = text
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())?
        })
        .unwrap_or(0)
        .min(64 * 1024);
    let mut buf = [0u8; 1024];
    while head.len() < end + len {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => head.extend_from_slice(&buf[..n]),
        }
    }
    let body = String::from_utf8_lossy(&head[end..(end + len).min(head.len())]).into_owned();
    let json_body: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let (status, reply) = auth_reply(shared, &path, &body, &json_body);
    let reply = reply.to_string();
    let reason = if status == 200 { "OK" } else { "Bad Request" };
    let out = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
        reply.len()
    );
    let _ = stream.write_all(out.as_bytes());
    let _ = stream.flush();
}

fn form_value<'a>(body: &'a str, key: &str) -> Option<&'a str> {
    body.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then_some(v)
    })
}

fn auth_reply(shared: &Shared, path: &str, body: &str, json_body: &Value) -> (u16, Value) {
    let mut a = lock(&shared.auth);
    if path == "/auth/login_flow" {
        a.next += 1;
        let id = format!("flow{}", a.next);
        a.flows.insert(id.clone(), (None, false));
        return (
            200,
            json!({"type": "form", "flow_id": id, "handler": ["homeassistant", null], "step_id": "init",
                   "data_schema": [{"name": "username", "type": "string"}, {"name": "password", "type": "string"}],
                   "errors": {}}),
        );
    }
    if let Some(id) = path.strip_prefix("/auth/login_flow/") {
        let Some(&(user, mfa)) = a.flows.get(id) else {
            return (400, json!({"message": "Invalid flow specified"}));
        };
        let form = |step: &str, err: Option<&str>| {
            json!({"type": "form", "flow_id": id, "step_id": step, "data_schema": [],
                   "errors": err.map_or_else(|| json!({}), |e| json!({"base": e})),
                   "description_placeholders": {"mfa_module_name": "Authenticator app"}})
        };
        let finish = |a: &mut AuthState, u: usize| {
            a.next += 1;
            let code = format!("code{}", a.next);
            a.codes.insert(code.clone(), u);
            a.flows.remove(id);
            json!({"type": "create_entry", "flow_id": id, "version": 1, "result": code})
        };
        if mfa {
            let u = user.unwrap_or(0);
            let ok = shared.users[u].mfa_code.as_deref() == json_body["code"].as_str();
            return if ok {
                (200, finish(&mut a, u))
            } else {
                (200, form("mfa", Some("invalid_code")))
            };
        }
        let found = shared.users.iter().position(|u| {
            Some(u.username.as_str()) == json_body["username"].as_str()
                && Some(u.password.as_str()) == json_body["password"].as_str()
        });
        return match found {
            None => (200, form("init", Some("invalid_auth"))),
            Some(u) if shared.users[u].mfa_code.is_some() => {
                a.flows.insert(id.to_owned(), (Some(u), true));
                (200, form("mfa", None))
            }
            Some(u) => (200, finish(&mut a, u)),
        };
    }
    if path == "/auth/token" {
        let grant = form_value(body, "grant_type").unwrap_or("").to_owned();
        a.token_requests.push(grant.clone());
        let ttl = shared.access_ttl_s;
        a.next += 1;
        let n = a.next;
        match grant.as_str() {
            "authorization_code" => {
                let code = form_value(body, "code").unwrap_or("");
                if a.codes.remove(code).is_none() {
                    return (
                        400,
                        json!({"error": "invalid_request", "error_description": "Invalid code"}),
                    );
                }
                let (access, refresh) = (format!("acc{n}"), format!("ref{n}"));
                a.access.push(access.clone());
                a.refresh.push(refresh.clone());
                return (
                    200,
                    json!({"access_token": access, "token_type": "Bearer", "refresh_token": refresh, "expires_in": ttl}),
                );
            }
            "refresh_token" => {
                let r = form_value(body, "refresh_token").unwrap_or("");
                if !a.refresh.iter().any(|t| t == r) {
                    return (
                        400,
                        json!({"error": "invalid_grant", "error_description": "Invalid refresh token"}),
                    );
                }
                let access = format!("acc{n}");
                a.access.push(access.clone());
                return (
                    200,
                    json!({"access_token": access, "token_type": "Bearer", "expires_in": ttl}),
                );
            }
            _ => return (400, json!({"error": "unsupported_grant_type"})),
        }
    }
    (404, json!({}))
}
