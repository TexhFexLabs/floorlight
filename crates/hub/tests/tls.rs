//! TLS on the hub port and certificate pinning (P3.1.3, ADR 0037).
#![cfg(feature = "server")]

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use floorlight_hub::pairing::{fp_proof, token_hash_bytes};
use floorlight_hub::pin::{FingerprintProbe, pinned_client_config, probe_client_config};
use floorlight_hub::registry::Registry;
use floorlight_hub::server::{self, HubCert, HubEvent, ServerConfig};
use floorlight_protocol::{PairRequest, PairResponse, Role, decode, encode};
use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

fn temp_dir(tag: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("fl-tls-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

const SECRET: &str = "tls-test-secret";

struct Hub {
    addr: String,
    fingerprint: [u8; 32],
    code: Box<str>,
    _dir: PathBuf,
}

/// A hub server with a test-driven event loop: pairing works, everything else is refused.
async fn hub(cert: HubCert) -> Hub {
    let dir = temp_dir("hub");
    let mut registry = Registry::open(dir.join("devices.toml")).unwrap();
    let code = registry.issue(Role::Admin, now_ms()).code;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let fingerprint = cert.fingerprint();
    let (handle, mut rx) = server::channel();
    tokio::spawn(server::serve(
        ServerConfig {
            listener,
            cli_secret: SECRET.into(),
            tls: Some(cert),
            web: Default::default(),
        },
        handle,
    ));
    tokio::spawn(async move {
        while let Some(ev) = rx.recv().await {
            match ev {
                HubEvent::Pair {
                    req,
                    cert_fp,
                    reply,
                } => {
                    let _ = reply.send(registry.pair(&req, cert_fp.as_ref(), now_ms()));
                }
                HubEvent::Auth { reply, .. } => {
                    let _ = reply.send(None);
                }
                HubEvent::IssueCode { role, reply } => {
                    let _ = reply.send(registry.issue(role, now_ms()));
                }
                _ => {}
            }
        }
    });
    Hub {
        addr,
        fingerprint,
        code,
        _dir: dir,
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

async fn request<S: AsyncRead + AsyncWrite + Unpin>(
    s: &mut S,
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, Vec<u8>) {
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes()).await.unwrap();
    s.write_all(body).await.unwrap();
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw).await;
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let status = String::from_utf8_lossy(&raw[..split])
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    (status, raw[split + 4..].to_vec())
}

async fn pinned(
    addr: &str,
    fp: [u8; 32],
) -> std::io::Result<tokio_rustls::client::TlsStream<TcpStream>> {
    let connector = tokio_rustls::TlsConnector::from(pinned_client_config(fp).unwrap());
    let tcp = TcpStream::connect(addr).await?;
    connector
        .connect(ServerName::try_from("localhost").unwrap(), tcp)
        .await
}

#[test]
fn cert_is_created_once_and_reused() {
    let dir = temp_dir("cert");
    let a = HubCert::load_or_create(&dir).unwrap();
    let b = HubCert::load_or_create(&dir).unwrap();
    assert_eq!(
        a.fingerprint(),
        b.fingerprint(),
        "the same certificate after a restart"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join("key.pem"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let other = HubCert::load_or_create(&temp_dir("cert2")).unwrap();
    assert_ne!(a.fingerprint(), other.fingerprint());
}

#[tokio::test]
async fn wrong_fingerprint_refuses_to_connect() {
    let hub = hub(HubCert::load_or_create(&temp_dir("wrong")).unwrap()).await;
    let mut other = hub.fingerprint;
    other[0] ^= 1;
    assert!(
        pinned(&hub.addr, other).await.is_err(),
        "the handshake fails before anything is sent"
    );
}

#[tokio::test]
async fn right_fingerprint_connects_and_pairs() {
    let hub = hub(HubCert::load_or_create(&temp_dir("right")).unwrap()).await;
    // step 1 (ADR 0037): read the fingerprint without trusting it
    let probe = Arc::new(FingerprintProbe::default());
    let connector = tokio_rustls::TlsConnector::from(probe_client_config(probe.clone()).unwrap());
    let tcp = TcpStream::connect(&hub.addr).await.unwrap();
    assert!(
        connector
            .connect(ServerName::try_from("localhost").unwrap(), tcp)
            .await
            .is_err(),
        "the probe never carries data"
    );
    let seen = probe.seen().expect("the probe saw the certificate");
    assert_eq!(seen, hub.fingerprint);
    // step 2: pair over a connection pinned to what the user compared
    let mut s = pinned(&hub.addr, seen).await.unwrap();
    let req = PairRequest {
        code: hub.code.clone(),
        name: "Mac".into(),
        fp_proof: Some(fp_proof(&hub.code, &seen)),
    };
    let (status, body) = request(&mut s, "POST", "/pair", &encode(&req)).await;
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    let res: PairResponse = decode(&body).unwrap();
    assert_eq!(res.role, Role::Admin);
}

#[tokio::test]
async fn proof_with_another_fingerprint_is_refused() {
    let hub = hub(HubCert::load_or_create(&temp_dir("mitm")).unwrap()).await;
    let mut s = pinned(&hub.addr, hub.fingerprint).await.unwrap();
    let mitm = [0x42; 32];
    let req = PairRequest {
        code: hub.code.clone(),
        name: "Mac".into(),
        fp_proof: Some(fp_proof(&hub.code, &mitm)),
    };
    let (status, _) = request(&mut s, "POST", "/pair", &encode(&req)).await;
    assert_eq!(status, 403);
}

#[tokio::test]
async fn one_port_serves_tls_and_plain() {
    let hub = hub(HubCert::load_or_create(&temp_dir("both")).unwrap()).await;
    let mut tls = pinned(&hub.addr, hub.fingerprint).await.unwrap();
    assert_eq!(request(&mut tls, "GET", "/health", b"").await.0, 200);
    let mut plain = TcpStream::connect(&hub.addr).await.unwrap();
    assert_eq!(request(&mut plain, "GET", "/health", b"").await.0, 200);
}

#[tokio::test]
async fn a_silent_client_does_not_block_others() {
    let hub = hub(HubCert::load_or_create(&temp_dir("silent")).unwrap()).await;
    let _silent = TcpStream::connect(&hub.addr).await.unwrap();
    let mut plain = TcpStream::connect(&hub.addr).await.unwrap();
    let r = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        request(&mut plain, "GET", "/health", b""),
    )
    .await
    .expect("answered while another client sends nothing");
    assert_eq!(r.0, 200);
}

/// A self-signed leaf made by the `openssl` command (ADR 0031 addendum 5).
fn openssl_cert(dir: &Path) -> (PathBuf, PathBuf) {
    let cert = dir.join("user-cert.pem");
    let key = dir.join("user-key.pem");
    let ok = std::process::Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
        ])
        .args(["-nodes", "-days", "30", "-subj", "/CN=localhost", "-keyout"])
        .arg(&key)
        .arg("-out")
        .arg(&cert)
        .output()
        .expect("openssl is installed")
        .status
        .success();
    assert!(ok, "openssl failed");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    (cert, key)
}

#[tokio::test]
async fn user_cert_files_are_used() {
    let dir = temp_dir("user");
    let (cert_path, key_path) = openssl_cert(&dir);
    let cert = HubCert::user_cert(&cert_path, &key_path).unwrap();
    let pem = std::fs::read(&cert_path).unwrap();
    use rustls::pki_types::pem::PemObject;
    let der = rustls::pki_types::CertificateDer::from_pem_slice(&pem).unwrap();
    assert_eq!(
        cert.fingerprint(),
        token_hash_bytes(&der),
        "the user's certificate is pinned"
    );
    let hub = hub(cert).await;
    let mut s = pinned(&hub.addr, hub.fingerprint).await.unwrap();
    assert_eq!(request(&mut s, "GET", "/health", b"").await.0, 200);

    // review M5: `floorlight hub pair` prints the certificate the hub serves, which is
    // the user's here, not `hub/cert.pem`
    let mut s = TcpStream::connect(&hub.addr).await.unwrap();
    let head = format!(
        "POST /local/code?role=viewer HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\
         x-floorlight-secret: {SECRET}\r\nContent-Length: 0\r\n\r\n"
    );
    s.write_all(head.as_bytes()).await.unwrap();
    let mut raw = String::new();
    s.read_to_string(&mut raw).await.unwrap();
    let body = raw.split_once("\r\n\r\n").unwrap().1;
    let fp = body.split_whitespace().nth(2).expect("a fingerprint");
    assert_eq!(
        floorlight_hub::pairing::parse_fingerprint(fp),
        Some(hub.fingerprint),
        "{body}"
    );
}

#[cfg(unix)]
#[test]
fn a_readable_user_key_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir("loose");
    let (cert, key) = openssl_cert(&dir);
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(HubCert::user_cert(&cert, &key).is_err());
}
