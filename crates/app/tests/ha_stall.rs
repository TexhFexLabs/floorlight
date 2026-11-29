//! A Home Assistant that hangs does not stall the hub (review M1): pairing, the token
//! check before an upgrade and the session's `Welcome` are answered while the connect to
//! HA is still pending.

mod support;

use std::net::TcpListener;
use std::time::{Duration, Instant};

use floorlight_protocol::{PairRequest, Role, ServerMsg};
use floorlight_testkit::MockHubClient;
use support::start_with_ha;

#[test]
fn pairing_and_welcome_are_answered_while_ha_hangs() {
    // accepts TCP (the kernel backlog) but never completes the WebSocket handshake
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let ha_url = format!("ws://{}/api/websocket", silent.local_addr().unwrap());
    let started = Instant::now();
    let hub = start_with_ha(&ha_url, "t", false);
    // `start` pairs three devices over HTTP
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "pairing took {:?}",
        started.elapsed()
    );

    let t = Instant::now();
    let mut c = MockHubClient::connect_hello(&hub.url, Some(&hub.admin.token)).expect("upgrade");
    let welcome = c
        .recv_until(|m| matches!(m, ServerMsg::Welcome { .. }))
        .expect("welcome");
    assert!(
        matches!(
            welcome,
            ServerMsg::Welcome {
                role: Role::Admin,
                ..
            }
        ),
        "{welcome:?}"
    );
    assert!(
        t.elapsed() < Duration::from_secs(1),
        "welcome took {:?}",
        t.elapsed()
    );

    // and a fresh code pairs at once
    c.send(&floorlight_protocol::ClientMsg::IssueCode { role: Role::Viewer })
        .unwrap();
    let ServerMsg::PairCode { code, .. } = c
        .recv_until(|m| matches!(m, ServerMsg::PairCode { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    let t = Instant::now();
    floorlight_testkit::pair(
        &hub.addr,
        &PairRequest {
            fp_proof: Some(support::plain_proof(&code)),
            code,
            name: "late".into(),
        },
    )
    .expect("pairing");
    assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
    drop(silent);
}
