//! Browser pairing and WebSocket authentication (P3.3.2, review focus 1).
#![cfg(feature = "server")]

use std::net::TcpListener;
use std::path::PathBuf;
use std::time::Duration;

use floorlight_hub::fanout::SessionId;
use floorlight_hub::pin::pinned_client_config;
use floorlight_hub::registry::Registry;
use floorlight_hub::server::{self, HubCert, HubEvent, ServerConfig};
use floorlight_protocol::Role;
use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

fn temp_dir(tag: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("fl-web-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

struct Hub {
    addr: String,
    fingerprint: [u8; 32],
    codes: Vec<Box<str>>,
    _dir: PathBuf,
}

/// A hub with a test-driven event loop: pairing and authentication through a real
/// registry; sessions are opened and then ignored.
async fn hub() -> Hub {
    let dir = temp_dir("hub");
    let cert = HubCert::load_or_create(&dir).unwrap();
    let mut registry = Registry::open(dir.join("devices.toml")).unwrap();
    let codes = (0..2)
        .map(|_| registry.issue(Role::Controller, now_ms()).code)
        .collect();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let fingerprint = cert.fingerprint();
    let (handle, mut rx) = server::channel();
    tokio::spawn(server::serve(
        ServerConfig {
            listener,
            cli_secret: String::new(),
            tls: Some(cert),
            web: Default::default(),
        },
        handle,
    ));
    tokio::spawn(async move {
        let mut outlets = Vec::new();
        let mut next = 0;
        while let Some(ev) = rx.recv().await {
            match ev {
                HubEvent::Pair {
                    req,
                    cert_fp,
                    reply,
                } => {
                    let _ = reply.send(registry.pair(&req, cert_fp.as_ref(), now_ms()));
                }
                HubEvent::Auth { token, reply } => {
                    let _ = reply.send(registry.authenticate(&token, now_ms()));
                }
                HubEvent::Open { outlet, reply, .. } => {
                    next += 1;
                    outlets.push(outlet);
                    let _ = reply.send(SessionId(next));
                }
                _ => {}
            }
        }
    });
    Hub {
        addr,
        fingerprint,
        codes,
        _dir: dir,
    }
}

struct Answer {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case(name).then(|| v.trim())
        })
    }
}

/// Sends a request and reads the response head (the body is not needed; an upgraded
/// connection never ends).
async fn send<S: AsyncRead + AsyncWrite + Unpin>(
    s: &mut S,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Answer {
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\n");
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
    s.write_all(head.as_bytes()).await.unwrap();
    s.write_all(body).await.unwrap();
    let mut raw = Vec::new();
    let mut buf = [0u8; 1024];
    while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = tokio::time::timeout(Duration::from_secs(5), s.read(&mut buf))
            .await
            .expect("an answer within 5 s")
            .unwrap();
        assert!(n > 0, "connection closed before the head");
        raw.extend_from_slice(&buf[..n]);
    }
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let head = String::from_utf8_lossy(&raw[..end]).into_owned();
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    let len: usize = head
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())?
        })
        .unwrap_or(0);
    while raw.len() < end + len {
        let n = tokio::time::timeout(Duration::from_secs(5), s.read(&mut buf))
            .await
            .expect("the body within 5 s")
            .unwrap();
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&buf[..n]);
    }
    let body = raw[end..].to_vec();
    Answer { status, head, body }
}

async fn plain(hub: &Hub) -> TcpStream {
    TcpStream::connect(&hub.addr).await.unwrap()
}

async fn tls(hub: &Hub) -> tokio_rustls::client::TlsStream<TcpStream> {
    let connector =
        tokio_rustls::TlsConnector::from(pinned_client_config(hub.fingerprint).unwrap());
    let tcp = TcpStream::connect(&hub.addr).await.unwrap();
    connector
        .connect(ServerName::try_from("localhost").unwrap(), tcp)
        .await
        .unwrap()
}

const FORM: (&str, &str) = ("Content-Type", "application/x-www-form-urlencoded");

async fn pair_form<S: AsyncRead + AsyncWrite + Unpin>(s: &mut S, code: &str) -> Answer {
    let body = format!("code={code}&name=Phone+Safari");
    send(s, "POST", "/pair", &[FORM], body.as_bytes()).await
}

