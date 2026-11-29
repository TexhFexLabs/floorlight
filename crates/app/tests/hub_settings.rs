//! Hub-wide settings over the hub (P3.1.5).

mod support;

use std::time::{Duration, Instant};

use floorlight_app::config::HubConfig;
use floorlight_protocol::{ClientMsg, HubSettings, ServerMsg, encode};
use floorlight_testkit::{MockHubClient, http};
use support::{mock, start};

fn settings_of(c: &mut MockHubClient) -> HubSettings {
    match c
        .recv_until(|m| matches!(m, ServerMsg::HubSettings(_)))
        .unwrap()
    {
        ServerMsg::HubSettings(s) => s,
        _ => unreachable!(),
    }
}

#[test]
fn settings_never_carry_the_token() {
    let mock = mock();
    let hub = start(&mock, false);
    let mut admin = hub.client(&hub.admin.token);
    admin.send(&ClientMsg::GetHubSettings).unwrap();
    let s = settings_of(&mut admin);
    assert!(s.has_token);
    let bytes = encode(&ServerMsg::HubSettings(s));
    let token = mock.token().as_bytes();
    assert!(
        !bytes.windows(token.len()).any(|w| w == token),
        "the HA token never leaves the core host"
    );
}

#[test]
fn non_admin_cannot_set_settings() {
    let mock = mock();
    let hub = start(&mock, false);
    let mut controller = hub.client(&hub.controller.token);
    let mut admin = hub.client(&hub.admin.token);
    admin.send(&ClientMsg::GetHubSettings).unwrap();
    let before = settings_of(&mut admin);
    let mut change = before.clone();
    change.theme = Some("evil".into());
    controller.send(&ClientMsg::SetHubSettings(change)).unwrap();
    controller.send(&ClientMsg::GetHubSettings).unwrap();
    let late = controller.drain_for(Duration::from_millis(300));
    assert!(
        !late.iter().any(|m| matches!(m, ServerMsg::HubSettings(_))),
        "{late:?}"
    );
    admin.send(&ClientMsg::GetHubSettings).unwrap();
    assert_eq!(settings_of(&mut admin), before);
}

/// Review M4: `web = false` turns the browser client off at once: no page, no assets,
/// no browser pairing. Native pairing and sessions keep working.
#[test]
fn web_off_stops_serving_the_browser_client() {
    let mock = mock();
    let hub = start(&mock, false);
    let mut admin = hub.client(&hub.admin.token);
    let form = [("Content-Type", "application/x-www-form-urlencoded")];
    let (status, _) = http(&hub.addr, "GET", "/pair", &[], b"").unwrap();
    assert_eq!(status, 200, "on by default");

    admin.send(&ClientMsg::GetHubSettings).unwrap();
    let mut s = settings_of(&mut admin);
    s.web = false;
    admin.send(&ClientMsg::SetHubSettings(s)).unwrap();
    assert!(!settings_of(&mut admin).web);
    for (method, path, headers, body) in [
        ("GET", "/", &[][..], &b""[..]),
        ("GET", "/pair", &[][..], b""),
        ("GET", "/auth", &[][..], b""),
        ("GET", "/sw.js", &[][..], b""),
        ("POST", "/pair", &form[..], b"code=123456&name=x"),
    ] {
        let (status, _) = http(&hub.addr, method, path, headers, body).unwrap();
        assert_eq!(status, 404, "{method} {path}");
    }
    // the native client still pairs and connects
    admin
        .send(&ClientMsg::IssueCode {
            role: floorlight_protocol::Role::Viewer,
        })
        .unwrap();
    let ServerMsg::PairCode { code, .. } = admin
        .recv_until(|m| matches!(m, ServerMsg::PairCode { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    let res = floorlight_testkit::pair(
        &hub.addr,
        &floorlight_protocol::PairRequest {
            fp_proof: Some(support::plain_proof(&code)),
            code,
            name: "native".into(),
        },
    )
    .expect("native pairing");
    let _ = hub.client(&res.token);
}

#[test]
fn settings_save_but_never_redirect_the_token() {
    let first = mock();
    let second = mock();
    let hub = start(&first, false);
    let mut admin = hub.client(&hub.admin.token);
    admin.send(&ClientMsg::GetHubSettings).unwrap();
    let mut s = settings_of(&mut admin);
    let url = s.ha_url.clone();
    s.theme = Some("dark".into());
    admin.send(&ClientMsg::SetHubSettings(s.clone())).unwrap();
    assert_eq!(settings_of(&mut admin).theme.as_deref(), Some("dark"));
    let saved = HubConfig::load(&hub.dir.join("hub.toml")).unwrap();
    assert_eq!(saved.theme.as_deref(), Some("dark"));

    // review I1: an admin (here not even on a secure transport) cannot point the hub at
    // another host: the stored HA token would go there in the auth message
    s.ha_url = Some(second.url.clone().into());
    admin.send(&ClientMsg::SetHubSettings(s)).unwrap();
    assert_eq!(
        settings_of(&mut admin).ha_url,
        url,
        "the URL did not change"
    );
    let deadline = Instant::now() + Duration::from_millis(800);
    while Instant::now() < deadline {
        assert_eq!(second.connection_count(), 0, "the token never left");
        std::thread::sleep(Duration::from_millis(20));
    }
}
