//! The mock HA speaks enough of the WebSocket API for floorlight's integration tests.

use std::net::TcpStream;
use std::time::{Duration, Instant};

use floorlight_testkit::{Faults, MockEntity, MockHa, NoiseTraffic, Scenario};
use serde_json::{Value, json};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

fn scenario() -> Scenario {
    Scenario {
        entities: vec![
            MockEntity::new("light.demo", "off"),
            MockEntity::new("switch.fan", "on"),
            MockEntity::new("sensor.temp", "21.5"),
        ],
        ..Scenario::default()
    }
}

fn connect(url: &str) -> Ws {
    let (ws, _) = tungstenite::connect(url).expect("connect to mock");
    if let MaybeTlsStream::Plain(s) = ws.get_ref() {
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    }
    ws
}

fn recv(ws: &mut Ws) -> Value {
    loop {
        match ws.read().expect("read") {
            Message::Text(t) => return serde_json::from_str(&t).unwrap(),
            Message::Ping(_) | Message::Pong(_) => continue,
            other => panic!("unexpected {other:?}"),
        }
    }
}

fn send(ws: &mut Ws, v: Value) {
    ws.send(Message::text(v.to_string())).unwrap();
}

/// Auth + subscribe; returns the initial `a` map.
fn subscribed(ws: &mut Ws, token: &str) -> Value {
    assert_eq!(recv(ws)["type"], "auth_required");
    send(ws, json!({"type":"auth","access_token":token}));
    assert_eq!(recv(ws)["type"], "auth_ok");
    send(ws, json!({"id":1,"type":"subscribe_entities"}));
    let result = recv(ws);
    assert_eq!(
        (result["id"].as_u64(), result["success"].as_bool()),
        (Some(1), Some(true))
    );
    let ev = recv(ws);
    assert_eq!(ev["type"], "event");
    ev["event"]["a"].clone()
}

#[test]
fn auth_and_subscribe_returns_entities() {
    let s = scenario();
    let token = s.token.clone();
    let ha = MockHa::start(s);
    assert!(ha.url.starts_with("ws://127.0.0.1:") && ha.url.ends_with("/api/websocket"));
    let mut ws = connect(&ha.url);
    let a = subscribed(&mut ws, &token);
    assert_eq!(a["light.demo"]["s"], "off");
    assert_eq!(a["switch.fan"]["s"], "on");
    assert!(a["sensor.temp"]["lc"].as_f64().unwrap() > 0.0);
    send(&mut ws, json!({"id":2,"type":"get_config"}));
    let cfg = recv(&mut ws);
    assert!(cfg["result"]["latitude"].is_number());
    send(&mut ws, json!({"id":3,"type":"ping"}));
    assert_eq!(recv(&mut ws), json!({"id":3,"type":"pong"}));
}

#[test]
fn turn_on_mutates_and_emits_change() {
    let s = scenario();
    let token = s.token.clone();
    let ha = MockHa::start(s);
    let mut ws = connect(&ha.url);
    subscribed(&mut ws, &token);
    send(
        &mut ws,
        json!({"id":5,"type":"call_service","domain":"light","service":"turn_on","target":{"entity_id":"light.demo"},"service_data":{"brightness":128}}),
    );
    let ev = recv(&mut ws);
    assert_eq!(ev["id"], 1);
    assert_eq!(ev["event"]["c"]["light.demo"]["+"]["s"], "on");
    assert_eq!(ev["event"]["c"]["light.demo"]["+"]["a"]["brightness"], 128);
    let res = recv(&mut ws);
    assert_eq!(
        (res["id"].as_u64(), res["success"].as_bool()),
        (Some(5), Some(true))
    );
    assert_eq!(ha.state_of("light.demo").as_deref(), Some("on"));
    let calls = ha.service_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        (
            calls[0].domain.as_str(),
            calls[0].service.as_str(),
            calls[0].entity_id.as_str()
        ),
        ("light", "turn_on", "light.demo")
    );

    // toggle and switch.*
    send(
        &mut ws,
        json!({"id":6,"type":"call_service","domain":"switch","service":"toggle","target":{"entity_id":"switch.fan"},"service_data":{}}),
    );
    assert_eq!(recv(&mut ws)["event"]["c"]["switch.fan"]["+"]["s"], "off");
    assert_eq!(recv(&mut ws)["success"], true);
}

#[test]
fn set_state_pushes_change_to_subscribers() {
    let s = scenario();
    let token = s.token.clone();
    let ha = MockHa::start(s);
    let mut ws = connect(&ha.url);
    subscribed(&mut ws, &token);
    ha.set_state("sensor.temp", "22.0");
    assert_eq!(recv(&mut ws)["event"]["c"]["sensor.temp"]["+"]["s"], "22.0");
}

#[test]
fn bad_auth_sends_auth_invalid() {
    let ha = MockHa::start(Scenario {
        faults: Faults {
            bad_auth: true,
            ..Faults::default()
        },
        ..scenario()
    });
    let mut ws = connect(&ha.url);
    assert_eq!(recv(&mut ws)["type"], "auth_required");
    send(&mut ws, json!({"type":"auth","access_token":"whatever"}));
    assert_eq!(recv(&mut ws)["type"], "auth_invalid");
    assert_eq!(ha.connection_count(), 1);
}

