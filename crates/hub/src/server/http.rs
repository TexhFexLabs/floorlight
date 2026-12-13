//! Plain HTTP routes: `POST /pair` (native clients: postcard; browsers: a form, P3.3.2),
//! `GET /pair` (the browser's pairing page), `GET /` (the web client, for paired
//! browsers) and `POST /local/code` (the `floorlight hub pair` command on the hub).

use axum::Extension;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use floorlight_protocol::{PairRequest, decode, encode};

use super::{AppState, ConnInfo, HubEvent, Transport};
use crate::pairing::{PairError, ct_eq};
use crate::roles;

/// Request bodies on these routes are small.
pub const MAX_BODY: usize = 4096;

/// The header that carries `hub/cli.secret`.
pub const SECRET_HEADER: &str = "x-floorlight-secret";

/// The browser's device token.
pub const COOKIE: &str = "fl_token";

/// How long a browser stays paired without a visit: 400 days, the longest lifetime
/// browsers accept. Revoking the device ends it at once.
const COOKIE_MAX_AGE_S: u32 = 400 * 24 * 3600;

/// The browser's pairing page (no wasm).
const PAIR_PAGE: &str = include_str!("../../web/pair.html");

/// `POST /pair`: a postcard [`PairRequest`] → a postcard `PairResponse`; or, from a
/// browser, the pairing form → the token cookie and `303 → /`.
pub async fn pair(
    State(st): State<AppState>,
    Extension(conn): Extension<ConnInfo>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if is_form(&headers) {
        if !st.web.is_on() {
            return StatusCode::NOT_FOUND.into_response();
        }
        return pair_form(st, conn, &headers, &body, &kept_query(uri.query())).await;
    }
    let Ok(req) = decode::<PairRequest>(&body) else {
        return (StatusCode::BAD_REQUEST, "expected a pairing request").into_response();
    };
    // the certificate this connection was served with (zeros over plain HTTP); the
    // request's proof must be over it (ADR 0037, review M10)
    let cert_fp = Some(conn.cert_fp);
    let answer = st
        .hub
        .ask(|reply| HubEvent::Pair {
            req,
            cert_fp,
            reply,
        })
        .await;
    match answer {
        Some(Ok(res)) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/octet-stream")],
            encode(&res),
        )
            .into_response(),
        Some(Err(e)) => pair_error(e),
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn pair_error(e: PairError) -> Response {
    let status = match e {
        PairError::Wrong | PairError::Expired | PairError::FingerprintMismatch => {
            StatusCode::FORBIDDEN
        }
        PairError::Locked { .. } => StatusCode::TOO_MANY_REQUESTS,
        PairError::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    (status, e.to_string()).into_response()
}

/// `POST /local/code?role=<role>` from loopback with the CLI secret →
/// `"<code> <expires_ms> [<fingerprint hex>]"`: the fingerprint of the certificate the
/// hub serves, which is what the user compares (ADR 0037, review M5).
pub async fn local_code(
    State(st): State<AppState>,
    Extension(conn): Extension<ConnInfo>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let secret = headers
        .get(SECRET_HEADER)
        .map(|v| v.as_bytes())
        .unwrap_or_default();
    let secret_ok = !st.cli_secret.is_empty() && ct_eq(secret, st.cli_secret.as_bytes());
    if !conn.peer.ip().is_loopback() || !secret_ok {
        return (StatusCode::FORBIDDEN, "not allowed").into_response();
    }
    let role = uri
        .query()
        .unwrap_or_default()
        .split('&')
        .find_map(|kv| kv.strip_prefix("role="))
        .and_then(roles::parse);
    let Some(role) = role else {
        return (StatusCode::BAD_REQUEST, "role=viewer|controller|admin").into_response();
    };
    match st
        .hub
        .ask(|reply| HubEvent::IssueCode { role, reply })
        .await
    {
        Some(c) => {
            let fp = st
                .fingerprint
                .map(|fp| format!(" {}", crate::pairing::hex(&fp)))
                .unwrap_or_default();
            format!("{} {}{fp}\n", c.code, c.expires_ms).into_response()
        }
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn is_form(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            v.split(';').next().is_some_and(|t| {
                t.trim()
                    .eq_ignore_ascii_case("application/x-www-form-urlencoded")
            })
        })
}

/// Decodes one `application/x-www-form-urlencoded` value (`+` and `%XX`); `None` if it is
/// not valid UTF-8 after decoding.
pub fn form_decode(v: &str) -> Option<String> {
    let mut out = Vec::with_capacity(v.len());
    let b = v.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                // exactly two hex digits (`from_str_radix` alone would take a sign)
                let hex = &b[i + 1..i + 3];
                if !hex.iter().all(u8::is_ascii_hexdigit) {
                    return None;
                }
                out.push(u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?);
                i += 2;
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8(out).ok()
}

/// The value of `key` in a form body or query string.
pub fn form_value(body: &str, key: &str) -> Option<String> {
    body.split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == key)
        .and_then(|(_, v)| form_decode(v))
}

fn redirect(to: &str) -> Response {
    let mut res = StatusCode::SEE_OTHER.into_response();
    if let Ok(v) = HeaderValue::from_str(to) {
        res.headers_mut().insert(header::LOCATION, v);
    }
    res
}

/// The pairing form: a code and a device name, no fingerprint proof (a browser cannot
/// see the certificate; it relies on HTTPS or the LAN, see the remote-access guide).
/// The client's own options (`?stats=1`, `?backend=webgl2`, `?demo`) carried through
/// the pairing redirects: only known keys with short alphanumeric values, so nothing
/// else from the request reaches a `Location` header or the page. `""` or `?a=b&…`.
pub fn kept_query(query: Option<&str>) -> String {
    const KEYS: [&str; 3] = ["stats", "backend", "demo"];
    let safe = |v: &str| {
        v.len() <= 16
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    let kept: Vec<&str> = query
        .unwrap_or_default()
        .split('&')
        .filter(|kv| {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            KEYS.contains(&k) && safe(v)
        })
        .collect();
    if kept.is_empty() {
        String::new()
    } else {
        format!("?{}", kept.join("&"))
    }
}

async fn pair_form(
    st: AppState,
    conn: ConnInfo,
    headers: &HeaderMap,
    body: &[u8],
    kept: &str,
) -> Response {
    let secure = Transport::of(conn.tls, conn.peer.ip(), headers).secure;
    // another website could post codes from the owner's browser and keep pairing locked
    // (review M8): a browser sends `Origin` and/or `Sec-Fetch-Site` with a POST
    if let Some(origin) = headers.get(header::ORIGIN)
        && !super::same_origin(origin, headers.get(header::HOST), secure)
    {
        return (StatusCode::FORBIDDEN, "foreign origin").into_response();
    }
    if let Some(site) = headers
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        && !site.eq_ignore_ascii_case("same-origin")
        && !site.eq_ignore_ascii_case("none")
    {
        return (StatusCode::FORBIDDEN, "foreign origin").into_response();
    }
    let body = String::from_utf8_lossy(body);
    let code = form_value(&body, "code").unwrap_or_default();
    let name = form_value(&body, "name")
        .map(|n| n.trim().chars().take(64).collect::<String>())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Browser".into());
    let req = PairRequest {
        code: code.trim().into(),
        name: name.into(),
        fp_proof: None,
    };
    // a browser cannot see the certificate: no proof (ADR 0037)
    let cert_fp = None;
    let answer = st
        .hub
        .ask(|reply| HubEvent::Pair {
            req,
            cert_fp,
            reply,
        })
        .await;
    match answer {
        Some(Ok(res)) => {
            let cookie = format!(
                "{COOKIE}={}; HttpOnly; SameSite=Strict; Path=/; Max-Age={COOKIE_MAX_AGE_S}{}",
                res.token,
                if secure { "; Secure" } else { "" }
            );
            let mut r = redirect(&format!("/{kept}"));
            if let Ok(v) = HeaderValue::from_str(&cookie) {
                r.headers_mut().insert(header::SET_COOKIE, v);
            }
            r
        }
        Some(Err(e)) => {
            let error = match e {
                PairError::Locked { .. } => "locked",
                PairError::Unavailable => "unavailable",
                _ => "wrong",
            };
            let more = kept.replacen('?', "&", 1);
            redirect(&format!("/pair?error={error}{more}"))
        }
        None => redirect("/pair?error=unavailable"),
    }
}

/// The pairing page's texts (P6.4.1): German or English, by the browser's
/// `Accept-Language`, never both at once.
struct PairTexts {
    lang: &'static str,
    title: &'static str,
    h1: &'static str,
    hint: &'static str,
    code: &'static str,
    code_help: &'static str,
    name: &'static str,
    name_value: &'static str,
    button: &'static str,
    busy: &'static str,
    wrong: &'static str,
    locked: &'static str,
    unavailable: &'static str,
}

const PAIR_EN: PairTexts = PairTexts {
    lang: "en",
    title: "floorlight – pair this browser",
    h1: "Pair this browser",
    hint: "Enter the 6-digit code to use floorlight in this browser.",
    code: "Pairing code",
    code_help: "Create one in floorlight under Settings → Devices, or on the hub with",
    name: "Name of this device",
    name_value: "Browser",
    button: "Pair browser",
    busy: "Pairing…",
    wrong: "Wrong or expired code.",
    locked: "Too many wrong codes; wait a minute.",
    unavailable: "The hub cannot pair right now.",
};

const PAIR_DE: PairTexts = PairTexts {
    lang: "de",
    title: "floorlight – Browser koppeln",
    h1: "Browser koppeln",
    hint: "Gib den 6-stelligen Code ein, um floorlight in diesem Browser zu nutzen.",
    code: "Kopplungscode",
    code_help: "Erzeuge ihn in floorlight unter Einstellungen → Geräte oder am Hub mit",
    name: "Name dieses Geräts",
    name_value: "Browser",
    button: "Browser koppeln",
    busy: "Wird gekoppelt…",
    wrong: "Falscher oder abgelaufener Code.",
    locked: "Zu viele falsche Codes; warte eine Minute.",
    unavailable: "Der Hub kann gerade nicht koppeln.",
};

/// German if the browser's first language with a quality above 0 is German.
fn pair_texts(headers: &axum::http::HeaderMap) -> &'static PairTexts {
    let first = headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.split(',')
                .map(|t| {
                    t.split(';')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase()
                })
                .find(|t| !t.is_empty() && t != "*")
        });
    match first.as_deref() {
        Some(t) if t == "de" || t.starts_with("de-") => &PAIR_DE,
        _ => &PAIR_EN,
    }
}