/// The browser's token from a pairing answer's `Set-Cookie`.
fn cookie_token(a: &Answer) -> String {
    let c = a.header("set-cookie").expect("a cookie");
    c.split(';')
        .next()
        .unwrap()
        .strip_prefix("fl_token=")
        .expect("fl_token")
        .to_string()
}

fn upgrade_headers<'a>(extra: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut h = vec![
        ("Upgrade", "websocket"),
        ("Connection", "Upgrade"),
        ("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ=="),
        ("Sec-WebSocket-Version", "13"),
    ];
    h.extend_from_slice(extra);
    h
}

#[tokio::test]
async fn pair_page_is_served() {
    let hub = hub().await;
    let a = send(&mut plain(&hub).await, "GET", "/pair", &[], b"").await;
    assert_eq!(a.status, 200);
    assert!(a.header("content-type").unwrap().starts_with("text/html"));
}

/// Phase 6 plan, Task 6.4.1: the pairing page speaks the browser's language (DE or EN),
/// not both at once.
#[tokio::test]
async fn pair_page_follows_accept_language() {
    let hub = hub().await;
    let de = send(
        &mut plain(&hub).await,
        "GET",
        "/pair",
        &[("Accept-Language", "de-DE,de;q=0.9,en;q=0.8")],
        b"",
    )
    .await;
    let page = String::from_utf8_lossy(&de.body).into_owned();
    assert!(
        page.contains("Browser koppeln") && !page.contains("Pair this browser"),
        "{page}"
    );
    assert!(page.contains("lang=\"de\""));
    let en = send(
        &mut plain(&hub).await,
        "GET",
        "/pair?error=wrong",
        &[("Accept-Language", "fr,en;q=0.5")],
        b"",
    )
    .await;
    let page = String::from_utf8_lossy(&en.body).into_owned();
    assert!(
        page.contains("Pair this browser") && !page.contains("koppeln"),
        "{page}"
    );
    assert!(
        page.contains("Wrong or expired code.") && !page.contains("Falscher"),
        "{page}"
    );
}

/// Phase 6 plan, Task 6.6.3: the QR code's URL fills the code in; anything but six digits
/// is ignored (nothing from the request reaches the page unchecked).
#[tokio::test]
async fn pair_page_prefills_a_six_digit_code_only() {
    let hub = hub().await;
    let a = send(&mut plain(&hub).await, "GET", "/pair?code=123456", &[], b"").await;
    let page = String::from_utf8_lossy(&a.body).into_owned();
    assert!(page.contains("value=\"123456\""), "{page}");
    for bad in [
        "/pair?code=%3Cscript%3E",
        "/pair?code=12345",
        "/pair?code=1234567",
        "/pair?code=12a456",
    ] {
        let b = send(&mut plain(&hub).await, "GET", bad, &[], b"").await;
        let page = String::from_utf8_lossy(&b.body).into_owned();
        assert!(
            page.contains("name=\"code\"") && page.contains("value=\"\""),
            "{bad}: {page}"
        );
        // the page's own auto-advance script (P8.6.5) is the only one; nothing from the
        // request reaches the page
        assert_eq!(page.matches("<script").count(), 1, "{bad}");
        assert!(!page.contains("value=\"<"), "{bad}");
    }
}

#[tokio::test]
async fn pair_form_sets_a_strict_http_only_cookie() {
    let hub = hub().await;
    let a = pair_form(&mut plain(&hub).await, &hub.codes[0]).await;
    assert_eq!(a.status, 303, "{}", a.head);
    assert_eq!(a.header("location"), Some("/"));
    let c = a.header("set-cookie").unwrap();
    for part in ["HttpOnly", "SameSite=Strict", "Path=/"] {
        assert!(c.contains(part), "{c}");
    }
    assert!(!c.contains("Secure"), "plain HTTP: no Secure flag: {c}");
    assert_eq!(cookie_token(&a).len(), 64);

    let b = pair_form(&mut tls(&hub).await, &hub.codes[1]).await;
    assert_eq!(b.status, 303, "{}", b.head);
    assert!(b.header("set-cookie").unwrap().contains("Secure"));
}

#[tokio::test]
async fn a_wrong_code_shows_the_form_again() {
    let hub = hub().await;
    let a = pair_form(&mut plain(&hub).await, "000000").await;
    assert_eq!(a.status, 303);
    assert!(a.header("location").unwrap().starts_with("/pair?error="));
    assert!(a.header("set-cookie").is_none());
}

