//! The client role against a real hub on loopback TLS (P3.2.1).

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use floorlight_app::credentials::{HubCredentials, load_hub, save_hub};
use floorlight_app::hub_client::{self, HubLink, HubTarget, LinkConfig, LinkFailure, Route};
use floorlight_app::io_thread::IoWake;
use floorlight_core::{ClientEnd, IN_PROC_CAPACITY, Replica, in_proc_pair};
use floorlight_protocol::{
    ClientMsg, ConnectionState, EntityRef, PROTOCOL_VERSION, Role, ServerMsg, SourceId,
};
use floorlight_testkit::MockHubClient;
use support::{NoWake, TestHub, mock, start};

fn target(hub: &TestHub) -> HubTarget {
    let (host, port) = hub.addr.rsplit_once(':').unwrap();
    HubTarget {
        host: host.into(),
        port: port.parse().unwrap(),
    }
}

/// A client-role UI end connected through a [`HubLink`].
fn link(hub: &TestHub, token: &str) -> (HubLink, ClientEnd) {
    let wake = IoWake::new();
    let (server, client) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
    let l = HubLink::spawn(
        LinkConfig {
            target: target(hub),
            token: token.into(),
            fingerprint: hub.fingerprint,
        },
        server,
        wake,
    )
    .unwrap();
    client
        .send(ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        })
        .unwrap();
    (l, client)
}

/// Feeds `rep` until `pred` holds or 5 s pass.
fn pump(
    c: &ClientEnd,
    rep: &mut Replica,
    mut pred: impl FnMut(&ServerMsg, &Replica) -> bool,
) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        match c.try_recv() {
            Some(m) => {
                rep.apply(&m, 0);
                if pred(&m, rep) {
                    return true;
                }
            }
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    false
}

fn demo_state(rep: &Replica) -> Option<String> {
    rep.view(&EntityRef::new(SourceId(0), "light.demo"))
        .map(|v| v.state.to_string())
}

#[test]
fn client_replica_matches_standalone() {
    let mock = mock();
    let hub = start(&mock, true);
    let local = hub.local.as_ref().unwrap();
    local
        .send(ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        })
        .unwrap();
    let (_l, remote) = link(&hub, &hub.admin.token);
    let mut a = Replica::new();
    let mut b = Replica::new();
    let snap = |m: &ServerMsg, _: &Replica| matches!(m, ServerMsg::Snapshot { .. });
    assert!(pump(local, &mut a, snap));
    assert!(pump(&remote, &mut b, snap));
    mock.set_state("light.demo", "on");
    let on = |_: &ServerMsg, r: &Replica| demo_state(r).as_deref() == Some("on");
    assert!(pump(local, &mut a, on), "standalone lane");
    assert!(pump(&remote, &mut b, on), "client role");
    assert_eq!(demo_state(&a), demo_state(&b));
    assert_eq!(a.connection(), b.connection());
    assert_eq!(b.role(), Some(Role::Admin));
    assert_eq!(a.house(), b.house(), "the same house document");
}

#[test]
fn hub_loss_backs_off_and_greys_out() {
    let mock = mock();
    let mut hub = start(&mock, false);
    let (_l, c) = link(&hub, &hub.controller.token);
    let mut rep = Replica::new();
    assert!(pump(&c, &mut rep, |m, _| matches!(
        m,
        ServerMsg::Snapshot { .. }
    )));
    assert_eq!(rep.connection(), ConnectionState::Connected);
    hub.stop();
    assert!(pump(&c, &mut rep, |m, _| matches!(
        m,
        ServerMsg::ConnectionState(ConnectionState::Reconnecting { attempt: 1, .. })
    )));
    assert_ne!(
        rep.connection(),
        ConnectionState::Connected,
        "the UI greys out"
    );
    hub.restart();
    assert!(pump(&c, &mut rep, |m, r| matches!(
        m,
        ServerMsg::Snapshot { .. }
    ) && r.connection()
        == ConnectionState::Connected));
}

#[test]
fn a_revoked_device_stops_retrying() {
    let mock = mock();
    let hub = start(&mock, false);
    let mut admin = hub.client(&hub.admin.token);
    admin
        .send(&ClientMsg::RevokeDevice {
            id: hub.viewer.device,
        })
        .unwrap();
    admin
        .recv_until(|m| matches!(m, ServerMsg::Devices(_)))
        .unwrap();
    let (l, c) = link(&hub, &hub.viewer.token);
    let mut rep = Replica::new();
    assert!(pump(&c, &mut rep, |m, _| matches!(
        m,
        ServerMsg::ConnectionState(ConnectionState::AuthFailed)
    )));
    // the app learns why (review phase-13 I3) and can hand the link new credentials
    assert_eq!(l.failure(), Some(LinkFailure::Refused));
    l.replace_routes(vec![Route::Direct(LinkConfig {
        target: target(&hub),
        token: hub.controller.token.to_string(),
        fingerprint: hub.fingerprint,
    })]);
    assert!(
        pump(&c, &mut rep, |m, _| matches!(m, ServerMsg::Snapshot { .. })),
        "the link connects again with the new credentials"
    );
    assert_eq!(l.failure(), None);
}

