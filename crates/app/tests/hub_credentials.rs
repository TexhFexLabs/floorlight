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

fn login_state(c: &mut MockHubClient) -> floorlight_protocol::HaLoginState {
    match c
        .recv_until(|m| matches!(m, ServerMsg::HaLoginState(_)))
        .unwrap()
    {
        ServerMsg::HaLoginState(s) => s,
        _ => unreachable!(),
    }
}

fn mock_with_user(mfa: Option<&str>, ttl: u64) -> MockHaHandle {
    floorlight_testkit::MockHa::start(floorlight_testkit::Scenario {
        users: vec![floorlight_testkit::MockUser {
            username: "felix".into(),
            password: "pw-placeholder".into(),
            mfa_code: mfa.map(Into::into),
        }],
        access_ttl_s: ttl,
        ..floorlight_testkit::Scenario::default()
    })
}

fn login(target: &MockHaHandle, password: &str) -> ClientMsg {
    ClientMsg::HaLogin {
        url: target.url.clone().into(),
        username: "felix".into(),
        password: Secret(password.into()),
    }
}

fn wait_for(what: &str, mut ok: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !ok() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Phase 6 plan, Task 6.2.1: username/password through the hub; tokens 0600; HA
/// reconnects with the issued access token.
#[test]
fn login_success_connects() {
    use floorlight_protocol::HaLoginState;
    let first = mock();
    let ha = mock_with_user(None, 1800);
    let hub = start(&first, false);
    let mut admin = admin_with(&hub, &[]);
    admin.send(&login(&ha, "pw-placeholder")).unwrap();
    assert_eq!(login_state(&mut admin), HaLoginState::Done);
    let creds = load_credentials(&hub.dir.join("credentials.toml")).unwrap();
    assert!(creds.ha_refresh.is_some());
    assert_eq!(
        ha.issued_access_tokens(),
        [creds.ha_token.expose().to_owned()]
    );
    wait_for("the reconnect", || ha.connection_count() >= 1);
}

#[test]
fn login_with_mfa_through_the_hub() {
    use floorlight_protocol::HaLoginState;
    let first = mock();
    let ha = mock_with_user(Some("123456"), 1800);
    let hub = start(&first, false);
    let mut admin = admin_with(&hub, &[]);
    admin.send(&login(&ha, "pw-placeholder")).unwrap();
    assert!(matches!(
        login_state(&mut admin),
        HaLoginState::NeedMfa { .. }
    ));
    admin
        .send(&ClientMsg::HaLoginMfa {
            code: Secret("123456".into()),
        })
        .unwrap();
    assert_eq!(login_state(&mut admin), HaLoginState::Done);
}

#[test]
fn wrong_password_writes_nothing() {
    use floorlight_protocol::HaLoginState;
    let first = mock();
    let ha = mock_with_user(None, 1800);
    let hub = start(&first, false);
    let mut admin = admin_with(&hub, &[]);
    admin.send(&login(&ha, "wrong")).unwrap();
    assert_eq!(
        login_state(&mut admin),
        HaLoginState::Failed {
            code: "invalid-auth".into()
        }
    );
    assert!(!hub.dir.join("credentials.toml").exists());
}

#[test]
fn proxied_plain_http_cannot_log_in() {
    use floorlight_protocol::HaLoginState;
    let first = mock();
    let ha = mock_with_user(None, 1800);
    let hub = start(&first, false);
    let mut admin = admin_with(&hub, &[("x-forwarded-for", "192.168.1.20")]);
    admin.send(&login(&ha, "pw-placeholder")).unwrap();
    assert_eq!(
        login_state(&mut admin),
        HaLoginState::Failed {
            code: "insecure-transport".into()
        }
    );
    assert!(ha.token_requests().is_empty());
}

/// Short-lived access tokens are renewed in the background; a revoked refresh token
/// tells every session to sign in again and is not retried.
#[test]
fn expired_access_is_refreshed_and_revocation_reported() {
    use floorlight_protocol::HaLoginState;
    let first = mock();
    let ha = mock_with_user(None, 2);
    let hub = start(&first, false);
    let mut admin = admin_with(&hub, &[]);
    admin.send(&login(&ha, "pw-placeholder")).unwrap();
    assert_eq!(login_state(&mut admin), HaLoginState::Done);
    wait_for("a refresh", || {
        ha.token_requests().iter().any(|g| g == "refresh_token")
    });
    let creds = load_credentials(&hub.dir.join("credentials.toml")).unwrap();
    wait_for("the stored renewed token", || {
        load_credentials(&hub.dir.join("credentials.toml")).is_ok_and(|c| {
            ha.issued_access_tokens().last().map(String::as_str) == Some(c.ha_token.expose())
        })
    });
    let _ = creds;
    ha.revoke_refresh_tokens();
    assert_eq!(
        login_state(&mut admin),
        HaLoginState::Failed {
            code: "expired".into()
        }
    );
    let n = ha.token_requests().len();
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(ha.token_requests().len(), n, "no retry after a revocation");
    // review I6: a client that connects later sees the auth-failed banner state
    let mut late = admin_with(&hub, &[]);
    late.recv_until(|m| {
        matches!(
            m,
            ServerMsg::ConnectionState(floorlight_protocol::ConnectionState::AuthFailed)
        )
    })
    .expect("the late client hears AuthFailed");
}

/// Phase 6 review I3: an applied bundle's hub settings and credentials are in use at
/// once, so a later settings save or token refresh cannot write the old ones back.
#[test]
fn applied_bundle_settings_and_credentials_take_effect() {
    let first = mock();
    let second = mock();
    let hub = start(&first, false);
    // a setup that points to the second HA
    let src = std::env::temp_dir().join(format!("fl-bundle-i3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&src);
    std::fs::create_dir_all(src.join("houses")).unwrap();
    let mut cfg = HubConfig::load(&hub.dir.join("hub.toml")).unwrap();
    cfg.ha_url = Some(second.url.clone());
    cfg.save(&src.join("hub.toml")).unwrap();
    floorlight_app::credentials::save_ha_token(&src.join("credentials.toml"), second.token())
        .unwrap();
    let to = floorlight_app::import::ImportTargets {
        houses_dir: &src.join("houses"),
        config_dir: &src,
        hub_dir: &src.join("hub"),
        credentials: &src.join("credentials.toml"),
        hub_toml: &src.join("hub.toml"),
    };
    let bytes = floorlight_app::bundle::export(&to, true, 0).unwrap();

    let mut admin = admin_with(&hub, &[]);
    admin
        .send(&ClientMsg::ImportBundle {
            bytes,
            with_secrets: true,
            apply: true,
        })
        .unwrap();
    match admin
        .recv_until(|m| matches!(m, ServerMsg::BundleApplied { .. }))
        .unwrap()
    {
        ServerMsg::BundleApplied { ok, notes } => assert!(ok, "{notes:?}"),
        _ => unreachable!(),
    }
    wait_for("the core connects to the imported HA", || {
        second.connection_count() >= 1
    });
    // a settings save afterwards keeps the imported HA URL
    admin.send(&ClientMsg::GetHubSettings).unwrap();
    let s = settings_of(&mut admin);
    admin.send(&ClientMsg::SetHubSettings(s)).unwrap();
    settings_of(&mut admin);
    let saved = HubConfig::load(&hub.dir.join("hub.toml")).unwrap();
    assert_eq!(saved.ha_url.as_deref(), Some(second.url.as_str()));
    assert_eq!(
        load_credentials(&hub.dir.join("credentials.toml"))
            .unwrap()
            .ha_token
            .expose(),
        second.token()
    );
}

/// Phase 6 review I2: an MFA step abandoned by closing the tab does not block later
/// logins, only the starting session may continue it, and a wrong code can be retried.
#[test]
fn abandoned_mfa_frees_the_login_and_wrong_codes_retry() {
    use floorlight_protocol::HaLoginState;
    let first = mock();
    let ha = mock_with_user(Some("123456"), 1800);
    let hub = start(&first, false);
    {
        let mut gone = admin_with(&hub, &[]);
        gone.send(&login(&ha, "pw-placeholder")).unwrap();
        assert!(matches!(
            login_state(&mut gone),
            HaLoginState::NeedMfa { .. }
        ));
        // the tab closes at the code prompt
    }
    let mut admin = admin_with(&hub, &[]);
    let mut other = admin_with(&hub, &[]);
    let mut state = HaLoginState::Done;
    wait_for("the closed session's login to end", || {
        admin.send(&login(&ha, "pw-placeholder")).unwrap();
        state = login_state(&mut admin);
        !matches!(&state, HaLoginState::Failed { code } if &**code == "busy")
    });
    assert!(matches!(state, HaLoginState::NeedMfa { .. }), "{state:?}");
    // another admin cannot answer this login's code prompt
    other
        .send(&ClientMsg::HaLoginMfa {
            code: Secret("123456".into()),
        })
        .unwrap();
    assert_eq!(
        login_state(&mut other),
        HaLoginState::Failed {
            code: "no-login".into()
        }
    );
    // a wrong code, then the right one
    admin
        .send(&ClientMsg::HaLoginMfa {
            code: Secret("000000".into()),
        })
        .unwrap();
    assert_eq!(
        login_state(&mut admin),
        HaLoginState::Failed {
            code: "invalid-code".into()
        }
    );
    assert!(matches!(
        login_state(&mut admin),
        HaLoginState::NeedMfa { .. }
    ));
    admin
        .send(&ClientMsg::HaLoginMfa {
            code: Secret("123456".into()),
        })
        .unwrap();
    assert_eq!(login_state(&mut admin), HaLoginState::Done);
}
