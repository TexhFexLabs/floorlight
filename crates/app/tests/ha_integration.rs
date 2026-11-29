//! The native I/O thread against the mock Home Assistant (P1.4.4).

use std::sync::Arc;
use std::time::{Duration, Instant};

use floorlight_app::io_thread::{IoConfig, IoThread, IoWake};
use floorlight_core::{ClientEnd, IN_PROC_CAPACITY, Replica, Waker, in_proc_pair, toggle};
use floorlight_ha::Token;
use floorlight_protocol::{
    ClientMsg, CommandOutcome, ConnectionState, EntityDiff, EntityRef, PROTOCOL_VERSION, ServerMsg,
    SourceId,
};
use floorlight_testkit::{Faults, MockEntity, MockHa, MockHaHandle, Scenario};

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

fn scenario() -> Scenario {
    Scenario {
        entities: vec![
            MockEntity::new("light.demo", "off"),
            MockEntity::new("switch.fan", "on"),
            MockEntity::new("sensor.temp", "21.5"),
        ],
        ..Scenario::default()
    }
}

fn start(mock: &MockHaHandle, token: &str) -> (IoThread, ClientEnd) {
    let wake = IoWake::new();
    let (server, client) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
    let io = IoThread::spawn(
        IoConfig {
            ha_url: mock.url.clone(),
            token: Token::new(token),
            ca_file: None,
        },
        server,
        wake,
    )
    .expect("io thread");
    client
        .send(ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        })
        .unwrap();
    (io, client)
}

/// Receives messages until `pred` matches one, feeding each into `replica` if given.
fn wait_for(
    client: &ClientEnd,
    mut replica: Option<&mut Replica>,
    timeout: Duration,
    mut pred: impl FnMut(&ServerMsg) -> bool,
) -> Option<ServerMsg> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        match client.try_recv() {
            Some(m) => {
                if let Some(r) = replica.as_deref_mut() {
                    r.apply(&m, 0);
                }
                if pred(&m) {
                    return Some(m);
                }
            }
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    None
}

const T: Duration = Duration::from_secs(2);

fn demo() -> EntityRef {
    EntityRef::new(SourceId(0), "light.demo")
}

#[test]
fn connects_and_receives_snapshot() {
    let mock = MockHa::start(scenario());
    let (_io, client) = start(&mock, "mock-token");
    assert!(
        wait_for(&client, None, T, |m| *m
            == ServerMsg::ConnectionState(ConnectionState::Connected))
        .is_some()
    );
    let snap = wait_for(
        &client,
        None,
        T,
        |m| matches!(m, ServerMsg::Snapshot { entities } if !entities.is_empty()),
    )
    .expect("snapshot");
    let ServerMsg::Snapshot { entities } = snap else {
        unreachable!()
    };
    assert_eq!(entities.len(), 3);
}

#[test]
fn toggle_roundtrip_confirms() {
    let mock = MockHa::start(scenario());
    let (_io, client) = start(&mock, "mock-token");
    let mut replica = Replica::new();
    wait_for(
        &client,
        Some(&mut replica),
        T,
        |m| matches!(m, ServerMsg::Snapshot { entities } if !entities.is_empty()),
    )
    .expect("snapshot");
    let cmd = toggle(&replica, &demo()).unwrap();
    let msg = replica.command(cmd, 0);
    let ClientMsg::Command { id, .. } = &msg else {
        unreachable!()
    };
    let id = *id;
    client.send(msg).unwrap();

    let mut got_ok = false;
    let mut got_on = false;
    wait_for(&client, Some(&mut replica), T, |m| {
        match m {
            ServerMsg::CommandResult {
                id: rid,
                outcome: CommandOutcome::Ok,
            } if *rid == id => got_ok = true,
            ServerMsg::EntityDelta(d) => {
                got_on |= d.iter().any(|d| {
                    matches!(d, EntityDiff::Change { id, state: Some(s), .. }
                        if *id == demo() && &**s == "on")
                });
            }
            _ => {}
        }
        got_ok && got_on
    })
    .expect("result and delta");
    let calls = mock.service_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].entity_id, "light.demo");
    assert_eq!(&*replica.view(&demo()).unwrap().state, "on");
    assert!(!replica.has_pending());
}

