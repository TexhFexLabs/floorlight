//! End-to-end tests for `/ws/web`, `/api/web/geometry` and `/api/web/presets` on both
//! the direct hub listener and the Home Assistant ingress listener (ADR 0078).
#![cfg(feature = "server")]

use std::net::{IpAddr, TcpListener};
use std::time::Duration;

use floorlight_hub::fanout::{Outlet, SessionId};
use floorlight_hub::roles::IngressRoles;
use floorlight_hub::server::{self, HubEvent, IngressConfig, ServerConfig};
use floorlight_protocol::{
    AttrValue, ClientMsg, Command, CommandId, CommandOutcome, DeviceId, EntityRef, EntityState,
    PROTOCOL_VERSION, Role, ServerMsg, SourceId,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const MINIMAL_HOUSE: &str = include_str!("../../../examples/houses/minimal.ron");
const LOOPBACK: IpAddr = IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);

struct TestEnv {
    direct: String,
    ingress: String,
}

async fn spawn_hub() -> TestEnv {
    let direct = TcpListener::bind("127.0.0.1:0").unwrap();
    let ingress = TcpListener::bind("127.0.0.1:0").unwrap();
    let direct_addr = direct.local_addr().unwrap().to_string();
    let ingress_addr = ingress.local_addr().unwrap().to_string();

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
            proxy: LOOPBACK,
            web: Default::default(),
        },
        handle,
    ));

    tokio::spawn(async move {
        let mut roles = IngressRoles::default();
        roles.set_users([("admin1".into(), true), ("user1".into(), false)], 0);
        let mut sessions = std::collections::HashMap::new();
        let mut next = 0u32;
        while let Some(ev) = rx.recv().await {
            match ev {
                HubEvent::Auth { token, reply } => {
                    let ans = (token == "tok_valid").then_some((DeviceId(1), Role::Admin));
                    let _ = reply.send(ans);
                }
                HubEvent::IngressRole { user, reply } => {
                    let _ = reply.send(roles.role(&user));
                }
                HubEvent::GetHouse { reply } => {
                    let _ = reply.send(Some(MINIMAL_HOUSE.to_owned()));
                }
                HubEvent::Open { outlet, reply, .. } => {
                    next += 1;
                    let sid = SessionId(next);
                    sessions.insert(sid, outlet);
                    let _ = reply.send(sid);
                }
                HubEvent::Msg { session, msg } => {
                    let Some(outlet) = sessions.get_mut(&session) else {
                        continue;
                    };
                    match msg {
                        ClientMsg::Hello { version } => {
                            let _ = outlet.try_send(ServerMsg::Hello {
                                version,
                                error: None,
                            });
                            let _ = outlet.try_send(ServerMsg::Welcome {
                                role: Role::Admin,
                                house_rev: 1,
                                device: None,
                            });
                            let _ = outlet.try_send(ServerMsg::House {
                                rev: 1,
                                doc: MINIMAL_HOUSE.into(),
                            });
                            let st = |s: &str| EntityState {
                                state: s.into(),
                                attributes: vec![("brightness".into(), AttrValue::Num(200.0))],
                                last_changed: 1.0,
                                last_updated: 2.0,
                            };
                            let _ = outlet.try_send(ServerMsg::Snapshot {
                                entities: vec![
                                    (
                                        EntityRef::new(SourceId(0), "media_player.tv"),
                                        st("playing"),
                                    ),
                                    (EntityRef::new(SourceId(0), "sensor.unrelated_99"), st("1")),
                                ],
                            });
                        }
                        ClientMsg::Command { id, cmd } => {
                            let Command::CallService { target, .. } = cmd;
                            assert_eq!(target.to_stored(), "light.desk");
                            let _ = outlet.try_send(ServerMsg::CommandResult {
                                id: CommandId(id.0),
                                outcome: CommandOutcome::Ok,
                            });
                        }
                        _ => {}
                    }
                }
                HubEvent::Closed { session } => {
                    sessions.remove(&session);
                }
                _ => {}
            }
        }
    });

    TestEnv {
        direct: direct_addr,
        ingress: ingress_addr,
    }
}

