//! The Home Assistant ingress listener (P8.13.2, ADR 0048): only the Supervisor proxy may
//! connect, HA users get their role from the HA user list, and the pairing port stays as
//! it was.
#![cfg(feature = "server")]

use std::net::{IpAddr, TcpListener};
use std::time::Duration;

use floorlight_hub::fanout::SessionId;
use floorlight_hub::roles::IngressRoles;
use floorlight_hub::server::{self, HubEvent, IngressConfig, ServerConfig};
use floorlight_protocol::Role;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

struct Hubs {
    /// The pairing port (7420 in production).
    direct: String,
    /// The ingress port (7421).
    ingress: String,
    /// The role of every session the loop opened.
    opened: mpsc::UnboundedReceiver<Role>,
}

/// Both listeners on one test loop: `a1` is an HA admin, every other user is not.
async fn hubs(proxy: IpAddr) -> Hubs {
    let direct = TcpListener::bind("127.0.0.1:0").unwrap();
    let ingress = TcpListener::bind("127.0.0.1:0").unwrap();
    let addrs = (
        direct.local_addr().unwrap().to_string(),
        ingress.local_addr().unwrap().to_string(),
    );
    let (handle, mut rx) = server::channel();
    tokio::spawn(server::serve(
        ServerConfig {
            listener: direct,
            cli_secret: String::new(),
            tls: None,
            web: Default::default(),
        },
        handle.clone(),
    ));
    tokio::spawn(server::serve_ingress(
        IngressConfig {
            listener: ingress,
            proxy,
            web: Default::default(),
        },
        handle,
    ));
    let (opened_tx, opened) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut roles = IngressRoles::default();
        roles.set_users([("a1".into(), true), ("u2".into(), false)], 0);
        let mut outlets = Vec::new();
        let mut next = 0;
        while let Some(ev) = rx.recv().await {
            match ev {
                HubEvent::IngressRole { user, reply } => {
                    let _ = reply.send(roles.role(&user));
                }
                HubEvent::Auth { reply, .. } => {
                    let _ = reply.send(None);
                }
                HubEvent::Open {
                    role,
                    outlet,
                    reply,
                    ..
                } => {
                    next += 1;
                    outlets.push(outlet);
                    let _ = opened_tx.send(role);
                    let _ = reply.send(SessionId(next));
                }
                _ => {}
            }
        }
    });
    Hubs {
        direct: addrs.0,
        ingress: addrs.1,
        opened,
    }
}

/// Sends a request; returns the status and the head plus whatever body arrived.
async fn send(addr: &str, path: &str, headers: &[(&str, &str)]) -> (u16, String) {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let mut head = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n");
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("Content-Length: 0\r\n\r\n");
    s.write_all(head.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    let mut buf = [0u8; 2048];
    while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = tokio::time::timeout(Duration::from_secs(5), s.read(&mut buf))
            .await
            .expect("an answer within 5 s")
            .unwrap();
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&buf[..n]);
    }
    let text = String::from_utf8_lossy(&raw).into_owned();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, text)
}

fn upgrade<'a>(extra: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut h = vec![
        ("Upgrade", "websocket"),
        ("Connection", "Upgrade"),
        ("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ=="),
        ("Sec-WebSocket-Version", "13"),
    ];
    h.extend_from_slice(extra);
    h
}

const LOOPBACK: IpAddr = IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);

#[tokio::test]
async fn ingress_rejects_other_peers() {
    let h = hubs("172.30.32.2".parse().unwrap()).await;
    let (status, _) = send(&h.ingress, "/", &[("X-Remote-User-Id", "a1")]).await;
    assert_eq!(status, 403);
    let (status, _) = send(&h.ingress, "/ws", &upgrade(&[("X-Remote-User-Id", "a1")])).await;
    assert_eq!(status, 403);
}

#[tokio::test]
async fn ingress_maps_admin_and_user() {
    let mut h = hubs(LOOPBACK).await;
    let (status, head) = send(&h.ingress, "/ws", &upgrade(&[("X-Remote-User-Id", "a1")])).await;
    assert_eq!(status, 101, "{head}");
    assert_eq!(h.opened.recv().await, Some(Role::Admin));
    let (status, head) = send(&h.ingress, "/ws", &upgrade(&[("X-Remote-User-Id", "u2")])).await;
    assert_eq!(status, 101, "{head}");
    assert_eq!(h.opened.recv().await, Some(Role::Controller));
    // no HA user: the proxy always sets one, so this is not the proxy
    let (status, _) = send(&h.ingress, "/ws", &upgrade(&[])).await;
    assert_eq!(status, 401);
}

#[tokio::test]
async fn ingress_websocket_upgrades() {
    let mut h = hubs(LOOPBACK).await;
    // the panel's page runs on HA's origin: no same-origin check on the ingress port
    let (status, head) = send(
        &h.ingress,
        "/ws",
        &upgrade(&[
            ("X-Remote-User-Id", "u2"),
            ("Origin", "https://home.example.org"),
            ("X-Ingress-Path", "/api/hassio_ingress/abc"),
        ]),
    )
    .await;
    assert_eq!(status, 101, "{head}");
    assert!(head.to_ascii_lowercase().contains("sec-websocket-accept"));
    assert_eq!(h.opened.recv().await, Some(Role::Controller));
}

#[tokio::test]
async fn direct_port_still_requires_pairing() {
    let h = hubs(LOOPBACK).await;
    // the ingress headers mean nothing on the pairing port
    let (status, _) = send(
        &h.direct,
        "/ws",
        &upgrade(&[("X-Remote-User-Id", "a1"), ("X-Ingress-Path", "/x")]),
    )
    .await;
    assert_eq!(status, 401);
    // and no pairing on the ingress port
    let (status, _) = send(&h.ingress, "/pair", &[("X-Remote-User-Id", "a1")]).await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn ingress_auth_route_and_security_headers() {
    let h = hubs(LOOPBACK).await;
    // valid HA user -> 204 No Content with no-store
    let (status, head) = send(&h.ingress, "/auth", &[("X-Remote-User-Id", "a1")]).await;
    assert_eq!(status, 204, "{head}");
    assert!(
        head.to_ascii_lowercase()
            .contains("cache-control: no-store"),
        "{head}"
    );
    // missing user -> 401
    let (status, _) = send(&h.ingress, "/auth", &[]).await;
    assert_eq!(status, 401);
    // foreign peer -> 403
    let h2 = hubs("172.30.32.2".parse().unwrap()).await;
    let (status, _) = send(&h2.ingress, "/auth", &[("X-Remote-User-Id", "a1")]).await;
    assert_eq!(status, 403);
}
