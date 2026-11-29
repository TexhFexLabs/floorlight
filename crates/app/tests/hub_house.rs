//! House edits through the hub with revision checks (P3.1.4).

mod support;

use std::time::Duration;

use floorlight_house::model::{from_ron_str, to_ron_string};
use floorlight_protocol::{ClientMsg, PairRequest, Role, SaveOutcome, ServerMsg};
use floorlight_testkit::{MockHubClient, pair};
use support::{MINIMAL, mock, start};

fn renamed(name: &str) -> Box<str> {
    let mut h = from_ron_str(MINIMAL).unwrap();
    h.name = name.into();
    to_ron_string(&h).into()
}

fn house_of(c: &mut MockHubClient) -> (u64, Box<str>) {
    match c
        .recv_until(|m| matches!(m, ServerMsg::House { .. }))
        .unwrap()
    {
        ServerMsg::House { rev, doc } => (rev, doc),
        _ => unreachable!(),
    }
}

fn save_result(c: &mut MockHubClient) -> (u64, SaveOutcome) {
    match c
        .recv_until(|m| matches!(m, ServerMsg::SaveResult { .. }))
        .unwrap()
    {
        ServerMsg::SaveResult {
            base_revision,
            outcome,
        } => (base_revision, outcome),
        _ => unreachable!(),
    }
}

fn save(base: u64, doc: Box<str>) -> ClientMsg {
    ClientMsg::SaveHouse {
        base_revision: base,
        doc,
    }
}

/// Connects and returns the client with the house it got after `Welcome`.
fn connect(hub: &support::TestHub, token: &str) -> (MockHubClient, u64) {
    let mut c = MockHubClient::connect_hello(&hub.url, Some(token)).unwrap();
    let (rev, doc) = house_of(&mut c);
    assert_eq!(from_ron_str(&doc).unwrap(), from_ron_str(MINIMAL).unwrap());
    (c, rev)
}

#[test]
fn stale_revision_conflicts() {
    let mock = mock();
    let hub = start(&mock, false);
    // a second admin device
    let (mut a, rev) = connect(&hub, &hub.admin.token);
    a.send(&ClientMsg::IssueCode { role: Role::Admin }).unwrap();
    let ServerMsg::PairCode { code, .. } = a
        .recv_until(|m| matches!(m, ServerMsg::PairCode { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    let b_token = pair(
        &hub.addr,
        &PairRequest {
            fp_proof: Some(support::plain_proof(&code)),
            code,
            name: "B".into(),
        },
    )
    .unwrap()
    .token;
    let (mut b, b_rev) = connect(&hub, &b_token);
    assert_eq!(rev, b_rev, "both editors start at the same revision");
    let r = rev;

    a.send(&save(r, renamed("A"))).unwrap();
    assert_eq!(save_result(&mut a), (r, SaveOutcome::Saved { rev: r + 1 }));
    let got = b.recv_until(|m| matches!(m, ServerMsg::HouseRevision { .. }));
    assert_eq!(got, Ok(ServerMsg::HouseRevision { rev: r + 1 }));
    let (rev, doc) = house_of(&mut b);
    assert_eq!(rev, r + 1);
    assert_eq!(from_ron_str(&doc).unwrap().name, "A");

    b.send(&save(r, renamed("B"))).unwrap();
    assert_eq!(
        save_result(&mut b),
        (r, SaveOutcome::Conflict { current: r + 1 })
    );
    let on_disk = std::fs::read_to_string(&hub.house_file).unwrap();
    assert_eq!(
        from_ron_str(&on_disk).unwrap().name,
        "A",
        "the file holds A's document"
    );
}

#[test]
fn invalid_doc_is_refused() {
    let mock = mock();
    let hub = start(&mock, false);
    let before = std::fs::read(&hub.house_file).unwrap();
    let (mut a, rev) = connect(&hub, &hub.admin.token);
    a.send(&save(rev, "(schema: 1, broken".into())).unwrap();
    assert!(matches!(
        save_result(&mut a),
        (r, SaveOutcome::Invalid { .. }) if r == rev
    ));
    assert_eq!(std::fs::read(&hub.house_file).unwrap(), before);
}

#[test]
fn viewer_gets_the_house_but_cannot_save() {
    let mock = mock();
    let hub = start(&mock, false);
    let before = std::fs::read(&hub.house_file).unwrap();
    let (mut v, rev) = connect(&hub, &hub.viewer.token);
    v.send(&save(rev, renamed("V"))).unwrap();
    let late = v.drain_for(Duration::from_millis(300));
    assert!(
        !late
            .iter()
            .any(|m| matches!(m, ServerMsg::SaveResult { .. })),
        "{late:?}"
    );
    assert_eq!(std::fs::read(&hub.house_file).unwrap(), before);
    // any role may ask again
    v.send(&ClientMsg::GetHouse).unwrap();
    assert_eq!(house_of(&mut v).0, rev);
}

/// `hub+app`: the local UI saves through the same path and remote clients see it.
#[test]
fn local_ui_saves_reach_remote_clients() {
    let mock = mock();
    let hub = start(&mock, true);
    let local = hub.local.as_ref().unwrap();
    let (mut viewer, r) = connect(&hub, &hub.viewer.token);
    local
        .send(ClientMsg::Hello {
            version: floorlight_protocol::PROTOCOL_VERSION,
        })
        .unwrap();
    local.send(save(r, renamed("Local"))).unwrap();
    let (rev, doc) = house_of(&mut viewer);
    assert_eq!(rev, r + 1);
    assert_eq!(from_ron_str(&doc).unwrap().name, "Local");
}