/// Review M6: a hub that presents another certificate (re-generated, or a renewed
/// `tls_cert`) is a final error that says to pair again, not an endless retry.
#[test]
fn a_changed_hub_certificate_stops_retrying() {
    let mock = mock();
    let hub = start(&mock, false);
    let wake = IoWake::new();
    let (server, c) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
    let mut pinned = hub.fingerprint;
    pinned[0] ^= 1;
    let l = HubLink::spawn(
        LinkConfig {
            target: target(&hub),
            token: hub.viewer.token.to_string(),
            fingerprint: pinned,
        },
        server,
        wake,
    )
    .unwrap();
    let mut rep = Replica::new();
    assert!(pump(&c, &mut rep, |m, _| matches!(
        m,
        ServerMsg::ConnectionState(ConnectionState::CertificateChanged)
    )));
    assert_eq!(l.failure(), Some(LinkFailure::CertificateChanged));
    let retried = pump(&c, &mut rep, |m, _| {
        matches!(
            m,
            ServerMsg::ConnectionState(ConnectionState::Reconnecting { .. })
        )
    });
    assert!(!retried, "no retry after a certificate change");
}

/// A stub hub that answers every `Hello` with a version error.
#[test]
fn major_mismatch_is_a_clear_error() {
    use floorlight_hub::fanout::{Outlet, SessionId};
    use floorlight_hub::server::{self, HubCert, HubEvent, ServerConfig};
    let dir = std::env::temp_dir().join(format!("fl-stubhub-{}", std::process::id()));
    let cert = HubCert::load_or_create(&dir).unwrap();
    let fingerprint = cert.fingerprint();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let opens = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let opens2 = opens.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let (handle, mut rx) = server::channel();
            tokio::spawn(server::serve(
                ServerConfig {
                    listener,
                    cli_secret: String::new(),
                    tls: Some(cert),
                    web: Default::default(),
                },
                handle,
            ));
            let mut outlets = Vec::new();
            while let Some(ev) = rx.recv().await {
                match ev {
                    HubEvent::Auth { reply, .. } => {
                        let _ = reply.send(Some((floorlight_protocol::DeviceId(1), Role::Admin)));
                    }
                    HubEvent::Open { outlet, reply, .. } => {
                        opens2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        let _ = reply.send(SessionId(outlets.len() as u32 + 1));
                        outlets.push(outlet);
                    }
                    HubEvent::Msg {
                        session,
                        msg: ClientMsg::Hello { .. },
                    } => {
                        let o = &mut outlets[session.0 as usize - 1];
                        let _ = o.try_send(ServerMsg::Hello {
                            // a newer hub than this app
                            version: PROTOCOL_VERSION + 1,
                            error: Some("this hub speaks a newer protocol".into()),
                        });
                    }
                    _ => {}
                }
            }
        });
    });
    let wake = IoWake::new();
    let (server, c) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
    let _l = HubLink::spawn(
        LinkConfig {
            target: HubTarget {
                host: "127.0.0.1".into(),
                port,
            },
            token: "t".into(),
            fingerprint,
        },
        server,
        wake,
    )
    .unwrap();
    let mut rep = Replica::new();
    let mut text = None;
    assert!(pump(&c, &mut rep, |m, _| {
        if let ServerMsg::Hello { error: Some(e), .. } = m {
            text = Some(e.to_string());
        }
        matches!(m, ServerMsg::ConnectionState(ConnectionState::Disconnected))
    }));
    assert_eq!(text.as_deref(), Some("this hub speaks a newer protocol"));
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(
        opens.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "no retry loop after a version error"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pairing_stores_token_and_pin() {
    let mock = mock();
    let hub = start(&mock, false);
    let mut admin: MockHubClient = hub.client(&hub.admin.token);
    admin
        .send(&ClientMsg::IssueCode {
            role: Role::Controller,
        })
        .unwrap();
    let ServerMsg::PairCode {
        code, fingerprint, ..
    } = admin
        .recv_until(|m| matches!(m, ServerMsg::PairCode { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    let t = target(&hub);
    // the fingerprint the user compares with the hub's line
    let seen = hub_client::probe_fingerprint(&t).unwrap();
    assert_eq!(Some(seen), fingerprint);
    assert_eq!(seen, hub.fingerprint);
    // a wrong pin cannot pair
    assert!(hub_client::pair(&t, [7; 32], &code, "Mac").is_err());
    let res = hub_client::pair(&t, seen, &code, "Mac").unwrap();
    assert_eq!(res.role, Role::Controller);
    let creds = hub.dir.join("client-credentials.toml");
    save_hub(
        &creds,
        &HubCredentials {
            address: t.address(),
            token: res.token.to_string(),
            fingerprint: seen,
        },
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&creds).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    // a second start connects without pairing
    let stored = load_hub(&creds, &t.address()).unwrap().expect("stored");
    let (_l, c) = link(&hub, &stored.token);
    let mut rep = Replica::new();
    assert!(pump(&c, &mut rep, |m, _| matches!(
        m,
        ServerMsg::Snapshot { .. }
    )));
    assert_eq!(rep.role(), Some(Role::Controller));
}

/// `floorlight pair` without a window: the fingerprint must match before anything is sent.
#[test]
fn headless_pairing_checks_the_fingerprint() {
    let mock = mock();
    let hub = start(&mock, false);
    let mut admin = hub.client(&hub.admin.token);
    admin
        .send(&ClientMsg::IssueCode {
            role: Role::Controller,
        })
        .unwrap();
    let ServerMsg::PairCode { code, .. } = admin
        .recv_until(|m| matches!(m, ServerMsg::PairCode { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    let t = target(&hub);
    let creds = hub.dir.join("headless-credentials.toml");
    let wrong = hub_client::pair_headless(&t, &code, "kiosk", Some([1; 32]), |_| true, &creds);
    assert!(wrong.unwrap_err().contains("does not match"));
    assert!(!creds.exists(), "nothing stored after a mismatch");
    let declined = hub_client::pair_headless(&t, &code, "kiosk", None, |_| false, &creds);
    assert!(declined.is_err());
    let mut shown = String::new();
    let role = hub_client::pair_headless(
        &t,
        &code,
        "kiosk",
        None,
        |fp| {
            shown = fp.to_string();
            true
        },
        &creds,
    )
    .unwrap();
    assert_eq!(role, Role::Controller);
    assert_eq!(
        shown,
        floorlight_hub::pairing::format_fingerprint(&hub.fingerprint)
    );
    let stored = load_hub(&creds, &t.address()).unwrap().unwrap();
    assert_eq!(stored.fingerprint, hub.fingerprint);
    // the same, with the fingerprint given up front
    let mut admin2 = hub.client(&hub.admin.token);
    admin2
        .send(&ClientMsg::IssueCode { role: Role::Viewer })
        .unwrap();
    let ServerMsg::PairCode { code, .. } = admin2
        .recv_until(|m| matches!(m, ServerMsg::PairCode { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    let parsed = floorlight_hub::pairing::parse_fingerprint(&shown).unwrap();
    assert_eq!(
        hub_client::pair_headless(&t, &code, "kiosk", Some(parsed), |_| false, &creds),
        Ok(Role::Viewer)
    );
}

/// A pulled cable: the hub's TCP connection stays open but nothing arrives any more. The
/// link must notice on its own (ADR 0010: same banner as losing HA).
#[test]
fn a_silent_hub_is_detected_and_reconnected() {
    use floorlight_app::hub_client::Liveness;
    use floorlight_hub::server::HubCert;
    let dir = std::env::temp_dir().join(format!("fl-silenthub-{}", std::process::id()));
    let cert = HubCert::load_or_create(&dir).unwrap();
    let fingerprint = cert.fingerprint();
    let config = cert.server_config().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let accepted = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let seen = accepted.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            listener.set_nonblocking(true).unwrap();
            let l = tokio::net::TcpListener::from_std(listener).unwrap();
            let acceptor = tokio_rustls::TlsAcceptor::from(config);
            let mut held = Vec::new();
            loop {
                let (tcp, _) = l.accept().await.unwrap();
                let tls = acceptor.accept(tcp).await.unwrap();
                let ws = tokio_tungstenite::accept_async(tls).await.unwrap();
                seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                // never read, never write: like a hub behind a pulled cable
                held.push(ws);
            }
        });
    });
    let wake = IoWake::new();
    let (server, c) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
    let _l = HubLink::spawn_with(
        LinkConfig {
            target: HubTarget {
                host: "127.0.0.1".into(),
                port,
            },
            token: "t".into(),
            fingerprint,
        },
        server,
        wake,
        Liveness {
            ping_every: Duration::from_millis(100),
            timeout: Duration::from_millis(400),
            ..Liveness::default()
        },
    )
    .unwrap();
    let mut rep = Replica::new();
    assert!(pump(&c, &mut rep, |m, _| matches!(
        m,
        ServerMsg::ConnectionState(ConnectionState::Reconnecting { attempt: 1, .. })
    )));
    let deadline = Instant::now() + Duration::from_secs(5);
    while accepted.load(std::sync::atomic::Ordering::SeqCst) < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        accepted.load(std::sync::atomic::Ordering::SeqCst) >= 2,
        "the link reconnected after the silence"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The real hub answers the pings: an idle but healthy link stays connected.
#[test]
fn an_idle_hub_stays_connected() {
    use floorlight_app::hub_client::Liveness;
    let mock = mock();
    let hub = start(&mock, false);
    let wake = IoWake::new();
    let (server, c) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
    let _l = HubLink::spawn_with(
        LinkConfig {
            target: target(&hub),
            token: hub.viewer.token.to_string(),
            fingerprint: hub.fingerprint,
        },
        server,
        wake,
        Liveness {
            ping_every: Duration::from_millis(100),
            timeout: Duration::from_millis(400),
            ..Liveness::default()
        },
    )
    .unwrap();
    let mut rep = Replica::new();
    assert!(pump(&c, &mut rep, |m, _| matches!(
        m,
        ServerMsg::Snapshot { .. }
    )));
    // well past the timeout without any hub traffic but the pongs
    let reconnected = pump(&c, &mut rep, |m, _| {
        matches!(
            m,
            ServerMsg::ConnectionState(ConnectionState::Reconnecting { .. })
        )
    });
    assert!(!reconnected, "pongs keep a healthy link alive");
}

/// Review M2: when the UI queue overflows, the link drops the session instead of losing
/// hub messages, so the reconnect brings a fresh `Welcome`, house and snapshot.
#[test]
fn a_full_ui_queue_reconnects_instead_of_dropping() {
    let mock = mock();
    let hub = start(&mock, false);
    let wake = IoWake::new();
    // `HubLink(Connecting)`, `Connecting`, `HubLink(Connected)` (P6.1.1), then the hub's
    // burst (`Hello`, `Welcome`, `HubInfo`, house, state, snapshot) overflows six slots
    let (server, c) = in_proc_pair(wake.clone(), Arc::new(NoWake), 6);
    let _l = HubLink::spawn(
        LinkConfig {
            target: target(&hub),
            token: hub.viewer.token.to_string(),
            fingerprint: hub.fingerprint,
        },
        server,
        wake,
    )
    .unwrap();
    // the UI is busy and reads nothing for a while
    std::thread::sleep(Duration::from_millis(500));
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut welcomes = 0;
    while Instant::now() < deadline && welcomes < 2 {
        match c.try_recv() {
            Some(ServerMsg::Welcome { .. }) => welcomes += 1,
            Some(_) => {}
            None => std::thread::yield_now(),
        }
    }
    assert_eq!(welcomes, 2, "the link reconnected after the overflow");
}

/// ADR 0071: an app coming back from the background asks for a reconnect; the link drops
/// the (possibly dead) session at once and resyncs with a fresh snapshot instead of
/// waiting for the liveness timeout.
#[test]
fn a_reconnect_request_resyncs_at_once() {
    let mock = mock();
    let hub = start(&mock, false);
    let (l, c) = link(&hub, hub.viewer.token.as_ref());
    let mut rep = Replica::new();
    assert!(pump(&c, &mut rep, |m, _| matches!(
        m,
        ServerMsg::Snapshot { .. }
    )));
    l.reconnect_now();
    let t0 = Instant::now();
    assert!(pump(&c, &mut rep, |m, _| matches!(
        m,
        ServerMsg::Snapshot { .. }
    )));
    assert!(t0.elapsed() < Duration::from_secs(3), "{:?}", t0.elapsed());
}

/// While the link waits out a backoff, a reconnect request tries again at once.
#[test]
fn a_reconnect_request_cuts_the_backoff_short() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let wake = IoWake::new();
    let (server, c) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
    let l = HubLink::spawn(
        LinkConfig {
            target: HubTarget {
                host: "127.0.0.1".into(),
                port,
            },
            token: "t".into(),
            fingerprint: [0; 32],
        },
        server,
        wake,
    )
    .unwrap();
    let mut rep = Replica::new();
    assert!(pump(&c, &mut rep, |m, _| matches!(
        m,
        ServerMsg::ConnectionState(ConnectionState::Reconnecting { attempt: 1, .. })
    )));
    l.reconnect_now();
    // the first delay is about 1 s; the second attempt comes well before it
    let t0 = Instant::now();
    assert!(pump(&c, &mut rep, |m, _| matches!(
        m,
        ServerMsg::ConnectionState(ConnectionState::Reconnecting { attempt: 2, .. })
    )));
    assert!(
        t0.elapsed() < Duration::from_millis(700),
        "{:?}",
        t0.elapsed()
    );
}