#[test]
fn wrong_token_is_rejected() {
    let ha = MockHa::start(scenario());
    let mut ws = connect(&ha.url);
    recv(&mut ws);
    send(&mut ws, json!({"type":"auth","access_token":"wrong"}));
    assert_eq!(recv(&mut ws)["type"], "auth_invalid");
}

#[test]
fn reject_service_returns_error() {
    let s = Scenario {
        faults: Faults {
            reject_services: vec!["light".into()],
            ..Faults::default()
        },
        ..scenario()
    };
    let token = s.token.clone();
    let ha = MockHa::start(s);
    let mut ws = connect(&ha.url);
    subscribed(&mut ws, &token);
    send(
        &mut ws,
        json!({"id":5,"type":"call_service","domain":"light","service":"turn_on","target":{"entity_id":"light.demo"},"service_data":{}}),
    );
    let res = recv(&mut ws);
    assert_eq!(res["success"], false);
    assert_eq!(res["error"]["code"], "home_assistant_error");
    assert_eq!(ha.state_of("light.demo").as_deref(), Some("off"));
}

#[test]
fn delay_postpones_service_effects() {
    let s = Scenario {
        faults: Faults {
            delay_ms: 200,
            ..Faults::default()
        },
        ..scenario()
    };
    let token = s.token.clone();
    let ha = MockHa::start(s);
    let mut ws = connect(&ha.url);
    subscribed(&mut ws, &token);
    let t0 = Instant::now();
    send(
        &mut ws,
        json!({"id":5,"type":"call_service","domain":"light","service":"turn_on","target":{"entity_id":"light.demo"},"service_data":{}}),
    );
    recv(&mut ws);
    assert!(t0.elapsed() >= Duration::from_millis(190));
}

#[test]
fn drop_after_closes_socket() {
    let s = Scenario {
        faults: Faults {
            drop_after_frames: Some(3),
            ..Faults::default()
        },
        ..scenario()
    };
    let token = s.token.clone();
    let ha = MockHa::start(s);
    let mut ws = connect(&ha.url);
    // auth_required, auth_ok, subscribe result = 3 frames; then the socket goes away
    assert_eq!(recv(&mut ws)["type"], "auth_required");
    send(&mut ws, json!({"type":"auth","access_token":token}));
    recv(&mut ws);
    send(&mut ws, json!({"id":1,"type":"subscribe_entities"}));
    recv(&mut ws);
    let mut closed = false;
    for _ in 0..10 {
        match ws.read() {
            Ok(Message::Close(_)) | Err(_) => {
                closed = true;
                break;
            }
            Ok(_) => {}
        }
    }
    assert!(closed);
}

#[test]
fn kick_clients_closes_and_allows_reconnect() {
    let s = scenario();
    let token = s.token.clone();
    let ha = MockHa::start(s);
    let mut ws = connect(&ha.url);
    subscribed(&mut ws, &token);
    ha.kick_clients();
    let mut closed = false;
    for _ in 0..10 {
        if matches!(ws.read(), Ok(Message::Close(_)) | Err(_)) {
            closed = true;
            break;
        }
    }
    assert!(closed);
    let mut ws2 = connect(&ha.url);
    subscribed(&mut ws2, &token);
    assert_eq!(ha.connection_count(), 2);
}

#[test]
fn noise_emits_roughly_n_per_second() {
    let s = Scenario {
        noise: Some(NoiseTraffic {
            changes_per_sec: 50,
            entity_prefix: "sensor.noise_".into(),
            entity_count: 10,
            live: None,
        }),
        ..scenario()
    };
    let token = s.token.clone();
    let ha = MockHa::start(s);
    let mut ws = connect(&ha.url);
    let a = subscribed(&mut ws, &token);
    assert!(
        a.get("sensor.noise_0").is_some(),
        "noise entities exist from the start"
    );
    let t0 = Instant::now();
    let mut changes = 0;
    while t0.elapsed() < Duration::from_secs(2) {
        let ev = recv(&mut ws);
        changes += ev["event"]["c"].as_object().map_or(0, |m| m.len());
    }
    assert!((80..=120).contains(&changes), "{changes} changes in 2 s");
}

#[test]
fn live_sensor_walks_once_per_second() {
    let s = Scenario {
        noise: Some(NoiseTraffic {
            changes_per_sec: 20,
            entity_prefix: "sensor.noise_".into(),
            entity_count: 10,
            live: Some(("sensor.live_temp".into(), 2)),
        }),
        ..scenario()
    };
    let token = s.token.clone();
    let ha = MockHa::start(s);
    let mut ws = connect(&ha.url);
    let a = subscribed(&mut ws, &token);
    let first: f64 = a["sensor.live_temp"]["s"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(first.is_finite());
    let t0 = Instant::now();
    let mut values = Vec::new();
    while t0.elapsed() < Duration::from_millis(2_200) {
        let ev = recv(&mut ws);
        if let Some(c) = ev["event"]["c"]["sensor.live_temp"]["+"]["s"].as_str() {
            values.push(c.parse::<f64>().expect("a number"));
        }
    }
    assert!((3..=5).contains(&values.len()), "{values:?}");
    assert!(
        values.windows(2).all(|w| (w[0] - w[1]).abs() <= 0.5),
        "{values:?}"
    );
}