#[test]
fn drop_then_resync() {
    let mock = MockHa::start(scenario());
    let (_io, client) = start(&mock, "mock-token");
    wait_for(
        &client,
        None,
        T,
        |m| matches!(m, ServerMsg::Snapshot { entities } if !entities.is_empty()),
    )
    .expect("first snapshot");
    mock.kick_clients();
    wait_for(&client, None, T, |m| {
        matches!(
            m,
            ServerMsg::ConnectionState(ConnectionState::Reconnecting { .. })
        )
    })
    .expect("reconnecting");
    // the first retry comes after ~1 s ± 20 %
    let long = Duration::from_secs(4);
    wait_for(&client, None, long, |m| {
        *m == ServerMsg::ConnectionState(ConnectionState::Connected)
    })
    .expect("connected again");
    wait_for(
        &client,
        None,
        T,
        |m| matches!(m, ServerMsg::Snapshot { entities } if entities.len() == 3),
    )
    .expect("resync snapshot");
    assert!(mock.connection_count() >= 2);
}

#[test]
fn bad_auth_reports_auth_failed_once() {
    let mock = MockHa::start(Scenario {
        faults: Faults {
            bad_auth: true,
            ..Faults::default()
        },
        ..scenario()
    });
    let (_io, client) = start(&mock, "wrong-token");
    wait_for(&client, None, T, |m| {
        *m == ServerMsg::ConnectionState(ConnectionState::AuthFailed)
    })
    .expect("auth failed");
    let again = wait_for(&client, None, Duration::from_secs(3), |m| {
        matches!(m, ServerMsg::ConnectionState(_))
    });
    assert_eq!(again, None, "AuthFailed is final; no further state changes");
    assert!(mock.connection_count() <= 1, "no reconnect storm");
}

#[test]
fn unreachable_ha_reports_reconnecting() {
    // a port nothing listens on
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let wake = IoWake::new();
    let (server, client) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
    let _io = IoThread::spawn(
        IoConfig {
            ha_url: format!("ws://127.0.0.1:{port}/api/websocket"),
            token: Token::new("x"),
            ca_file: None,
        },
        server,
        wake,
    )
    .expect("io thread");
    // sessions receive state only after their hello (P3.1.1)
    client
        .send(ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        })
        .unwrap();
    wait_for(&client, None, T, |m| {
        matches!(
            m,
            ServerMsg::ConnectionState(ConnectionState::Reconnecting { attempt: 1, .. })
        )
    })
    .expect("reconnecting after a refused connection");
}

/// Review focus 3: the socket drops while a command is pending.
#[test]
fn pending_command_reverted_on_disconnect() {
    let mock = MockHa::start(Scenario {
        faults: Faults {
            delay_ms: 3_000,
            ..Faults::default()
        },
        ..scenario()
    });
    let (_io, client) = start(&mock, "mock-token");
    let mut replica = Replica::new();
    wait_for(
        &client,
        Some(&mut replica),
        T,
        |m| matches!(m, ServerMsg::Snapshot { entities } if !entities.is_empty()),
    )
    .expect("snapshot");
    let cmd = toggle(&replica, &demo()).unwrap();
    let msg = replica.command(cmd, 0);
    client.send(msg).unwrap();
    assert_eq!(&*replica.view(&demo()).unwrap().state, "on", "optimistic");

    // wait until the mock has the call, then drop the socket before it answers
    let deadline = Instant::now() + T;
    while mock.service_calls().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    mock.kick_clients();
    wait_for(&client, Some(&mut replica), T, |m| {
        matches!(
            m,
            ServerMsg::ConnectionState(ConnectionState::Reconnecting { .. })
        )
    })
    .expect("reconnecting");
    assert_eq!(
        &*replica.view(&demo()).unwrap().state,
        "off",
        "reverted to the confirmed state"
    );
    assert!(!replica.has_pending());
}

#[test]
fn shutdown_joins_the_thread() {
    let mock = MockHa::start(scenario());
    let (io, client) = start(&mock, "mock-token");
    wait_for(
        &client,
        None,
        T,
        |m| matches!(m, ServerMsg::Snapshot { entities } if !entities.is_empty()),
    )
    .expect("snapshot");
    let t = Instant::now();
    io.shutdown();
    assert!(t.elapsed() < Duration::from_secs(1));
}