/// The `code` query value if it is exactly six ASCII digits.
fn prefill_code(query: Option<&str>) -> String {
    query
        .and_then(|q| form_value(q, "code"))
        .filter(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_digit()))
        .map(|c| c.to_string())
        .unwrap_or_default()
}

/// `GET /pair`: the pairing page. Only known error codes are shown, nothing from the
/// request is echoed into the page.
pub async fn pair_page(
    State(st): State<AppState>,
    uri: Uri,
    headers: axum::http::HeaderMap,
) -> Response {
    if !st.web.is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let t = pair_texts(&headers);
    let msg = match uri.query().and_then(|q| form_value(q, "error")).as_deref() {
        Some("wrong") => t.wrong,
        Some("locked") => t.locked,
        Some("unavailable") => t.unavailable,
        _ => "",
    };
    let filled = PAIR_PAGE
        .replace("{{lang}}", t.lang)
        .replace("{{title}}", t.title)
        .replace("{{h1}}", t.h1)
        .replace("{{hint}}", t.hint)
        .replace("{{code_help}}", t.code_help)
        .replace("{{code}}", t.code)
        .replace("{{name}}", t.name)
        .replace("{{name_value}}", t.name_value)
        .replace("{{button}}", t.button)
        .replace("{{busy}}", t.busy)
        .replace("{{version}}", env!("CARGO_PKG_VERSION"))
        // the QR code's URL fills the code in (P6.6.3): exactly six digits, else nothing
        .replace("{{code_value}}", &prefill_code(uri.query()));
    // the form posts back with the client's options (kept_query lets only safe
    // characters through; `&` is escaped for the attribute)
    let action = format!("/pair{}", kept_query(uri.query())).replace('&', "&amp;");
    let page = filled.replace("action=\"/pair\"", &format!("action=\"{action}\""));
    let page = if msg.is_empty() {
        page
    } else {
        page.replace(
            "<!--error-->",
            &format!("<p class=\"alert\" role=\"alert\">{ALERT_ICON}<span>{msg}</span></p>"),
        )
    };
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            // never cache a page that may prefill `?code=123456`, never leak it in Referer
            // to another site, and never allow framing (clickjacking). `same-origin`, not
            // `no-referrer`: with `no-referrer` browsers post the form with `Origin: null`
            // and the origin check refuses the pairing (owner test 1.3.0-rc.1)
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "same-origin"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::X_FRAME_OPTIONS, "DENY"),
        ],
        page,
    )
        .into_response()
}

