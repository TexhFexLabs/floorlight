//! Hub-wide settings over the hub (P3.1.5).

mod support;

use std::time::{Duration, Instant};

use floorlight_app::config::HubConfig;
use floorlight_protocol::{ClientMsg, HubSettings, ServerMsg, encode};
use floorlight_testkit::MockHubClient;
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

#[test]
fn changing_the_ha_url_saves_and_reconnects() {
    let first = mock();
    let second = mock();
    let hub = start(&first, false);
    let mut admin = hub.client(&hub.admin.token);
    admin.send(&ClientMsg::GetHubSettings).unwrap();
    let mut s = settings_of(&mut admin);
    s.ha_url = Some(second.url.clone().into());
    s.theme = Some("dark".into());
    admin.send(&ClientMsg::SetHubSettings(s.clone())).unwrap();
    let got = settings_of(&mut admin);
    assert_eq!(got.ha_url.as_deref(), Some(second.url.as_str()));
    let saved = HubConfig::load(&hub.dir.join("hub.toml")).unwrap();
    assert_eq!(saved.ha_url.as_deref(), Some(second.url.as_str()));
    assert_eq!(saved.theme.as_deref(), Some("dark"));
    let deadline = Instant::now() + Duration::from_secs(5);
    while second.connection_count() == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        second.connection_count() >= 1,
        "the core connected to the new URL"
    );

    // an invalid URL is refused and nothing changes
    s.ha_url = Some("http://not-websocket".into());
    admin.send(&ClientMsg::SetHubSettings(s)).unwrap();
    assert_eq!(
        settings_of(&mut admin).ha_url.as_deref(),
        Some(second.url.as_str())
    );
}
