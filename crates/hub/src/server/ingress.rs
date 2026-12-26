//! The Home Assistant ingress listener (P8.13.2, ADR 0048, plan D39).
//!
//! The add-on's panel reaches the hub through the Supervisor's ingress proxy on a second
//! port. The proxy has already logged the HA user in, so there is no pairing here:
//! - only the proxy's address may connect ([`SUPERVISOR_PROXY`]); every other peer gets 403
//! - the proxy names the HA user in `X-Remote-User-Id`; the I/O loop maps it to a role
//!   (HA admins → admin, everyone else → controller, [`crate::roles::IngressRoles`])
//! - the proxy strips its path prefix and sends it in `X-Ingress-Path`; the page gets a
//!   `<base href>` with it, so the client's relative URLs go back through the proxy
//!
//! The pairing port (7420) is untouched: its clients still pair with a code.

use std::net::IpAddr;

use axum::Router;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use floorlight_protocol::{DeviceId, Role};

use super::http::{accept_encoding, font_response};
use super::{ConnInfo, HubHandle, Transport, WebSwitch, accept_upgrade, upgrade_key, web_assets};

/// The Supervisor's ingress proxy inside HA's internal network.
pub const SUPERVISOR_PROXY: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(172, 30, 32, 2));

/// The device id of every ingress session (it is not in the pairing registry; the HA user
/// is the identity).
pub const INGRESS_DEVICE: DeviceId = DeviceId(u32::MAX);

/// How the ingress listener runs.
pub struct IngressConfig {
    pub listener: std::net::TcpListener,
    /// The only peer allowed ([`SUPERVISOR_PROXY`] in the add-on; loopback in tests).
    pub proxy: IpAddr,
    /// The `web` setting: serve the page.
    pub web: WebSwitch,
}

#[derive(Clone)]
struct IngressState {
    hub: HubHandle,
    proxy: IpAddr,
    web: WebSwitch,
}

/// Runs the ingress listener until the I/O loop goes away.
pub async fn serve_ingress(cfg: IngressConfig, hub: HubHandle) -> std::io::Result<()> {
    cfg.listener.set_nonblocking(true)?;
    let listener = tokio::net::TcpListener::from_std(cfg.listener)?;
    let closed = hub.tx.clone();
    let app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/ws", get(ws))
        .route("/ws/web", get(ws_web))
        .route("/auth", get(auth))
        .route("/", get(index))
        .route("/fonts/{name}", get(font))
        .route(
            "/api/web/geometry",
            get(api_web_geometry_get)
                .post(api_web_geometry_post)
                .layer(axum::extract::DefaultBodyLimit::max(super::HOUSE_API_MAX)),
        )
        .route("/api/web/presets", get(api_web_presets))
        .fallback(get(asset))
        .with_state(IngressState {
            hub,
            proxy: cfg.proxy,
            web: cfg.web,
        });
    super::listener::accept_loop(listener, None, app, async move { closed.closed().await }).await;
    Ok(())
}

/// The HA user's role, or the refusal: a foreign peer (403), no user header (401).
async fn user_role(
    st: &IngressState,
    conn: &ConnInfo,
    headers: &HeaderMap,
) -> Result<Role, (StatusCode, &'static str)> {
    if conn.peer.ip() != st.proxy {
        tracing::info!(peer = %conn.peer, "ingress request from a foreign peer refused");
        return Err((StatusCode::FORBIDDEN, "only the Supervisor proxy"));
    }
    let user = headers
        .get("x-remote-user-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .ok_or((StatusCode::UNAUTHORIZED, "no Home Assistant user"))?;
    st.hub
        .ingress_role(user.to_owned())
        .await
        .ok_or((StatusCode::SERVICE_UNAVAILABLE, "the hub is stopping"))
}

/// The HA user's name for the Devices tab: the display name the Supervisor forwards,
/// else the user name, else the user id (ADR 0054).
fn ingress_user_name(headers: &HeaderMap) -> String {
    [
        "x-remote-user-display-name",
        "x-remote-user-name",
        "x-remote-user-id",
    ]
    .iter()
    .find_map(|h| {
        headers
            .get(*h)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|v| !v.is_empty())
    })
    .unwrap_or("")
    .chars()
    .take(64)
    .collect()
}

async fn ws(
    State(st): State<IngressState>,
    axum::Extension(conn): axum::Extension<ConnInfo>,
    req: Request,
) -> Response {
    let role = match user_role(&st, &conn, req.headers()).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let Some(key) = upgrade_key(req.headers()) else {
        return (StatusCode::BAD_REQUEST, "expected a WebSocket upgrade").into_response();
    };
    // the proxy is inside HA; the browser's leg is HA's own (HTTPS through Nabu Casa or
    // the user's setup), so this session counts as neither secure nor local
    let user = ingress_user_name(req.headers());
    accept_upgrade(
        req,
        &key,
        role,
        INGRESS_DEVICE,
        Transport::default(),
        Some(user),
        st.hub,
    )
}

async fn ws_web(
    State(st): State<IngressState>,
    axum::Extension(conn): axum::Extension<ConnInfo>,
    req: Request,
) -> Response {
    let role = match user_role(&st, &conn, req.headers()).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    if !st.web.is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(key) = upgrade_key(req.headers()) else {
        return (StatusCode::BAD_REQUEST, "expected a WebSocket upgrade").into_response();
    };
    let user = ingress_user_name(req.headers());
    super::web_api::accept_web_upgrade(
        req,
        &key,
        role,
        INGRESS_DEVICE,
        Transport::default(),
        Some(user),
        st.hub,
    )
}