/// The pairing page's error icon (lucide `circle-alert`), inline like the logo.
const ALERT_ICON: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="10"/><path d="M12 8v4"/><path d="M12 16h.01"/></svg>"#;

/// The Geist files the pairing page uses (P8.6.5): vendored TTFs of `floorlight-ui`.
/// TrueType rather than WOFF2: converting would need a Brotli encoder, a new dependency
/// (plan decision D26); every supported browser reads TrueType.
const FONTS: [(&str, &[u8]); 4] = [
    (
        "geist-600.ttf",
        include_bytes!("../../../ui/assets/fonts/Geist-SemiBold.ttf"),
    ),
    (
        "geist-400.ttf",
        include_bytes!("../../../ui/assets/fonts/Geist-Regular.ttf"),
    ),
    (
        "geist-500.ttf",
        include_bytes!("../../../ui/assets/fonts/Geist-Medium.ttf"),
    ),
    (
        "geist-mono-400.ttf",
        include_bytes!("../../../ui/assets/fonts/GeistMono-Regular.ttf"),
    ),
];

/// One font file with a year-long cache, or 404.
pub(crate) fn font_response(name: &str) -> Response {
    match FONTS.iter().find(|(n, _)| *n == name) {
        Some((_, bytes)) => (
            [
                (header::CONTENT_TYPE, "font/ttf"),
                (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            ],
            *bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `GET /fonts/{name}`: the pairing page's fonts (P8.6.5).
pub async fn font(State(st): State<AppState>, Path(name): Path<String>) -> Response {
    if !st.web.is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    font_response(&name)
}

/// The `fl_token` cookie's value.
pub fn cookie_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|c| c.trim().strip_prefix(COOKIE)?.strip_prefix('='))
        .filter(|t| !t.is_empty())
}

/// `GET /`: the web client for a paired browser, otherwise the pairing page.
pub async fn root(State(st): State<AppState>, uri: Uri, headers: HeaderMap) -> Response {
    if !st.web.is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let to_pair = || redirect(&format!("/pair{}", kept_query(uri.query())));
    let Some(token) = cookie_token(&headers).map(str::to_owned) else {
        return to_pair();
    };
    if st.hub.authenticate(token).await.is_none() {
        return to_pair();
    }
    if !super::web_assets::embedded() {
        return (
            StatusCode::NOT_FOUND,
            "this hub was built without the web client (cargo xtask web-build, --features web)",
        )
            .into_response();
    }
    super::web_assets::serve("index.html", accept_encoding(&headers))
}

/// `GET /auth`: `204` while the browser's cookie belongs to a paired device, else `401`.
/// The web client asks after an upgrade that failed before any frame, to tell a revoked
/// or expired pairing (go to `/pair`) from a hub that is down (keep retrying; review M3).
pub async fn auth(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if !st.web.is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let paired = match cookie_token(&headers).map(str::to_owned) {
        Some(token) => st.hub.authenticate(token).await.is_some(),
        None => false,
    };
    let status = if paired {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::UNAUTHORIZED
    };
    (status, [(header::CACHE_CONTROL, "no-store")]).into_response()
}

pub(crate) fn accept_encoding(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
}

/// Every other `GET`: an embedded file (the client's script and wasm, the manifest, the
/// service worker, icons) or `404`. `index.html` is only served through [`root`] after
/// cookie authentication.
pub async fn asset(State(st): State<AppState>, uri: Uri, headers: HeaderMap) -> Response {
    if !st.web.is_on() {
        return StatusCode::NOT_FOUND.into_response();
    }
    if uri.path().trim_start_matches('/') == "index.html" {
        return redirect("/pair");
    }
    super::web_assets::serve(uri.path(), accept_encoding(&headers))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P8.6.5: the pairing page's fonts are served from the hub with a year-long cache and
    /// the TrueType type; unknown names are 404.
    #[test]
    fn hub_serves_fonts_with_cache_headers() {
        let r = font_response("geist-400.ttf");
        assert_eq!(r.status(), StatusCode::OK);
        let h = |n| {
            r.headers()
                .get(n)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
        };
        assert_eq!(h(header::CONTENT_TYPE), "font/ttf");
        assert!(h(header::CACHE_CONTROL).contains("max-age=31536000"));
        for name in ["geist-600.ttf", "geist-500.ttf", "geist-mono-400.ttf"] {
            assert_eq!(font_response(name).status(), StatusCode::OK, "{name}");
        }
        assert_eq!(font_response("../secret").status(), StatusCode::NOT_FOUND);
    }

    /// P8.6.5: six code boxes for scripts, and the single code field that works without.
    #[test]
    fn pair_page_contains_six_boxes_and_fallback_input() {
        assert_eq!(PAIR_PAGE.matches("class=\"box\"").count(), 6);
        assert!(PAIR_PAGE.contains("name=\"code\""));
        assert!(PAIR_PAGE.contains("<noscript>") || PAIR_PAGE.contains("class=\"fallback\""));
        assert!(PAIR_PAGE.contains("/fonts/geist-400.ttf"));
        // no emoji or symbol icons: the logo is an inline SVG
        assert!(PAIR_PAGE.contains("<svg"));
    }

    /// Phase 6 review M1: only six digits reach the page; everything else is dropped.
    #[test]
    fn pair_page_prefills_only_a_six_digit_code() {
        assert_eq!(prefill_code(Some("code=123456")), "123456");
        assert_eq!(prefill_code(Some("x=1&code=654321")), "654321");
        for bad in [
            "code=12345",
            "code=1234567",
            "code=12345a",
            "code=%22%3E%3Cscript%3E",
            "code=",
            "name=123456",
        ] {
            assert_eq!(prefill_code(Some(bad)), "", "{bad}");
        }
        assert_eq!(prefill_code(None), "");
    }

    #[test]
    fn form_values_are_decoded() {
        assert_eq!(
            form_value("code=123456&name=K%C3%BCche+Panel", "name").as_deref(),
            Some("Küche Panel")
        );
        assert_eq!(form_value("code=123456", "code").as_deref(), Some("123456"));
        assert_eq!(form_value("code=1", "name"), None);
        assert_eq!(form_decode("%zz"), None);
        // review N5: exactly two hex digits, no sign
        assert_eq!(form_decode("%+1"), None);
        assert_eq!(form_decode("%-1x"), None);
        assert_eq!(form_decode("%4a").as_deref(), Some("J"));
        assert_eq!(form_decode("50%"), Some("50%".into()));
    }

    #[test]
    fn the_token_cookie_is_found_among_others() {
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("a=1; fl_token=abc; b=2"),
        );
        assert_eq!(cookie_token(&h), Some("abc"));
        h.insert(header::COOKIE, HeaderValue::from_static("fl_tokenx=abc"));
        assert_eq!(cookie_token(&h), None);
    }
}
