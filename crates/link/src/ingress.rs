//! The hub link through Home Assistant's ingress (ADR 0072): a native client outside the
//! LAN reaches the add-on's hub the way the HA panel does.
//!
//! 1. HA login flow (username, password, MFA; `floorlight_ha::login`) → refresh token,
//!    kept by the app (Keychain on iOS); every connect refreshes the access token.
//! 2. HA WebSocket (`/api/websocket`) with the access token:
//!    - the add-on's slug from `get_panels` (the panel whose config names an ingress
//!      add-on called floorlight), unless the app knows it
//!    - `supervisor/api` `GET /addons/<slug>/info` → `ingress_entry`
//!      (`/api/hassio_ingress/<token>`)
//!    - `supervisor/api` `POST /ingress/session` → the session id
//! 3. The hub WebSocket at `<ha>/api/hassio_ingress/<token>/ws` with the cookie
//!    `ingress_session=<id>`. HA's proxy logs the HA user in; the hub gives HA admins the
//!    admin role and everyone else the controller role (ADR 0048). The device token of a
//!    LAN pairing is never sent through HA.
//! 4. While connected, `POST /ingress/validate_session` every [`SESSION_REFRESH_MS`]
//!    keeps the session (HA drops idle sessions after 15 minutes); the call runs beside
//!    the hub socket, so a slow Supervisor never stalls the session.
//!
//! The message builders and parsers are pure and tested; the async functions run them
//! over `floorlight_ha::tokio_transport`.

use std::time::Duration;

use floorlight_ha::tokio_transport::{self, HaSocket, Received, TlsConfig};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

/// How often the link confirms its ingress session (HA expires it after 15 idle minutes).
pub const SESSION_REFRESH_MS: u64 = 5 * 60 * 1000;
/// The add-on's name in HA (panel title and slug suffix).
pub const ADDON_NAME: &str = "floorlight";
/// One HA request must answer within this time.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);

/// Why the ingress path failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IngressError {
    /// HA refused the credentials (wrong password, revoked refresh token, invalid access
    /// token): log in again, do not retry.
    Refused(String),
    /// HA has no floorlight add-on with ingress (or this user may not open it).
    NoAddon,
    /// A plain `http://` URL for a host that is not this device: the refresh token would
    /// cross foreign networks in cleartext (review I4). The remote route needs `https://`.
    NotHttps,
    /// Anything else (network, timeouts, an unexpected answer): retry with backoff.
    Other(String),
}

