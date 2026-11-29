//! HA credentials through the hub and the transport guard (P3.1.6, review focus 3).

mod support;

use std::time::{Duration, Instant};

use floorlight_app::config::HubConfig;
use floorlight_app::credentials::load_credentials;
use floorlight_protocol::{ClientMsg, HubSettings, Secret, ServerMsg};
use floorlight_testkit::{MockHaHandle, MockHubClient};
use support::{TestHub, mock, start};

fn settings_of(c: &mut MockHubClient) -> HubSettings {
    match c
        .recv_until(|m| matches!(m, ServerMsg::HubSettings(_)))
        .unwrap()
    {
        ServerMsg::HubSettings(s) => s,
        _ => unreachable!(),
    }
}

fn result_of(c: &mut MockHubClient) -> (bool, Option<Box<str>>) {
    match c
        .recv_until(|m| matches!(m, ServerMsg::CredentialsResult { .. }))
        .unwrap()
    {
        ServerMsg::CredentialsResult { ok, error } => (ok, error),
        _ => unreachable!(),
    }
}

fn admin_with(hub: &TestHub, headers: &[(&'static str, &str)]) -> MockHubClient {
    let mut c = MockHubClient::connect_with(&hub.url, Some(&hub.admin.token), headers).unwrap();
    c.send(&ClientMsg::Hello {
        version: floorlight_protocol::PROTOCOL_VERSION,
    })
    .unwrap();
    c.recv_until(|m| matches!(m, ServerMsg::Welcome { .. }))
        .unwrap();
    c
}

fn set(target: &MockHaHandle) -> ClientMsg {
    ClientMsg::SetHaCredentials {
        url: target.url.clone().into(),
        token: Secret(target.token().into()),
    }
}

#[test]
fn credentials_are_written_0600_and_reconnect() {
    let first = mock();
    let second = mock();
    let hub = start(&first, false);
    let mut admin = admin_with(&hub, &[]);
    admin.send(&ClientMsg::GetHubSettings).unwrap();
    assert!(
        settings_of(&mut admin).credentials_allowed,
        "loopback without proxy headers is the hub machine itself"
    );
    admin.send(&set(&second)).unwrap();
    assert_eq!(result_of(&mut admin), (true, None));
    let creds = hub.dir.join("credentials.toml");
    assert_eq!(
        load_credentials(&creds).unwrap().ha_token.expose(),
        second.token(),
        "load_credentials also checks the file is 0600"
    );
    let saved = HubConfig::load(&hub.dir.join("hub.toml")).unwrap();
    assert_eq!(saved.ha_url.as_deref(), Some(second.url.as_str()));
    let deadline = Instant::now() + Duration::from_secs(5);
    while second.connection_count() == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(second.connection_count() >= 1, "the core reconnected");
}

#[test]
fn proxied_plain_http_cannot_submit_credentials() {
    let first = mock();
    let hub = start(&first, false);
    let mut admin = admin_with(&hub, &[("x-forwarded-for", "192.168.1.20")]);
    admin.send(&ClientMsg::GetHubSettings).unwrap();
    assert!(
        !settings_of(&mut admin).credentials_allowed,
        "the UI shows the hint"
    );
    admin.send(&set(&first)).unwrap();
    assert_eq!(
        result_of(&mut admin),
        (false, Some("insecure-transport".into()))
    );
    assert!(!hub.dir.join("credentials.toml").exists());
}

#[test]
fn a_proxy_that_terminated_https_may_submit() {
    let first = mock();
    let hub = start(&first, false);
    let mut admin = admin_with(
        &hub,
        &[
            ("x-forwarded-for", "192.168.1.20"),
            ("x-forwarded-proto", "https"),
        ],
    );
    admin.send(&set(&first)).unwrap();
    assert_eq!(result_of(&mut admin), (true, None));
}

#[test]
fn a_bad_url_is_refused() {
    let first = mock();
    let hub = start(&first, false);
    let mut admin = admin_with(&hub, &[]);
    admin
        .send(&ClientMsg::SetHaCredentials {
            url: "http://ha.local".into(),
            token: Secret("t".into()),
        })
        .unwrap();
    assert_eq!(result_of(&mut admin), (false, Some("invalid-url".into())));
}
