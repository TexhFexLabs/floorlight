//! The HA login flow against the mock (phase 6 plan, Task 6.2.1).

use floorlight_app::ha_auth::{self, LoginProgress};
use floorlight_ha::login::LoginError;
use floorlight_testkit::{MockHa, MockUser, Scenario};

fn mock(users: Vec<MockUser>) -> floorlight_testkit::MockHaHandle {
    MockHa::start(Scenario {
        users,
        ..Scenario::default()
    })
}

fn user(mfa: Option<&str>) -> MockUser {
    MockUser {
        username: "felix".into(),
        password: "pw-placeholder".into(),
        mfa_code: mfa.map(Into::into),
    }
}

#[test]
fn login_success_gives_tokens() {
    let m = mock(vec![user(None)]);
    let a = ha_auth::agent(None);
    let LoginProgress::Done(t) =
        ha_auth::login(&a, &m.http_base(), "felix", "pw-placeholder").unwrap()
    else {
        panic!("no MFA expected");
    };
    assert!(t.refresh.is_some());
    assert_eq!(t.expires_in_s, 1800);
    assert_eq!(m.issued_access_tokens(), [t.access.expose().to_owned()]);
    assert_eq!(m.token_requests(), ["authorization_code"]);
}

#[test]
fn login_with_mfa() {
    let m = mock(vec![user(Some("123456"))]);
    let a = ha_auth::agent(None);
    let LoginProgress::NeedMfa { session, module } =
        ha_auth::login(&a, &m.http_base(), "felix", "pw-placeholder").unwrap()
    else {
        panic!("MFA expected");
    };
    assert_eq!(module, "Authenticator app");
    assert!(matches!(
        ha_auth::mfa(&a, session, "123456").unwrap(),
        LoginProgress::Done(_)
    ));
}

#[test]
fn wrong_mfa_code_is_reported() {
    let m = mock(vec![user(Some("123456"))]);
    let a = ha_auth::agent(None);
    let Ok(LoginProgress::NeedMfa { session, .. }) =
        ha_auth::login(&a, &m.http_base(), "felix", "pw-placeholder")
    else {
        panic!("MFA expected");
    };
    assert_eq!(
        ha_auth::mfa(&a, session, "000000").err(),
        Some(LoginError::InvalidCode)
    );
}

#[test]
fn wrong_password_reports_invalid_auth() {
    let m = mock(vec![user(None)]);
    let a = ha_auth::agent(None);
    assert_eq!(
        ha_auth::login(&a, &m.http_base(), "felix", "nope").err(),
        Some(LoginError::InvalidAuth)
    );
    assert!(m.token_requests().is_empty());
}

#[test]
fn refresh_gives_a_new_access_token_until_revoked() {
    let m = mock(vec![user(None)]);
    let a = ha_auth::agent(None);
    let Ok(LoginProgress::Done(t)) = ha_auth::login(&a, &m.http_base(), "felix", "pw-placeholder")
    else {
        panic!()
    };
    let r = t.refresh.unwrap();
    let t2 = ha_auth::refresh(&a, &m.http_base(), &r).unwrap();
    assert_ne!(t2.access.expose(), t.access.expose());
    m.revoke_refresh_tokens();
    assert_eq!(
        ha_auth::refresh(&a, &m.http_base(), &r).err(),
        Some(LoginError::InvalidAuth)
    );
}

#[test]
fn unreachable_ha_is_a_network_error() {
    let a = ha_auth::agent(None);
    assert!(matches!(
        ha_auth::login(&a, "http://127.0.0.1:9", "u", "p"),
        Err(LoginError::Network(_))
    ));
}