impl std::fmt::Display for IngressError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(m) => write!(f, "Home Assistant refused the login: {m}"),
            Self::NoAddon => f.write_str("Home Assistant has no floorlight add-on with ingress"),
            Self::NotHttps => f.write_str(
                "remote access needs Home Assistant's https:// address (http:// would send the login in cleartext)",
            ),
            Self::Other(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for IngressError {}

// --- URLs ---------------------------------------------------------------------------

/// The HA base URL without a trailing slash, checked: `https://host[:port]`.
///
/// The ingress route is the remote route, tried off the LAN by design, and it carries the
/// non-expiring refresh token: so `http://` is refused ([`IngressError::NotHttps`]) except
/// for a loopback host, which no other network can answer (a local proxy, tests). An HA
/// on the LAN needs no ingress: the direct route covers the LAN (review I4).
///
/// # Errors
/// Another scheme, `http://` for a non-loopback host, a path, a query or an empty host.
pub fn base_url(ha_url: &str) -> Result<String, IngressError> {
    let u = ha_url.trim().trim_end_matches('/');
    let (rest, secure) = match u.strip_prefix("https://") {
        Some(r) => (r, true),
        None => (
            u.strip_prefix("http://")
                .ok_or_else(|| IngressError::Other(format!("{u}: not an http(s) URL")))?,
            false,
        ),
    };
    if rest.is_empty() || rest.contains(['/', '?', '#', '@', ' ']) {
        return Err(IngressError::Other(format!(
            "{u}: expected https://host[:port]"
        )));
    }
    if !secure && !is_loopback(rest) {
        return Err(IngressError::NotHttps);
    }
    Ok(u.to_owned())
}

/// Whether `authority` (`host[:port]`, IPv6 in brackets) names this device.
fn is_loopback(authority: &str) -> bool {
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or_default(),
    };
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// `https://ha` → `wss://ha<path>` (`http` → `ws`).
fn ws_url(base: &str, path: &str) -> String {
    let ws = match base.strip_prefix("https://") {
        Some(rest) => format!("wss://{rest}"),
        None => format!("ws://{}", base.trim_start_matches("http://")),
    };
    format!("{ws}{path}")
}

/// HA's WebSocket API.
pub fn ha_ws_url(base: &str) -> String {
    ws_url(base, "/api/websocket")
}

/// The hub's WebSocket through ingress.
pub fn hub_ws_url(base: &str, entry: &str) -> String {
    ws_url(base, &format!("{}/ws", entry.trim_end_matches('/')))
}

/// Whether `entry` is an ingress path HA would serve (`/api/hassio_ingress/<token>`).
pub fn valid_entry(entry: &str) -> bool {
    entry
        .trim_end_matches('/')
        .strip_prefix("/api/hassio_ingress/")
        .is_some_and(|t| {
            !t.is_empty()
                && t.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

// --- HA WebSocket messages -----------------------------------------------------------

pub fn auth_msg(access_token: &str) -> String {
    json!({"type": "auth", "access_token": access_token}).to_string()
}

pub fn get_panels_msg(id: u64) -> String {
    json!({"id": id, "type": "get_panels"}).to_string()
}

/// A `supervisor/api` call (`method` lower case, as HA's frontend sends it).
pub fn supervisor_msg(id: u64, endpoint: &str, method: &str, data: Option<Value>) -> String {
    let mut m = json!({"id": id, "type": "supervisor/api", "endpoint": endpoint, "method": method});
    if let Some(d) = data {
        m["data"] = d;
    }
    m.to_string()
}

/// The answer to request `id` in `text`: `None` if the frame is something else.
pub fn result_for(text: &str, id: u64) -> Option<Result<Value, String>> {
    let v: Value = serde_json::from_str(text).ok()?;
    if v["type"] != "result" || v["id"].as_u64() != Some(id) {
        return None;
    }
    Some(if v["success"] == true {
        Ok(v["result"].clone())
    } else {
        Err(v["error"]["message"]
            .as_str()
            .or_else(|| v["error"]["code"].as_str())
            .unwrap_or("request failed")
            .to_owned())
    })
}

/// The floorlight add-on's slug in a `get_panels` result: a panel whose config names
/// an ingress add-on, titled floorlight or with a slug ending in `floorlight`.
pub fn find_slug(panels: &Value) -> Option<String> {
    let map = panels.as_object()?;
    let mut hits: Vec<String> = map
        .values()
        .filter_map(|p| {
            let slug = p["config"]["ingress"].as_str()?;
            let title = p["title"].as_str().unwrap_or("");
            let named = title.eq_ignore_ascii_case(ADDON_NAME)
                || slug == ADDON_NAME
                || slug.ends_with(&format!("_{ADDON_NAME}"));
            named.then(|| slug.to_owned())
        })
        .collect();
    hits.sort();
    hits.into_iter().next()
}

/// The ingress path in an add-on info result.
pub fn entry_from_info(info: &Value) -> Option<String> {
    let entry = info["ingress_entry"]
        .as_str()
        .or_else(|| info["ingress_url"].as_str())?
        .trim_end_matches('/')
        .to_owned();
    valid_entry(&entry).then_some(entry)
}

/// The session id in a `/ingress/session` result.
pub fn session_from(result: &Value) -> Option<String> {
    let s = result["session"].as_str()?;
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()) && s.len() <= 256)
        .then(|| s.to_owned())
}

/// The cookie the ingress proxy checks.
pub fn session_cookie(session: &str) -> String {
    format!("ingress_session={session}")
}

// --- async ---------------------------------------------------------------------------

/// An authenticated HA WebSocket with a request counter.
pub struct HaCalls {
    socket: HaSocket,
    next: u64,
}

impl HaCalls {
    /// Connects and authenticates.
    ///
    /// # Errors
    /// [`IngressError::Refused`] for `auth_invalid`, [`IngressError::Other`] otherwise.
    pub async fn open(
        base: &str,
        access_token: &str,
        tls: &TlsConfig,
    ) -> Result<Self, IngressError> {
        let mut socket = tokio_transport::connect(&ha_ws_url(base), tls)
            .await
            .map_err(|e| IngressError::Other(format!("cannot reach Home Assistant: {e}")))?;
        let step = async {
            loop {
                match tokio_transport::recv(&mut socket).await {
                    Received::Closed => {
                        return Err(IngressError::Other(
                            "Home Assistant closed the socket".into(),
                        ));
                    }
                    Received::Text(t) => {
                        let v: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
                        match v["type"].as_str() {
                            Some("auth_required") => {
                                tokio_transport::send(&mut socket, auth_msg(access_token))
                                    .await
                                    .map_err(|e| IngressError::Other(e.to_string()))?;
                            }
                            Some("auth_ok") => return Ok(()),
                            Some("auth_invalid") => {
                                return Err(IngressError::Refused(
                                    v["message"].as_str().unwrap_or("invalid token").into(),
                                ));
                            }
                            _ => {}
                        }
                    }
                }
            }
        };
        tokio::time::timeout(CALL_TIMEOUT, step)
            .await
            .map_err(|_| IngressError::Other("Home Assistant did not answer the login".into()))??;
        Ok(Self { socket, next: 1 })
    }

    /// Sends a request built from its id and waits for its result.
    async fn call(
        &mut self,
        build: impl FnOnce(u64) -> String,
    ) -> Result<Result<Value, String>, IngressError> {
        let id = self.next;
        self.next += 1;
        tokio_transport::send(&mut self.socket, build(id))
            .await
            .map_err(|e| IngressError::Other(e.to_string()))?;
        let wait = async {
            loop {
                match tokio_transport::recv(&mut self.socket).await {
                    Received::Closed => {
                        return Err(IngressError::Other(
                            "Home Assistant closed the socket".into(),
                        ));
                    }
                    Received::Text(t) => {
                        if let Some(r) = result_for(&t, id) {
                            return Ok(r);
                        }
                    }
                }
            }
        };
        tokio::time::timeout(CALL_TIMEOUT, wait)
            .await
            .map_err(|_| IngressError::Other("Home Assistant did not answer".into()))?
    }

    pub async fn close(self) {
        tokio_transport::close(self.socket).await;
    }
}

/// An ingress session: where the hub is and the cookie that lets us in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub slug: String,
    pub entry: String,
    pub id: String,
}

/// Opens an ingress session for the floorlight add-on (`slug`, or found by name).
///
/// # Errors
/// See [`IngressError`].
pub async fn open_session(
    base: &str,
    access_token: &str,
    slug: Option<&str>,
    tls: &TlsConfig,
) -> Result<Session, IngressError> {
    let mut ha = HaCalls::open(base, access_token, tls).await?;
    let res = async {
        let slug = match slug {
            Some(s) => s.to_owned(),
            None => {
                let panels = ha
                    .call(get_panels_msg)
                    .await?
                    .map_err(IngressError::Other)?;
                find_slug(&panels).ok_or(IngressError::NoAddon)?
            }
        };
        let endpoint = format!("/addons/{slug}/info");
        let info = ha
            .call(|id| supervisor_msg(id, &endpoint, "get", None))
            .await?
            .map_err(|_| IngressError::NoAddon)?;
        let entry = entry_from_info(&info).ok_or(IngressError::NoAddon)?;
        let s = ha
            .call(|id| supervisor_msg(id, "/ingress/session", "post", None))
            .await?
            .map_err(|e| IngressError::Other(format!("no ingress session: {e}")))?;
        let id =
            session_from(&s).ok_or_else(|| IngressError::Other("no ingress session".into()))?;
        Ok(Session { slug, entry, id })
    }
    .await;
    ha.close().await;
    res
}

/// Confirms `session` so HA keeps it. `Ok(false)`: HA no longer knows it.
///
/// # Errors
/// See [`IngressError`].
pub async fn validate_session(
    base: &str,
    access_token: &str,
    session: &str,
    tls: &TlsConfig,
) -> Result<bool, IngressError> {
    let mut ha = HaCalls::open(base, access_token, tls).await?;
    let r = ha
        .call(|id| {
            supervisor_msg(
                id,
                "/ingress/validate_session",
                "post",
                Some(json!({"session": session})),
            )
        })
        .await;
    ha.close().await;
    Ok(r?.is_ok())
}

/// The hub WebSocket through ingress (`wss://` with the platform's trust; a plain `ws://`
/// only for a loopback HA, see [`base_url`]).
///
/// # Errors
/// [`IngressError::Refused`] when the proxy answers 401/403 (session gone),
/// [`IngressError::Other`] otherwise.
pub async fn connect_hub(
    base: &str,
    session: &Session,
    tls: &TlsConfig,
) -> Result<HaSocket, IngressError> {
    use tokio_tungstenite::Connector;
    let url = hub_ws_url(base, &session.entry);
    let mut req = url
        .as_str()
        .into_client_request()
        .map_err(|e| IngressError::Other(e.to_string()))?;
    let cookie = session_cookie(&session.id)
        .parse()
        .map_err(|_| IngressError::Other("bad session".into()))?;
    req.headers_mut().insert("cookie", cookie);
    let connector = if url.starts_with("wss://") {
        Connector::Rustls(tls.clone())
    } else {
        Connector::Plain
    };
    let fut = tokio_tungstenite::connect_async_tls_with_config(req, None, true, Some(connector));
    match tokio::time::timeout(CALL_TIMEOUT, fut).await {
        Err(_) => Err(IngressError::Other(
            "connecting through Home Assistant timed out".into(),
        )),
        Ok(Ok((ws, _))) => Ok(ws),
        Ok(Err(tokio_tungstenite::tungstenite::Error::Http(r)))
            if matches!(r.status().as_u16(), 401 | 403) =>
        {
            Err(IngressError::Refused(
                "the ingress session was refused".into(),
            ))
        }
        Ok(Err(e)) => Err(IngressError::Other(e.to_string())),
    }
}

/// Proves the add-on answers through ingress for this login: opens a session and the hub
/// WebSocket behind HA's proxy, then closes both. The app calls it before it stores a new
/// HA login, so a login without a reachable add-on is never kept (review phase-13 I3).
/// Blocking (its own runtime). Returns the add-on's slug, for the app to keep.
///
/// # Errors
/// [`IngressError::NoAddon`] without the add-on (or without access to it), the other
/// variants as in [`open_session`] and [`connect_hub`].
pub fn probe_addon(
    base: &str,
    access_token: &str,
    ca_pem: Option<&[u8]>,
) -> Result<String, IngressError> {
    let tls =
        tokio_transport::tls_config(ca_pem).map_err(|e| IngressError::Other(e.to_string()))?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(|e| IngressError::Other(e.to_string()))?;
    rt.block_on(async {
        let session = open_session(base, access_token, None, &tls).await?;
        let mut ws = connect_hub(base, &session, &tls).await?;
        let _ = tokio::time::timeout(CALL_TIMEOUT, ws.close(None)).await;
        Ok(session.slug)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_urls_are_checked_and_trimmed() {
        assert_eq!(
            base_url("https://ha.example.org/").unwrap(),
            "https://ha.example.org"
        );
        assert_eq!(
            base_url(" http://127.0.0.1:8123 ").unwrap(),
            "http://127.0.0.1:8123"
        );
        for bad in [
            "ha.local",
            "ftp://x",
            "https://",
            "https://x/lovelace",
            "https://u@x",
            "https://x?a",
        ] {
            assert!(base_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn plain_http_is_refused_unless_the_host_is_this_device() {
        for bad in [
            "http://192.168.1.5:8123",
            "http://homeassistant.local:8123",
            "http://ha.example.org",
            "http://[fd00::5]:8123",
            "http://127.0.0.1.evil.example",
        ] {
            assert_eq!(base_url(bad), Err(IngressError::NotHttps), "{bad}");
        }
        for ok in [
            "http://localhost:8123",
            "http://127.0.0.1",
            "http://[::1]:8123",
            "https://192.168.1.5:8123",
        ] {
            assert!(base_url(ok).is_ok(), "{ok}");
        }
    }

    #[test]
    fn websocket_urls_follow_the_scheme() {
        assert_eq!(
            ha_ws_url("https://ha.example.org"),
            "wss://ha.example.org/api/websocket"
        );
        assert_eq!(
            ha_ws_url("http://10.0.0.2:8123"),
            "ws://10.0.0.2:8123/api/websocket"
        );
        assert_eq!(
            hub_ws_url("https://h", "/api/hassio_ingress/AbC_1-x/"),
            "wss://h/api/hassio_ingress/AbC_1-x/ws"
        );
    }

    #[test]
    fn supervisor_calls_are_shaped_like_the_frontend() {
        let v: Value = serde_json::from_str(&supervisor_msg(
            3,
            "/ingress/validate_session",
            "post",
            Some(json!({"session": "abc"})),
        ))
        .unwrap();
        assert_eq!(v["type"], "supervisor/api");
        assert_eq!(v["id"], 3);
        assert_eq!(v["method"], "post");
        assert_eq!(v["data"]["session"], "abc");
        let v: Value =
            serde_json::from_str(&supervisor_msg(4, "/addons/x/info", "get", None)).unwrap();
        assert!(v.get("data").is_none());
    }

    #[test]
    fn results_match_their_request() {
        assert_eq!(
            result_for(
                r#"{"id":2,"type":"result","success":true,"result":{"a":1}}"#,
                2
            ),
            Some(Ok(json!({"a": 1})))
        );
        assert_eq!(
            result_for(
                r#"{"id":2,"type":"result","success":false,"error":{"code":"x","message":"nope"}}"#,
                2
            ),
            Some(Err("nope".into()))
        );
        assert_eq!(
            result_for(r#"{"id":1,"type":"result","success":true}"#, 2),
            None
        );
        assert_eq!(result_for(r#"{"type":"event"}"#, 2), None);
        assert_eq!(result_for("garbage", 2), None);
    }

    #[test]
    fn the_addon_is_found_among_the_panels() {
        let panels = json!({
            "lovelace": {"component_name": "lovelace", "config": {"mode": "storage"}},
            "a0d7b954_vscode": {"component_name": "custom", "title": "Studio Code Server",
                                "config": {"ingress": "a0d7b954_vscode"}},
            "5f3c2b1a_floorlight": {"component_name": "custom", "title": "floorlight",
                                    "config": {"ingress": "5f3c2b1a_floorlight"}}
        });
        assert_eq!(find_slug(&panels).as_deref(), Some("5f3c2b1a_floorlight"));
        let renamed =
            json!({"x": {"title": "Our house", "config": {"ingress": "local_floorlight"}}});
        assert_eq!(find_slug(&renamed).as_deref(), Some("local_floorlight"));
        assert_eq!(find_slug(&json!({"lovelace": {"config": null}})), None);
        assert_eq!(find_slug(&json!([])), None);
    }

    #[test]
    fn ingress_entries_and_sessions_are_validated() {
        assert_eq!(
            entry_from_info(&json!({"ingress_entry": "/api/hassio_ingress/tok-1_A"})).as_deref(),
            Some("/api/hassio_ingress/tok-1_A")
        );
        assert_eq!(
            entry_from_info(&json!({"ingress_url": "/api/hassio_ingress/t/"})).as_deref(),
            Some("/api/hassio_ingress/t")
        );
        for bad in [
            "/api/hassio_ingress/",
            "/elsewhere/x",
            "/api/hassio_ingress/a/../b",
            "https://evil/api/hassio_ingress/x",
        ] {
            assert_eq!(
                entry_from_info(&json!({ "ingress_entry": bad })),
                None,
                "{bad}"
            );
        }
        assert_eq!(
            session_from(&json!({"session": "abc123"})).as_deref(),
            Some("abc123")
        );
        assert_eq!(session_from(&json!({"session": "a;b"})), None);
        assert_eq!(session_from(&json!({})), None);
        assert_eq!(session_cookie("abc"), "ingress_session=abc");
    }
}