#[tokio::test]
async fn foreign_origin_is_refused() {
    let hub = hub().await;
    let token = cookie_token(&pair_form(&mut plain(&hub).await, &hub.codes[0]).await);
    let cookie = format!("fl_token={token}");
    let h = upgrade_headers(&[("Origin", "http://evil.example"), ("Cookie", &cookie)]);
    let a = send(&mut plain(&hub).await, "GET", "/ws", &h, b"").await;
    assert_eq!(a.status, 403, "{}", a.head);
}

#[tokio::test]
async fn same_origin_with_cookie_upgrades() {
    let hub = hub().await;
    let token = cookie_token(&pair_form(&mut plain(&hub).await, &hub.codes[0]).await);
    let cookie = format!("theme=dark; fl_token={token}");
    let h = upgrade_headers(&[("Origin", "http://localhost"), ("Cookie", &cookie)]);
    let a = send(&mut plain(&hub).await, "GET", "/ws", &h, b"").await;
    assert_eq!(a.status, 101, "{}", a.head);
    // the scheme is part of the origin: an https page cannot reach the plain socket
    let h = upgrade_headers(&[("Origin", "https://localhost"), ("Cookie", &cookie)]);
    let a = send(&mut plain(&hub).await, "GET", "/ws", &h, b"").await;
    assert_eq!(a.status, 403, "{}", a.head);
}

#[tokio::test]
async fn no_origin_needs_bearer() {
    let hub = hub().await;
    let token = cookie_token(&pair_form(&mut plain(&hub).await, &hub.codes[0]).await);
    let cookie = format!("fl_token={token}");
    let h = upgrade_headers(&[("Cookie", &cookie)]);
    let a = send(&mut plain(&hub).await, "GET", "/ws", &h, b"").await;
    assert_eq!(a.status, 401, "{}", a.head);
    let bearer = format!("Bearer {token}");
    let h = upgrade_headers(&[("Authorization", &bearer)]);
    let a = send(&mut plain(&hub).await, "GET", "/ws", &h, b"").await;
    assert_eq!(a.status, 101, "{}", a.head);
}

/// Review M8: another website cannot post codes from the owner's browser (and so cannot
/// keep pairing locked); the hub's own page can.
#[tokio::test]
async fn a_foreign_origin_cannot_post_the_pairing_form() {
    let hub = hub().await;
    let evil = [FORM, ("Origin", "http://evil.example")];
    for _ in 0..6 {
        let a = send(
            &mut plain(&hub).await,
            "POST",
            "/pair",
            &evil,
            b"code=000000&name=x",
        )
        .await;
        assert_eq!(a.status, 403, "{}", a.head);
        assert!(a.header("set-cookie").is_none());
    }
    // the failure counter was not touched: the right code still pairs
    let body = format!("code={}&name=Phone", hub.codes[0]);
    let own = [FORM, ("Origin", "http://localhost")];
    let a = send(
        &mut plain(&hub).await,
        "POST",
        "/pair",
        &own,
        body.as_bytes(),
    )
    .await;
    assert_eq!(a.status, 303, "{}", a.head);
    assert!(a.header("set-cookie").is_some(), "{}", a.head);
}

/// Review M3: the web client asks whether its cookie is still good after a refused
/// upgrade, so a revoked browser goes back to the pairing page.
#[tokio::test]
async fn auth_tells_whether_the_cookie_is_paired() {
    let hub = hub().await;
    let a = send(&mut plain(&hub).await, "GET", "/auth", &[], b"").await;
    assert_eq!(a.status, 401, "{}", a.head);
    let a = send(
        &mut plain(&hub).await,
        "GET",
        "/auth",
        &[("Cookie", "fl_token=00")],
        b"",
    )
    .await;
    assert_eq!(a.status, 401, "{}", a.head);
    let token = cookie_token(&pair_form(&mut plain(&hub).await, &hub.codes[0]).await);
    let cookie = format!("fl_token={token}");
    let a = send(
        &mut plain(&hub).await,
        "GET",
        "/auth",
        &[("Cookie", &cookie)],
        b"",
    )
    .await;
    assert_eq!(a.status, 204, "{}", a.head);
    assert_eq!(a.header("cache-control"), Some("no-store"));
}

