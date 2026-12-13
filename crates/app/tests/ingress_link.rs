//! A native client outside the LAN reaches the add-on's hub through Home Assistant's
//! ingress (ADR 0072): HA login → refresh token → ingress session → hub WebSocket behind
//! the (mock) Supervisor proxy, where the HA user decides the role.

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use floorlight_app::hub_client::{HubLink, HubTarget, IngressRoute, LinkConfig, Liveness, Route};
use floorlight_app::io_thread::IoWake;
use floorlight_core::{ClientEnd, IN_PROC_CAPACITY, Replica, in_proc_pair};
use floorlight_link::ha_auth::{self, LoginProgress};
use floorlight_protocol::{ClientMsg, ConnectionState, PROTOCOL_VERSION, Role, ServerMsg};
use floorlight_testkit::{MockEntity, MockHa, MockHaHandle, MockIngress, MockUser, Scenario};
use support::{NoWake, TestHub};

fn ha() -> MockHaHandle {
    MockHa::start(Scenario {
        entities: vec![MockEntity::new("light.demo", "off")],
        users: vec![MockUser {
            username: "felix".into(),
            password: "pw-placeholder".into(),
            mfa_code: None,
        }],
        auth_list: vec![("u1".into(), true), ("u2".into(), false)],
        ..Scenario::default()
    })
}

/// The add-on hub behind the mock's ingress proxy, logged in as HA user `user`.
fn addon(mock: &MockHaHandle, user: &str) -> TestHub {
    let (hub, ingress) = support::start_addon(mock, &[]);
    mock.enable_ingress(MockIngress {
        slug: "5f3c2b1a_floorlight".into(),
        token: "tok-AbC_1".into(),
        upstream: ingress,
        user_id: user.into(),
        user_name: "Felix".into(),
    });
    hub
}

fn refresh_token(mock: &MockHaHandle) -> String {
    let a = ha_auth::agent(None);
    let LoginProgress::Done(t) =
        ha_auth::login(&a, &mock.http_base(), "felix", "pw-placeholder").unwrap()
    else {
        panic!("no MFA expected");
    };
    t.refresh.unwrap().expose().to_owned()
}

fn route(mock: &MockHaHandle, refresh: &str) -> Route {
    Route::Ingress(IngressRoute {
        ha_url: mock.http_base(),
        refresh_token: refresh.into(),
        slug: None,
        ca_pem: None,
        device: [7; 16],
        agent: "Test iPhone".into(),
    })
}

fn link(routes: Vec<Route>) -> (HubLink, ClientEnd) {
    link_with(routes, Liveness::default())
}

fn link_with(routes: Vec<Route>, liveness: Liveness) -> (HubLink, ClientEnd) {
    let wake = IoWake::new();
    let (server, client) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
    let l = HubLink::spawn_routes(routes, server, wake, liveness).unwrap();
    client
        .send(ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        })
        .unwrap();
    (l, client)
}

