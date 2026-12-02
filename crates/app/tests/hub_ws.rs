//! The hub endpoint end to end: the I/O thread with the mock HA, the hub server on
//! loopback, and several protocol clients (P3.1.1).

use std::time::{Duration, Instant};

use floorlight_protocol::{
    ClientMsg, Command, CommandId, CommandOutcome, EntityDiff, EntityRef, PROTOCOL_VERSION,
    ServerMsg, SourceId,
};
use floorlight_testkit::{MockHubClient, RecvError};

mod support;

use support::{mock, start};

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
    let hub = start(&mock, false);
    let mut a = hub.client(&hub.controller.token);
    let mut b = hub.client(&hub.viewer.token);
    let mut c = hub.client(&hub.admin.token);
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
    let hub = start(&mock, true);
    let local = hub.local.as_ref().unwrap();
    local
        .send(ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        })
        .unwrap();
    let mut a = hub.client(&hub.controller.token);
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
    let hub = start(&mock, false);
    let mut a = hub.client(&hub.controller.token);
    let mut b = hub.client(&hub.controller.token);
    a.send_raw(vec![0; 2 * 1024 * 1024]).unwrap();
    assert!(a.wait_closed(), "the oversized sender is closed");
    b.send(&toggle(1)).unwrap();
    b.recv_until(|m| matches!(m, ServerMsg::CommandResult { .. }))
        .expect("the others keep working");
}

#[test]
fn garbage_frame_closes_session() {
    let mock = mock();
    let hub = start(&mock, false);
    let mut a = hub.client(&hub.controller.token);
    let mut b = hub.client(&hub.controller.token);
    a.send_raw(vec![0xff, 0xff, 0xff, 0xff]).unwrap();
    assert!(a.wait_closed());
    b.send(&toggle(1)).unwrap();
    b.recv_until(is_demo_on).expect("the others keep working");
}

#[test]
fn version_mismatch_is_answered_then_closed() {
    let mock = mock();
    let hub = start(&mock, false);
    let mut c = MockHubClient::connect(&hub.url, Some(&hub.viewer.token)).unwrap();
    // an app from before phase 8 (protocol 1) against this hub
    c.send(&ClientMsg::Hello {
        version: PROTOCOL_VERSION - 1,
    })
    .unwrap();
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
    let hub = start(&mock, false);
    let mut s = std::net::TcpStream::connect(&hub.addr).unwrap();
    s.write_all(b"GET /health HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut body = String::new();
    s.read_to_string(&mut body).unwrap();
    assert!(body.starts_with("HTTP/1.1 200"), "{body}");
}