#[tokio::test]
async fn root_without_cookie_redirects_to_pair() {
    let hub = hub().await;
    let a = send(&mut plain(&hub).await, "GET", "/", &[], b"").await;
    assert_eq!(a.status, 303, "{}", a.head);
    assert_eq!(a.header("location"), Some("/pair"));
    let h = [("Cookie", "fl_token=00")];
    let a = send(&mut plain(&hub).await, "GET", "/", &h, b"").await;
    assert_eq!(a.header("location"), Some("/pair"), "an unknown token");
}

/// Owner test P3.3.4: `/?stats=1` opened unpaired must still show the overlay after
/// pairing, so the query survives the way through `/pair` (only harmless characters).
#[tokio::test]
async fn the_query_survives_pairing() {
    let hub = hub().await;
    let a = send(
        &mut plain(&hub).await,
        "GET",
        "/?stats=1&backend=webgl2",
        &[],
        b"",
    )
    .await;
    assert_eq!(a.header("location"), Some("/pair?stats=1&backend=webgl2"));
    let body = format!("code={}&name=Phone", hub.codes[0]);
    let a = send(
        &mut plain(&hub).await,
        "POST",
        "/pair?stats=1&backend=webgl2",
        &[FORM],
        body.as_bytes(),
    )
    .await;
    assert_eq!(a.status, 303, "{}", a.head);
    assert_eq!(a.header("location"), Some("/?stats=1&backend=webgl2"));
    // nothing else gets through
    let a = send(
        &mut plain(&hub).await,
        "GET",
        "/?x=%22%3E%3Cscript%3E",
        &[],
        b"",
    )
    .await;
    assert_eq!(a.header("location"), Some("/pair"));
}

/// Security audit (1.1.0): `/pair` sends no-store, nosniff and DENY framing and never
/// leaks `?code=` to another site (`same-origin` since 1.3.0-rc.2: `no-referrer` made
/// browsers post `Origin: null`, see below);
/// `POST /pair` refuses cross-site `Sec-Fetch-Site` even without `Origin`; `/index.html`
/// does not bypass `/` cookie auth.
#[tokio::test]
async fn pairing_and_asset_security_headers_and_guards() {
    let hub = hub().await;
    let a = send(&mut plain(&hub).await, "GET", "/pair?code=123456", &[], b"").await;
    assert_eq!(a.status, 200);
    assert_eq!(a.header("cache-control"), Some("no-store"));
    assert_eq!(a.header("referrer-policy"), Some("same-origin"));
    assert_eq!(a.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(a.header("x-frame-options"), Some("DENY"));
    // cross-site POST without Origin is still blocked via Sec-Fetch-Site
    let body = format!("code={}&name=Evil", hub.codes[0]);
    let a = send(
        &mut plain(&hub).await,
        "POST",
        "/pair",
        &[FORM, ("Sec-Fetch-Site", "cross-site")],
        body.as_bytes(),
    )
    .await;
    assert_eq!(a.status, 403, "{}", a.head);
    // `/index.html` cannot bypass cookie auth on `/`
    let a = send(&mut plain(&hub).await, "GET", "/index.html", &[], b"").await;
    assert_eq!(a.status, 303, "{}", a.head);
    assert_eq!(a.header("location"), Some("/pair"));
}

/// Owner test 1.3.0-rc.1: a real browser posting the pairing form got "foreign
/// origin". With `Referrer-Policy: no-referrer` browsers send `Origin: null` on a form
/// POST (Fetch spec, "serializing a request origin"), which the origin check refuses.
/// The page must use a policy that keeps the origin on same-origin requests.
#[tokio::test]
async fn the_pairing_page_lets_the_browser_send_its_origin() {
    let hub = hub().await;
    let a = send(&mut plain(&hub).await, "GET", "/pair", &[], b"").await;
    assert_eq!(a.status, 200, "{}", a.head);
    let policy = a.header("referrer-policy").unwrap_or("");
    assert_eq!(policy, "same-origin", "{}", a.head);
    // what a browser sends with `Origin: null` is still refused
    let null = [FORM, ("Origin", "null")];
    let a = send(
        &mut plain(&hub).await,
        "POST",
        "/pair",
        &null,
        b"code=000000&name=x",
    )
    .await;
    assert_eq!(a.status, 403, "{}", a.head);
}