async fn http_get(addr: &str, path: &str, headers: &[(&str, &str)]) -> (u16, Vec<u8>) {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let mut req = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), s.read_to_end(&mut raw))
        .await
        .expect("response within 5 s")
        .unwrap();
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&raw[..split]);
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, raw[split + 4..].to_vec())
}

#[tokio::test]
async fn geometry_and_presets_work_on_direct_and_ingress() {
    let env = spawn_hub().await;

    // Direct requires auth
    let (st, _) = http_get(&env.direct, "/api/web/geometry", &[]).await;
    assert_eq!(st, 401);

    // Direct with cookie returns valid geometry JSON
    let (st, body) = http_get(
        &env.direct,
        "/api/web/geometry?rev=1",
        &[("Cookie", "fl_token=tok_valid")],
    )
    .await;
    assert_eq!(st, 200);
    let geo: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(geo["floors"].as_array().unwrap().len(), 1);
    assert!(!geo["shapes"].as_array().unwrap().is_empty());

    // Ingress with X-Remote-User-Id returns geometry & presets
    let (st, body) = http_get(
        &env.ingress,
        "/api/web/geometry?rev=1",
        &[("X-Remote-User-Id", "admin1")],
    )
    .await;
    assert_eq!(st, 200);
    let geo2: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(geo2["floors"].as_array().unwrap().len(), 1);

    let (st, body) = http_get(
        &env.ingress,
        "/api/web/presets",
        &[("X-Remote-User-Id", "user1")],
    )
    .await;
    assert_eq!(st, 200);
    let presets: Value = serde_json::from_slice(&body).unwrap();
    assert!(!presets["catalogue"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn ws_web_json_handshake_filters_snapshot_and_runs_commands() {
    let env = spawn_hub().await;
    let url = format!("ws://{}/ws/web", env.ingress);
    let mut req = url.into_client_request().unwrap();
    req.headers_mut()
        .insert("X-Remote-User-Id", "admin1".parse().unwrap());

    let tcp = TcpStream::connect(&env.ingress).await.unwrap();
    let (mut ws, _) = tokio_tungstenite::client_async(req, tcp).await.unwrap();
    ws.send(Message::Text(
        format!(r#"{{"type":"hello","version":{PROTOCOL_VERSION}}}"#).into(),
    ))
    .await
    .unwrap();

    let mut saw_house = false;
    let mut saw_snapshot = false;
    for _ in 0..4 {
        let msg = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let Message::Text(txt) = msg else {
            panic!("expected text frame");
        };
        let v: Value = serde_json::from_str(&txt).unwrap();
        match v["type"].as_str().unwrap() {
            "house" => {
                saw_house = true;
                assert_eq!(v["rev"], 1);
                assert!(v["house"]["floors"].is_array());
            }
            "snapshot" => {
                saw_snapshot = true;
                let ents = v["entities"].as_object().unwrap();
                assert!(ents.contains_key("media_player.tv"));
                assert!(
                    !ents.contains_key("sensor.unrelated_99"),
                    "unrelated sensor filtered out"
                );
                assert_eq!(v["total_count"], 2);
            }
            _ => {}
        }
    }
    assert!(saw_house && saw_snapshot);

    // Subscribe on demand pushes the previously filtered entity
    ws.send(Message::Text(
        r#"{"type":"subscribe_entities","entities":["sensor.unrelated_99"]}"#.into(),
    ))
    .await
    .unwrap();
    let msg = tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let Message::Text(txt) = msg else {
        panic!("expected text delta");
    };
    let v: Value = serde_json::from_str(&txt).unwrap();
    assert_eq!(v["type"], "entity_delta");
    assert_eq!(v["changes"][0]["id"], "sensor.unrelated_99");

    // Send a service command and verify CommandResult
    ws.send(Message::Text(
        r#"{"type":"command","id":9,"domain":"light","service":"turn_on","target":"light.desk","data":{"brightness":150}}"#.into(),
    ))
    .await
    .unwrap();
    let msg = tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let Message::Text(txt) = msg else {
        panic!("expected command_result");
    };
    let v: Value = serde_json::from_str(&txt).unwrap();
    assert_eq!(v["type"], "command_result");
    assert_eq!(v["id"], 9);
    assert_eq!(v["ok"], true);
}
