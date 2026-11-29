//! Pairing, device tokens and roles over the real hub endpoint (P3.1.2, review focus 5).

mod support;

use std::time::Duration;

use floorlight_protocol::{
    ClientMsg, Command, CommandId, CommandOutcome, EntityRef, PairRequest, Role, ServerMsg,
    SourceId,
};
use floorlight_testkit::{MockHubClient, http, pair};
use support::{SECRET, mock, start};

fn toggle(id: u32) -> ClientMsg {
    ClientMsg::Command {
        id: CommandId(id),
        cmd: Command::CallService {
            domain: "light".into(),
            service: "toggle".into(),
            target: EntityRef::new(SourceId(0), "light.demo"),
            data: vec![],
            optimistic: None,
        },
    }
}

fn result_of(c: &mut MockHubClient) -> CommandOutcome {
    match c
        .recv_until(|m| matches!(m, ServerMsg::CommandResult { .. }))
        .unwrap()
    {
        ServerMsg::CommandResult { outcome, .. } => outcome,
        _ => unreachable!(),
    }
}

#[test]
fn no_or_unknown_token_is_refused_before_the_upgrade() {
    let mock = mock();
    let hub = start(&mock, false);
    let e = MockHubClient::connect(&hub.url, None).err().unwrap();
    assert!(e.contains("401"), "{e}");
    let e = MockHubClient::connect(&hub.url, Some(&"0".repeat(64)))
        .err()
        .unwrap();
    assert!(e.contains("401"), "{e}");
}

#[test]
fn every_role_is_enforced() {
    let mock = mock();
    let hub = start(&mock, false);
    let mut viewer = hub.client(&hub.viewer.token);
    let mut controller = hub.client(&hub.controller.token);
    let mut admin = hub.client(&hub.admin.token);

    viewer.send(&toggle(1)).unwrap();
    assert!(
        matches!(result_of(&mut viewer), CommandOutcome::Err { code, .. } if &*code == "forbidden")
    );
    controller.send(&toggle(1)).unwrap();
    assert_eq!(result_of(&mut controller), CommandOutcome::Ok);

    // controllers may not manage devices or save the house
    controller.send(&ClientMsg::ListDevices).unwrap();
    controller
        .send(&ClientMsg::SaveHouse {
            base_revision: 1,
            doc: "x".into(),
        })
        .unwrap();
    let late = controller.drain_for(Duration::from_millis(300));
    assert!(
        !late.iter().any(|m| matches!(m, ServerMsg::Devices(_))),
        "{late:?}"
    );

    admin.send(&ClientMsg::ListDevices).unwrap();
    let ServerMsg::Devices(list) = admin
        .recv_until(|m| matches!(m, ServerMsg::Devices(_)))
        .unwrap()
    else {
        unreachable!()
    };
    let mut roles: Vec<Role> = list.iter().map(|d| d.role).collect();
    roles.sort();
    assert_eq!(roles, [Role::Viewer, Role::Controller, Role::Admin]);
}

#[test]
fn an_admin_issues_a_code_that_pairs_once() {
    let mock = mock();
    let hub = start(&mock, false);
    let mut admin = hub.client(&hub.admin.token);
    admin
        .send(&ClientMsg::IssueCode {
            role: Role::Controller,
        })
        .unwrap();
    let ServerMsg::PairCode { code, role, .. } = admin
        .recv_until(|m| matches!(m, ServerMsg::PairCode { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    assert_eq!(role, Role::Controller);
    let req = PairRequest {
        fp_proof: Some(support::plain_proof(&code)),
        code,
        name: "Phone".into(),
    };
    let res = pair(&hub.addr, &req).unwrap();
    assert_eq!(res.role, Role::Controller);
    let again = pair(&hub.addr, &req).unwrap_err();
    assert_eq!(again.0, 403, "{again:?}");
    // the new token works
    let mut phone = hub.client(&res.token);
    phone.send(&toggle(5)).unwrap();
    assert_eq!(result_of(&mut phone), CommandOutcome::Ok);
}

#[test]
fn revoked_token_is_closed_and_refused() {
    let mock = mock();
    let hub = start(&mock, false);
    let mut viewer = hub.client(&hub.viewer.token);
    let mut admin = hub.client(&hub.admin.token);
    admin
        .send(&ClientMsg::RevokeDevice {
            id: hub.viewer.device,
        })
        .unwrap();
    let ServerMsg::Devices(list) = admin
        .recv_until(|m| matches!(m, ServerMsg::Devices(_)))
        .unwrap()
    else {
        unreachable!()
    };
    assert!(list.iter().all(|d| d.id != hub.viewer.device));
    assert!(viewer.wait_closed(), "the open session is closed at once");
    let e = MockHubClient::connect(&hub.url, Some(&hub.viewer.token))
        .err()
        .unwrap();
    assert!(e.contains("401"), "{e}");
}

#[test]
fn five_wrong_codes_lock_pairing_over_http() {
    let mock = mock();
    let hub = start(&mock, false);
    let wrong = PairRequest {
        fp_proof: Some(support::plain_proof("abcdef")),
        code: "abcdef".into(),
        name: "x".into(),
    };
    for _ in 0..5 {
        assert_eq!(pair(&hub.addr, &wrong).unwrap_err().0, 403);
    }
    assert_eq!(pair(&hub.addr, &wrong).unwrap_err().0, 429);
}

#[test]
fn cli_code_needs_the_secret() {
    let mock = mock();
    let hub = start(&mock, false);
    let path = "/local/code?role=viewer";
    let (status, _) = http(&hub.addr, "POST", path, &[], b"").unwrap();
    assert_eq!(status, 403);
    let (status, _) = http(
        &hub.addr,
        "POST",
        path,
        &[("X-Floorlight-Secret", "wrong")],
        b"",
    )
    .unwrap();
    assert_eq!(status, 403);
    let (status, body) = http(
        &hub.addr,
        "POST",
        path,
        &[("X-Floorlight-Secret", SECRET)],
        b"",
    )
    .unwrap();
    assert_eq!(status, 200);
    let body = String::from_utf8(body).unwrap();
    let code = body.split_whitespace().next().unwrap();
    assert!(
        code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()),
        "{body}"
    );
    let res = pair(
        &hub.addr,
        &PairRequest {
            fp_proof: Some(support::plain_proof(code)),
            code: code.into(),
            name: "cli".into(),
        },
    )
    .unwrap();
    assert_eq!(res.role, Role::Viewer);
}
