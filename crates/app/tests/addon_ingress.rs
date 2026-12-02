//! The Home Assistant add-on's panel end to end (P8.13.2, ADR 0048): the hub reads HA's
//! user list, and a session through the ingress port gets the HA user's role without any
//! pairing.

mod support;

use std::time::Duration;

use floorlight_protocol::{ClientMsg, PROTOCOL_VERSION, Role, ServerMsg};
use floorlight_testkit::{MockEntity, MockHa, MockHubClient, Scenario};

/// The role in the `Welcome` of a panel session for `user`.
fn panel_role(ingress: &str, user: &str) -> Option<Role> {
    let url = format!("ws://{ingress}/ws");
    let mut c = MockHubClient::connect_with(
        &url,
        None,
        &[
            ("x-remote-user-id", user),
            ("x-ingress-path", "/api/hassio_ingress/test"),
        ],
    )
    .ok()?;
    c.send(&ClientMsg::Hello {
        version: PROTOCOL_VERSION,
    })
    .ok()?;
    match c.recv_until(|m| matches!(m, ServerMsg::Welcome { .. })) {
        Ok(ServerMsg::Welcome { role, .. }) => Some(role),
        _ => None,
    }
}

/// Waits until `user` gets `want` (the user list arrives a tick after HA connects).
fn eventually(ingress: &str, user: &str, want: Role) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let got = panel_role(ingress, user);
        if got == Some(want) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "{user}: {got:?}, want {want:?}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn ha_admins_are_admins_in_the_panel() {
    let mock = MockHa::start(Scenario {
        entities: vec![MockEntity::new("light.demo", "off")],
        auth_list: vec![("a1".into(), true), ("u2".into(), false)],
        ..Scenario::default()
    });
    let (_hub, ingress) = support::start_addon(&mock, &[]);
    eventually(&ingress, "a1", Role::Admin);
    assert_eq!(panel_role(&ingress, "u2"), Some(Role::Controller));
    assert_eq!(panel_role(&ingress, "stranger"), Some(Role::Controller));
}

#[test]
fn admin_users_option_when_ha_refuses_the_list() {
    let mock = MockHa::start(Scenario {
        entities: vec![MockEntity::new("light.demo", "off")],
        ..Scenario::default()
    });
    let (_hub, ingress) = support::start_addon(&mock, &["a9"]);
    eventually(&ingress, "a9", Role::Admin);
    assert_eq!(panel_role(&ingress, "a1"), Some(Role::Controller));
}