/// Creates a throw-away CA and a `localhost` server certificate with the `openssl` CLI
/// (valid 30 days; nothing is checked in). Returns (CA PEM path, leaf PEM, leaf key PEM).
fn test_pki(dir: &std::path::Path) -> (std::path::PathBuf, Vec<u8>, Vec<u8>) {
    let run = |args: &[&str]| {
        let out = std::process::Command::new("openssl")
            .args(args)
            .current_dir(dir)
            .output()
            .expect("the TLS test needs the `openssl` command");
        assert!(
            out.status.success(),
            "openssl {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    let ec = [
        "-newkey",
        "ec",
        "-pkeyopt",
        "ec_paramgen_curve:prime256v1",
        "-nodes",
    ];
    run(&[
        &["req", "-x509"][..],
        &ec,
        &[
            "-keyout",
            "ca.key",
            "-out",
            "ca.pem",
            "-days",
            "30",
            "-subj",
            "/CN=floorlight test CA",
            "-addext",
            "basicConstraints=critical,CA:TRUE",
            "-addext",
            "keyUsage=critical,keyCertSign,cRLSign",
        ],
    ]
    .concat());
    std::fs::write(
        dir.join("leaf.ext"),
        "basicConstraints=CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:localhost,IP:127.0.0.1\n",
    )
    .unwrap();
    run(&[
        &["req"][..],
        &ec,
        &[
            "-keyout",
            "leaf.key",
            "-out",
            "leaf.csr",
            "-subj",
            "/CN=localhost",
        ],
    ]
    .concat());
    run(&[
        "x509",
        "-req",
        "-in",
        "leaf.csr",
        "-CA",
        "ca.pem",
        "-CAkey",
        "ca.key",
        "-CAcreateserial",
        "-out",
        "leaf.pem",
        "-days",
        "30",
        "-extfile",
        "leaf.ext",
    ]);
    (
        dir.join("ca.pem"),
        std::fs::read(dir.join("leaf.pem")).unwrap(),
        std::fs::read(dir.join("leaf.key")).unwrap(),
    )
}

fn start_with_ca(
    mock: &MockHaHandle,
    ca_file: Option<std::path::PathBuf>,
) -> (IoThread, ClientEnd) {
    let wake = IoWake::new();
    let (server, client) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
    let io = IoThread::spawn(
        IoConfig {
            ha_url: mock.url.clone(),
            token: Token::new("mock-token"),
            ca_file,
        },
        server,
        wake,
    )
    .expect("io thread");
    client
        .send(ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        })
        .unwrap();
    (io, client)
}

/// Phase 1 review M4: `wss://` with a custom CA works end to end, and without the CA the
/// certificate is rejected (never `Connected`).
#[test]
fn tls_with_custom_ca() {
    let dir = std::env::temp_dir().join(format!("floorlight-tls-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (ca, cert, key) = test_pki(&dir);
    let mock = MockHa::start_tls(scenario(), &cert, &key);
    assert!(mock.url.starts_with("wss://localhost:"), "{}", mock.url);

    let (_io, client) = start_with_ca(&mock, Some(ca));
    assert!(
        wait_for(&client, None, T, |m| *m
            == ServerMsg::ConnectionState(ConnectionState::Connected))
        .is_some(),
        "connected over TLS with the custom CA"
    );

    let (_io2, untrusted) = start_with_ca(&mock, None);
    assert!(
        wait_for(&untrusted, None, Duration::from_millis(1500), |m| *m
            == ServerMsg::ConnectionState(ConnectionState::Connected))
        .is_none(),
        "an unknown CA is rejected"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn entity_list(client: &ClientEnd) -> Option<ServerMsg> {
    client.send(ClientMsg::ListEntities { req: 9 }).unwrap();
    wait_for(client, None, T, |m| {
        matches!(m, ServerMsg::EntityList { .. })
    })
}

/// P2.2.7: the picker lists the HA registry (names and devices) ...
#[test]
fn entity_list_comes_from_the_registry() {
    use floorlight_protocol::ListSource;
    let mut sc = scenario();
    sc.entities[0] = MockEntity::new("light.demo", "off")
        .with_attr("friendly_name", serde_json::json!("Demo lamp"));
    let mock = MockHa::start(sc);
    let (_io, client) = start(&mock, "mock-token");
    wait_for(
        &client,
        None,
        T,
        |m| matches!(m, ServerMsg::Snapshot { entities } if !entities.is_empty()),
    );
    let Some(ServerMsg::EntityList {
        req,
        source,
        entities,
    }) = entity_list(&client)
    else {
        panic!("no entity list")
    };
    assert_eq!((req, source), (9, ListSource::Registry));
    assert_eq!(entities.len(), 3);
    let demo = entities
        .iter()
        .find(|e| e.id.id.as_str() == "light.demo")
        .unwrap();
    assert_eq!(&*demo.name, "Demo lamp");
}

/// ... and falls back to the state list when the token may not read the registry.
#[test]
fn denied_registry_falls_back_to_states() {
    use floorlight_protocol::ListSource;
    let mock = MockHa::start(Scenario {
        faults: Faults {
            deny_registry: true,
            ..Faults::default()
        },
        ..scenario()
    });
    let (_io, client) = start(&mock, "mock-token");
    wait_for(
        &client,
        None,
        T,
        |m| matches!(m, ServerMsg::Snapshot { entities } if !entities.is_empty()),
    );
    let Some(ServerMsg::EntityList {
        source, entities, ..
    }) = entity_list(&client)
    else {
        panic!("no entity list")
    };
    assert_eq!(source, ListSource::States);
    assert_eq!(entities.len(), 3);
}