fn pump(c: &ClientEnd, rep: &mut Replica, mut pred: impl FnMut(&ServerMsg) -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        match c.try_recv() {
            Some(m) => {
                rep.apply(&m, 0);
                if pred(&m) {
                    return true;
                }
            }
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    false
}

/// Waits until the hub knows the HA user list (it maps the role on connect).
fn welcome_role(mock: &MockHaHandle, user: &str) -> Option<Role> {
    let hub = addon(mock, user);
    let refresh = refresh_token(mock);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let (_l, c) = link(vec![route(mock, &refresh)]);
        let mut rep = Replica::new();
        let mut role = None;
        pump(&c, &mut rep, |m| match m {
            ServerMsg::Welcome { role: r, .. } => {
                role = Some(*r);
                true
            }
            _ => false,
        });
        if role == Some(Role::Admin) || Instant::now() > deadline || user != "u1" {
            drop(hub);
            return role;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn an_ha_admin_gets_the_hub_through_ingress() {
    let mock = ha();
    assert_eq!(welcome_role(&mock, "u1"), Some(Role::Admin));
}

#[test]
fn a_plain_ha_user_is_a_controller_and_gets_states() {
    let mock = ha();
    let _hub = addon(&mock, "u2");
    let (_l, c) = link(vec![route(&mock, &refresh_token(&mock))]);
    let mut rep = Replica::new();
    let mut role = None;
    assert!(pump(&c, &mut rep, |m| {
        if let ServerMsg::Welcome { role: r, .. } = m {
            role = Some(*r);
        }
        matches!(m, ServerMsg::Snapshot { .. })
    }));
    assert_eq!(role, Some(Role::Controller));
    assert!(rep.entities().count() > 0);
}

#[test]
fn an_unreachable_lan_route_falls_back_to_ingress() {
    let mock = ha();
    let _hub = addon(&mock, "u2");
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    let direct = Route::Direct(LinkConfig {
        target: HubTarget {
            host: "127.0.0.1".into(),
            port,
        },
        token: "t".into(),
        fingerprint: [0; 32],
    });
    let (_l, c) = link(vec![direct, route(&mock, &refresh_token(&mock))]);
    let mut rep = Replica::new();
    assert!(pump(&c, &mut rep, |m| matches!(
        m,
        ServerMsg::Snapshot { .. }
    )));
}

#[test]
fn an_expired_session_is_replaced_on_reconnect() {
    let mock = ha();
    let _hub = addon(&mock, "u2");
    let (l, c) = link(vec![route(&mock, &refresh_token(&mock))]);
    let mut rep = Replica::new();
    assert!(pump(&c, &mut rep, |m| matches!(
        m,
        ServerMsg::Snapshot { .. }
    )));
    mock.expire_ingress_sessions();
    l.reconnect_now();
    assert!(
        pump(&c, &mut rep, |m| matches!(m, ServerMsg::Snapshot { .. })),
        "a new session after the proxy refused the old one"
    );
}

/// Plan T3 / review I6: the link confirms its ingress session while connected, and a
/// session HA forgot makes it reconnect with a new one.
#[test]
fn the_ingress_session_is_kept_alive_and_a_lost_one_is_replaced() {
    let mock = ha();
    let _hub = addon(&mock, "u2");
    let (_l, c) = link_with(
        vec![route(&mock, &refresh_token(&mock))],
        Liveness {
            session_keep: Duration::from_millis(150),
            ..Liveness::default()
        },
    );
    let mut rep = Replica::new();
    assert!(pump(&c, &mut rep, |m| matches!(
        m,
        ServerMsg::Snapshot { .. }
    )));
    let deadline = Instant::now() + Duration::from_secs(10);
    while mock.ingress_validations() < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        mock.ingress_validations() >= 2,
        "validate_session runs while connected"
    );
    // a healthy session stays: no reconnect between keep-alives
    assert!(
        !pump_for(&c, &mut rep, Duration::from_millis(500), |m| matches!(
            m,
            ServerMsg::Snapshot { .. }
        )),
        "a confirmed session is not dropped"
    );
    mock.expire_ingress_sessions();
    assert!(
        pump(&c, &mut rep, |m| matches!(m, ServerMsg::Snapshot { .. })),
        "HA forgot the session: the link reconnects with a new one"
    );
}

/// [`pump`] for at most `d`.
fn pump_for(
    c: &ClientEnd,
    rep: &mut Replica,
    d: Duration,
    mut pred: impl FnMut(&ServerMsg) -> bool,
) -> bool {
    let deadline = Instant::now() + d;
    while Instant::now() < deadline {
        match c.try_recv() {
            Some(m) => {
                rep.apply(&m, 0);
                if pred(&m) {
                    return true;
                }
            }
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    false
}

#[test]
fn a_revoked_ha_login_stops_retrying() {
    let mock = ha();
    let _hub = addon(&mock, "u2");
    let refresh = refresh_token(&mock);
    mock.revoke_refresh_tokens();
    let (_l, c) = link(vec![route(&mock, &refresh)]);
    let mut rep = Replica::new();
    assert!(pump(&c, &mut rep, |m| matches!(
        m,
        ServerMsg::ConnectionState(ConnectionState::AuthFailed)
    )));
}

/// Owner decision E9 (2026-12-13): a LAN route that takes the connection but never answers
/// (the phone is away, an address on another network swallows the packets) gives way to the
/// ingress route after the short direct timeout, not after the full connect timeout.
#[test]
fn a_silent_lan_route_gives_way_to_ingress_quickly() {
    let mock = ha();
    let _hub = addon(&mock, "u2");
    let refresh = refresh_token(&mock);
    // accepts TCP (the backlog) but never speaks TLS
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = silent.local_addr().unwrap().port();
    let direct = Route::Direct(LinkConfig {
        target: HubTarget {
            host: "127.0.0.1".into(),
            port,
        },
        token: "t".into(),
        fingerprint: [0; 32],
    });
    let started = Instant::now();
    let (_l, c) = link(vec![direct, route(&mock, &refresh)]);
    let mut rep = Replica::new();
    assert!(pump(&c, &mut rep, |m| matches!(
        m,
        ServerMsg::Snapshot { .. }
    )));
    let took = started.elapsed();
    assert!(
        took < Duration::from_secs(8),
        "fell back after {took:?} (the full connect timeout is 10 s)"
    );
    drop(silent);
}

/// Owner decision E9: after a reconnect request (the app back from the background) the
/// link tries the LAN route first, even when the last session went through ingress.
#[test]
fn coming_back_tries_the_lan_route_first() {
    let mock = ha();
    let hub = addon(&mock, "u2");
    let refresh = refresh_token(&mock);
    let (host, port) = hub.addr.rsplit_once(':').unwrap();
    let direct = Route::Direct(LinkConfig {
        target: HubTarget {
            host: host.into(),
            port: port.parse().unwrap(),
        },
        token: hub.viewer.token.to_string(),
        fingerprint: hub.fingerprint,
    });
    // ingress first in the list, so the first session uses it (u2: a controller)
    let (l, c) = link(vec![route(&mock, &refresh), direct]);
    let mut rep = Replica::new();
    let mut role = None;
    assert!(pump(&c, &mut rep, |m| {
        if let ServerMsg::Welcome { role: r, .. } = m {
            role = Some(*r);
        }
        matches!(m, ServerMsg::Snapshot { .. })
    }));
    assert_eq!(role, Some(Role::Controller), "through ingress");
    l.reconnect_now();
    let mut role = None;
    assert!(pump(&c, &mut rep, |m| {
        if let ServerMsg::Welcome { role: r, .. } = m {
            role = Some(*r);
        }
        role.is_some() && matches!(m, ServerMsg::Snapshot { .. })
    }));
    assert_eq!(role, Some(Role::Viewer), "back on the LAN route");
}
