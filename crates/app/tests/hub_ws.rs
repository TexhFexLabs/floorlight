//! The hub endpoint end to end: the I/O thread with the mock HA, the hub server on
//! loopback, and several protocol clients (P3.1.1).

use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};

use floorlight_app::io_thread::{HubListen, IoConfig, IoThread, IoWake};
use floorlight_core::{IN_PROC_CAPACITY, Waker, in_proc_pair};
use floorlight_ha::Token;
use floorlight_protocol::{
    ClientMsg, Command, CommandId, CommandOutcome, EntityDiff, EntityRef, PROTOCOL_VERSION,
    ServerMsg, SourceId,
};
use floorlight_testkit::{MockEntity, MockHa, MockHaHandle, MockHubClient, RecvError, Scenario};

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

fn mock() -> MockHaHandle {
    MockHa::start(Scenario {
        entities: vec![MockEntity::new("light.demo", "off")],
        ..Scenario::default()
    })
}

fn cfg(mock: &MockHaHandle) -> IoConfig {
    IoConfig {
        ha_url: mock.url.clone(),
        token: Token::new(mock.token()),
        ca_file: None,
    }
}

/// A headless hub (`--role hub`) on a free loopback port; returns its `/ws` URL.
fn hub(mock: &MockHaHandle) -> (IoThread, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("ws://{}/ws", listener.local_addr().unwrap());
    let io = IoThread::spawn_with(cfg(mock), None, Some(HubListen { listener }), IoWake::new())
        .expect("io thread");
    (io, url)
}

/// A connected client that has received its first snapshot.
fn client(url: &str) -> MockHubClient {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut c = loop {
        match MockHubClient::connect_hello(url, None) {
            Ok(c) => break c,
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => panic!("cannot connect: {e}"),
        }
    };
    c.recv_until(|m| matches!(m, ServerMsg::Snapshot { .. }))
        .expect("snapshot");
    c
}

fn demo() -> EntityRef {
    EntityRef::new(SourceId(0), "light.demo")
}

fn toggle(id: u32) -> ClientMsg {
    ClientMsg::Command {
        id: CommandId(id),
        cmd: Command::CallService {
            domain: "light".into(),
            service: "toggle".into(),
            target: demo(),
            data: vec![],
            optimistic: None,
        },
    }
}

fn is_demo_on(m: &ServerMsg) -> bool {
    match m {
        ServerMsg::EntityDelta(diffs) => diffs.iter().any(|d| {
            matches!(d, EntityDiff::Change { id, state: Some(s), .. } if *id == demo() && &**s == "on")
        }),
        _ => false,
    }
}

#[test]
fn toggle_from_a_reaches_b_and_c() {
    let mock = mock();
    let (_io, url) = hub(&mock);
    let mut a = client(&url);
    let mut b = client(&url);
    let mut c = client(&url);
    a.send(&toggle(1)).unwrap();
    b.recv_until(is_demo_on).expect("B sees the delta");
    c.recv_until(is_demo_on).expect("C sees the delta");
    let got = a
        .recv_until(|m| matches!(m, ServerMsg::CommandResult { .. }))
        .unwrap();
    assert_eq!(
        got,
        ServerMsg::CommandResult {
            id: CommandId(1),
            outcome: CommandOutcome::Ok
        }
    );
    for other in [&mut b, &mut c] {
        let late = other.drain_for(Duration::from_millis(300));
        assert!(
            !late
                .iter()
                .any(|m| matches!(m, ServerMsg::CommandResult { .. })),
            "only the sender gets the result: {late:?}"
        );
    }
    assert_eq!(mock.state_of("light.demo").as_deref(), Some("on"));
}

/// `hub+app`: the local UI keeps the in-process lane and sees remote commands.
#[test]
fn local_ui_sees_a_remote_toggle() {
    let mock = mock();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("ws://{}/ws", listener.local_addr().unwrap());
    let wake = IoWake::new();
    let (server, local) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
    let _io =
        IoThread::spawn_with(cfg(&mock), Some(server), Some(HubListen { listener }), wake).unwrap();
    local
        .send(ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        })
        .unwrap();
    let mut a = client(&url);
    a.send(&toggle(1)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut seen = false;
    while Instant::now() < deadline && !seen {
        match local.try_recv() {
            Some(m) => seen = is_demo_on(&m),
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    assert!(seen, "the local UI saw the remote toggle");
}

#[test]
fn oversized_frame_closes_session() {
    let mock = mock();
    let (_io, url) = hub(&mock);
    let mut a = client(&url);
    let mut b = client(&url);
    a.send_raw(vec![0; 2 * 1024 * 1024]).unwrap();
    assert!(a.wait_closed(), "the oversized sender is closed");
    b.send(&toggle(1)).unwrap();
    b.recv_until(|m| matches!(m, ServerMsg::CommandResult { .. }))
        .expect("the others keep working");
}

#[test]
fn garbage_frame_closes_session() {
    let mock = mock();
    let (_io, url) = hub(&mock);
    let mut a = client(&url);
    let mut b = client(&url);
    a.send_raw(vec![0xff, 0xff, 0xff, 0xff]).unwrap();
    assert!(a.wait_closed());
    b.send(&toggle(1)).unwrap();
    b.recv_until(is_demo_on).expect("the others keep working");
}

#[test]
fn version_mismatch_is_answered_then_closed() {
    let mock = mock();
    let (_io, url) = hub(&mock);
    let _wait = client(&url);
    let mut c = MockHubClient::connect(&url, None).unwrap();
    c.send(&ClientMsg::Hello { version: 2 }).unwrap();
    let got = c.recv().unwrap();
    assert!(
        matches!(got, ServerMsg::Hello { error: Some(_), .. }),
        "{got:?}"
    );
    assert_eq!(
        c.recv_timeout(Duration::from_secs(5)),
        Err(RecvError::Closed)
    );
}

#[test]
fn health_answers() {
    use std::io::{Read, Write};
    let mock = mock();
    let (_io, url) = hub(&mock);
    let _wait = client(&url);
    let addr = url.trim_start_matches("ws://").trim_end_matches("/ws");
    let mut s = std::net::TcpStream::connect(addr).unwrap();
    s.write_all(b"GET /health HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut body = String::new();
    s.read_to_string(&mut body).unwrap();
    assert!(body.starts_with("HTTP/1.1 200"), "{body}");
}
