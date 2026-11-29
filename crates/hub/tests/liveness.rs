//! Session liveness (review I6, review focus 4): the hub pings every session and sends a
//! `Heartbeat` the browser can see; a session that stays silent past the timeout is
//! closed, while a healthy one stays open. Timings are shortened for the test (this file
//! is its own test binary, so no other test sees them).
#![cfg(feature = "server")]

use std::net::TcpListener;
use std::path::PathBuf;
use std::time::Duration;

use floorlight_hub::fanout::SessionId;
use floorlight_hub::registry::Registry;
use floorlight_hub::server::{self, HubEvent, ServerConfig};
use floorlight_protocol::{PairRequest, Role, ServerMsg, decode};
use futures_util::StreamExt;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn temp_dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("fl-live-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[tokio::test]
async fn silent_sessions_close_and_healthy_ones_get_heartbeats() {
    server::set_liveness(Duration::from_millis(100), Duration::from_millis(500));
    let dir = temp_dir();
    let mut registry = Registry::open(dir.join("devices.toml")).unwrap();
    let mut tokens = Vec::new();
    for name in ["healthy", "stalled"] {
        let code = registry.issue(Role::Viewer, now_ms()).code;
        let req = PairRequest {
            fp_proof: Some(floorlight_hub::pairing::fp_proof(&code, &[0; 32])),
            code,
            name: name.into(),
        };
        tokens.push(registry.pair(&req, Some(&[0; 32]), now_ms()).unwrap().token);
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let (handle, mut rx) = server::channel();
    tokio::spawn(server::serve(
        ServerConfig {
            listener,
            cli_secret: String::new(),
            tls: None,
            web: Default::default(),
        },
        handle,
    ));
    let (closed_tx, mut closed_rx) = mpsc::unbounded_channel();
    let (opened_tx, mut opened_rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut outlets = Vec::new();
        let mut next = 0;
        while let Some(ev) = rx.recv().await {
            match ev {
                HubEvent::Auth { token, reply } => {
                    let _ = reply.send(registry.authenticate(&token, now_ms()));
                }
                HubEvent::Open { outlet, reply, .. } => {
                    next += 1;
                    outlets.push(outlet);
                    let _ = opened_tx.send(SessionId(next));
                    let _ = reply.send(SessionId(next));
                }
                HubEvent::Closed { session } => {
                    let _ = closed_tx.send(session);
                }
                _ => {}
            }
        }
    });
    let connect = |token: &str| {
        let mut req = format!("ws://{addr}/ws").into_client_request().unwrap();
        req.headers_mut()
            .insert("authorization", format!("Bearer {token}").parse().unwrap());
        let addr = addr.clone();
        async move {
            let tcp = tokio::net::TcpStream::connect(&addr).await.unwrap();
            tokio_tungstenite::client_async(req, tcp).await.unwrap().0
        }
    };

    let healthy = connect(&tokens[0]).await;
    let healthy_id = opened_rx.recv().await.unwrap();
    let (beats_tx, mut beats_rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let (_sink, mut stream) = healthy.split();
        // reading answers the hub's pings (tungstenite replies by itself)
        while let Some(Ok(frame)) = stream.next().await {
            if let Message::Binary(b) = frame
                && let Ok(ServerMsg::Heartbeat) = decode::<ServerMsg>(&b)
            {
                let _ = beats_tx.send(());
            }
        }
    });
    // connected, then never reads again: no pong ever reaches the hub
    let _stalled = connect(&tokens[1]).await;
    let stalled_id = opened_rx.recv().await.unwrap();

    let closed = tokio::time::timeout(Duration::from_secs(3), closed_rx.recv())
        .await
        .expect("the silent session is closed within the timeout")
        .unwrap();
    assert_eq!(closed, stalled_id);
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(
        closed_rx.try_recv().is_err(),
        "the healthy session ({healthy_id:?}) stays open past the timeout"
    );
    let mut beats = 0;
    while beats_rx.try_recv().is_ok() {
        beats += 1;
    }
    assert!(beats >= 3, "heartbeats every 100 ms, got {beats}");
    let _ = std::fs::remove_dir_all(&dir);
}