async fn api_web_geometry_get(
    State(st): State<IngressState>,
    axum::Extension(conn): axum::Extension<ConnInfo>,
    uri: axum::http::Uri,
    headers: HeaderMap,
) -> Response {
    if let Err(e) = user_role(&st, &conn, &headers).await {
        return e.into_response();
    }
    if !st.web.is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    super::web_api::geometry_get_response(&st.hub, uri.query()).await
}

async fn api_web_geometry_post(
    State(st): State<IngressState>,
    axum::Extension(conn): axum::Extension<ConnInfo>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(e) = user_role(&st, &conn, &headers).await {
        return e.into_response();
    }
    if !st.web.is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    super::web_api::geometry_post_response(&body)
}

async fn api_web_presets(
    State(st): State<IngressState>,
    axum::Extension(conn): axum::Extension<ConnInfo>,
    headers: HeaderMap,
) -> Response {
    if let Err(e) = user_role(&st, &conn, &headers).await {
        return e.into_response();
    }
    if !st.web.is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    super::web_api::presets_response()
}

async fn index(
    State(st): State<IngressState>,
    axum::Extension(conn): axum::Extension<ConnInfo>,
    headers: HeaderMap,
) -> Response {
    if let Err(e) = user_role(&st, &conn, &headers).await {
        return e.into_response();
    }
    if !st.web.is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(html) = web_assets::raw("index.html") else {
        return (
            StatusCode::NOT_FOUND,
            "this hub was built without the web client (cargo xtask web-build, --features web)",
        )
            .into_response();
    };
    let prefix = headers
        .get("x-ingress-path")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let body = ingress_index(&String::from_utf8_lossy(html), prefix);
    let mut res = (StatusCode::OK, body).into_response();
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    // Home Assistant embeds the panel in a same-origin iframe
    h.insert(
        header::X_FRAME_OPTIONS,
        HeaderValue::from_static("SAMEORIGIN"),
    );
    res
}

/// `GET /auth` under ingress: `204` while the Supervisor forwarded a valid HA user, else
/// `401` or `403`. Lets the web client verify its panel session after a failed upgrade.
async fn auth(
    State(st): State<IngressState>,
    axum::Extension(conn): axum::Extension<ConnInfo>,
    headers: HeaderMap,
) -> Response {
    if let Err(e) = user_role(&st, &conn, &headers).await {
        return e.into_response();
    }
    if !st.web.is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    (
        StatusCode::NO_CONTENT,
        [(header::CACHE_CONTROL, "no-store")],
    )
        .into_response()
}

async fn font(
    State(st): State<IngressState>,
    axum::Extension(conn): axum::Extension<ConnInfo>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Response {
    if let Err(e) = user_role(&st, &conn, &headers).await {
        return e.into_response();
    }
    if !st.web.is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    font_response(&name)
}

async fn asset(
    State(st): State<IngressState>,
    axum::Extension(conn): axum::Extension<ConnInfo>,
    uri: axum::http::Uri,
    headers: HeaderMap,
) -> Response {
    if let Err(e) = user_role(&st, &conn, &headers).await {
        return e.into_response();
    }
    if !st.web.is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    web_assets::serve(uri.path(), accept_encoding(&headers))
}

/// Whether `p` is a plausible ingress prefix (`/api/hassio_ingress/<token>`): it goes into
/// the page, so only path characters are allowed.
fn valid_prefix(p: &str) -> bool {
    p.starts_with('/')
        && !p.contains("//")
        && p.len() <= 256
        && p.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'.'))
}

/// The web client's page with `<base href="<prefix>/">`, so every relative URL (the
/// script, the WebSocket, fonts, artwork) goes back through the ingress proxy. An invalid
/// or missing prefix leaves the page as it is.
pub fn ingress_index(html: &str, prefix: &str) -> String {
    let prefix = prefix.trim_end_matches('/');
    if prefix.is_empty() || !valid_prefix(prefix) {
        return html.to_owned();
    }
    let tag = format!("<base href=\"{prefix}/\">");
    match html.find("<head>") {
        Some(i) => {
            let at = i + "<head>".len();
            format!("{}{tag}{}", &html[..at], &html[at..])
        }
        None => format!("{tag}{html}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P8.13.2: the page carries the ingress prefix as its base; anything that is not a
    /// plain path is ignored (it ends up in the HTML).
    #[test]
    fn ingress_paths_are_prefixed() {
        let html = "<!doctype html><html><head><title>x</title></head></html>";
        let out = ingress_index(html, "/api/hassio_ingress/AbC-12_x");
        assert!(
            out.contains("<head><base href=\"/api/hassio_ingress/AbC-12_x/\"><title>"),
            "{out}"
        );
        assert_eq!(
            ingress_index(html, "/api/hassio_ingress/abc/"),
            ingress_index(html, "/api/hassio_ingress/abc")
        );
        for bad in ["", "api/x", "/x\"><script>", "/x y", "//evil.example/x"] {
            assert_eq!(ingress_index(html, bad), html, "{bad}");
        }
    }
}
