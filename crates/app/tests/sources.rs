//! Extra sources on the hub (P7.8.2, P7.5): a second Home Assistant and a poll source.

mod support;

use std::time::{Duration, Instant};

use floorlight_app::config::HubConfig;
use floorlight_app::sources::{SourceConfig, SourceKind};
use floorlight_protocol::{
    ClientMsg, Command, CommandId, CommandOutcome, EntityDiff, EntityRef, ServerMsg, SourceId,
};
use floorlight_testkit::{MockEntity, MockHa, Scenario};
use support::{mock, start_with_config};

fn office() -> floorlight_testkit::MockHaHandle {
    MockHa::start(Scenario {
        entities: vec![MockEntity::new("light.office", "off")],
        ..Scenario::default()
    })
}

fn has_entity(msgs: &[ServerMsg], id: &EntityRef) -> bool {
    msgs.iter().any(|m| match m {
        ServerMsg::Snapshot { entities } => entities.iter().any(|(e, _)| e == id),
        ServerMsg::EntityDelta(d) => d
            .iter()
            .any(|x| matches!(x, EntityDiff::Add { id: e, .. } if e == id)),
        _ => false,
    })
}

/// A client whose first snapshot is kept (the support helper drops it).
fn raw_client(h: &support::TestHub, token: &str) -> floorlight_testkit::MockHubClient {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match floorlight_testkit::MockHubClient::connect_hello(&h.url, Some(token)) {
            Ok(c) => return c,
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => panic!("{e}"),
        }
    }
}

fn wait_for_entity(c: &mut floorlight_testkit::MockHubClient, id: &EntityRef) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut seen = Vec::new();
    while Instant::now() < deadline {
        seen.extend(c.drain_for(Duration::from_millis(100)));
        if has_entity(&seen, id) {
            return;
        }
    }
    panic!("{id:?} never arrived");
}

fn toggle(id: EntityRef) -> Command {
    Command::CallService {
        domain: "light".into(),
        service: "turn_on".into(),
        target: id,
        data: vec![],
        optimistic: None,
    }
}

#[test]
fn command_routes_to_its_source() {
    let primary = mock();
    let second = office();
    let hub = HubConfig {
        sources: vec![SourceConfig {
            id: 2,
            name: "Office".into(),
            kind: SourceKind::HomeAssistant {
                url: second.url.clone(),
            },
        }],
        ..HubConfig::default()
    };
    let creds = format!("[sources.2]\ntoken = \"{}\"\n", second.token());
    let h = start_with_config(&primary, hub, &creds);
    let mut c = raw_client(&h, &h.controller.token);
    let office_light = EntityRef::new(SourceId(2), "light.office");
    wait_for_entity(&mut c, &office_light);
    c.send(&ClientMsg::Command {
        id: CommandId(7),
        cmd: toggle(office_light),
    })
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while second.service_calls().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let calls = second.service_calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(calls[0].entity_id, "light.office");
    assert!(
        primary.service_calls().is_empty(),
        "the primary never sees it"
    );
}

#[test]
fn unknown_source_command_fails_visibly() {
    let primary = mock();
    let h = start_with_config(&primary, HubConfig::default(), "");
    let mut c = h.client(&h.controller.token);
    c.send(&ClientMsg::Command {
        id: CommandId(9),
        cmd: toggle(EntityRef::new(SourceId(5), "light.x")),
    })
    .unwrap();
    let r = c
        .recv_until(|m| {
            matches!(
                m,
                ServerMsg::CommandResult {
                    id: CommandId(9),
                    ..
                }
            )
        })
        .unwrap();
    let ServerMsg::CommandResult { outcome, .. } = r else {
        unreachable!()
    };
    assert!(matches!(outcome, CommandOutcome::Err { .. }), "{outcome:?}");
}

#[test]
fn poll_source_entities_reach_clients() {
    let primary = mock();
    primary.serve_http(
        "/api/v1/query?query=up",
        "application/json",
        br#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[1700000000,"42.5"]}]}}"#.to_vec(),
        0,
    );
    let hub = HubConfig {
        sources: vec![SourceConfig {
            id: 3,
            name: "Prometheus".into(),
            kind: SourceKind::Prometheus {
                url: primary.http_base(),
                queries: vec![floorlight_app::sources::PromQueryConfig {
                    name: "nas_cpu".into(),
                    query: "up".into(),
                    unit: Some("%".into()),
                }],
                period_s: None,
            },
        }],
        ..HubConfig::default()
    };
    let h = start_with_config(&primary, hub, "");
    let mut c = raw_client(&h, &h.viewer.token);
    wait_for_entity(&mut c, &EntityRef::new(SourceId(3), "sensor.nas_cpu"));
}

#[test]
fn second_ha_down_keeps_the_primary_working() {
    let primary = mock();
    let hub = HubConfig {
        sources: vec![SourceConfig {
            id: 2,
            name: "Gone".into(),
            // nothing listens here
            kind: SourceKind::HomeAssistant {
                url: "ws://127.0.0.1:9/api/websocket".into(),
            },
        }],
        ..HubConfig::default()
    };
    let h = start_with_config(&primary, hub, "[sources.2]\ntoken = \"x\"\n");
    let mut c = h.client(&h.controller.token);
    c.send(&ClientMsg::Command {
        id: CommandId(3),
        cmd: toggle(EntityRef::new(SourceId(0), "light.demo")),
    })
    .unwrap();
    let r = c
        .recv_until(|m| {
            matches!(
                m,
                ServerMsg::CommandResult {
                    id: CommandId(3),
                    ..
                }
            )
        })
        .unwrap();
    let ServerMsg::CommandResult { outcome, .. } = r else {
        unreachable!()
    };
    assert_eq!(outcome, CommandOutcome::Ok);
    let late = c.drain_for(Duration::from_millis(500));
    assert!(
        !late.iter().any(|m| matches!(m, ServerMsg::ConnectionState(s) if *s != floorlight_protocol::ConnectionState::Connected)),
        "the banner follows the primary only: {late:?}"
    );
}

/// Review I2: when the second HA drops, its entities turn unavailable (then recover).
#[test]
fn second_ha_drop_marks_its_entities_unavailable() {
    let primary = mock();
    let second = office();
    let hub = HubConfig {
        sources: vec![SourceConfig {
            id: 2,
            name: "Office".into(),
            kind: SourceKind::HomeAssistant {
                url: second.url.clone(),
            },
        }],
        ..HubConfig::default()
    };
    let creds = format!("[sources.2]\ntoken = \"{}\"\n", second.token());
    let h = start_with_config(&primary, hub, &creds);
    let mut c = raw_client(&h, &h.viewer.token);
    let office_light = EntityRef::new(SourceId(2), "light.office");
    wait_for_entity(&mut c, &office_light);
    second.kick_clients();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut seen = Vec::new();
    let unavailable = |msgs: &[ServerMsg]| {
        msgs.iter().any(|m| match m {
            ServerMsg::EntityDelta(d) => d.iter().any(|x| matches!(x,
                EntityDiff::Add { id, state } if id == &office_light && &*state.state == "unavailable")),
            _ => false,
        })
    };
    while Instant::now() < deadline && !unavailable(&seen) {
        seen.extend(c.drain_for(Duration::from_millis(100)));
    }
    assert!(
        unavailable(&seen),
        "the office light turned unavailable: {seen:?}"
    );
}

/// Review M4 (focus 5): a 10 MB answer and a stalling endpoint turn the poll source's
/// entities unavailable and never hold up the primary HA.
#[test]
fn oversized_or_stalling_poll_never_blocks_the_hub() {
    let primary = mock();
    let ok = br#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[1700000000,"42.5"]}]}}"#.to_vec();
    primary.serve_http("/api/v1/query?query=up", "application/json", ok, 0);
    let hub = HubConfig {
        sources: vec![SourceConfig {
            id: 3,
            name: "Prometheus".into(),
            kind: SourceKind::Prometheus {
                url: primary.http_base(),
                queries: vec![floorlight_app::sources::PromQueryConfig {
                    name: "nas_cpu".into(),
                    query: "up".into(),
                    unit: None,
                }],
                period_s: Some(5),
            },
        }],
        ..HubConfig::default()
    };
    let h = start_with_config(&primary, hub, "");
    let mut c = raw_client(&h, &h.controller.token);
    let cpu = EntityRef::new(SourceId(3), "sensor.nas_cpu");
    wait_for_entity(&mut c, &cpu);
    let unavailable = |msgs: &[ServerMsg]| {
        msgs.iter().any(|m| match m {
            ServerMsg::EntityDelta(d) => d.iter().any(|x| {
                matches!(x,
                EntityDiff::Add { id, state } if id == &cpu && &*state.state == "unavailable")
            }),
            _ => false,
        })
    };
    for (body, delay) in [(vec![b' '; 10 * 1024 * 1024], 0), (b"{}".to_vec(), 8_000)] {
        primary.serve_http("/api/v1/query?query=up", "application/json", body, delay);
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut seen = Vec::new();
        let mut answered = false;
        while Instant::now() < deadline && !unavailable(&seen) {
            // the primary keeps answering within a second meanwhile
            let t = Instant::now();
            c.send(&ClientMsg::Command {
                id: CommandId(11),
                cmd: toggle(EntityRef::new(SourceId(0), "light.demo")),
            })
            .unwrap();
            let r = c.recv_until(|m| {
                matches!(
                    m,
                    ServerMsg::CommandResult {
                        id: CommandId(11),
                        ..
                    }
                )
            });
            assert!(
                r.is_ok() && t.elapsed() < Duration::from_secs(1),
                "primary blocked"
            );
            answered = true;
            seen.extend(c.drain_for(Duration::from_millis(500)));
        }
        assert!(answered);
        assert!(unavailable(&seen), "delay {delay}: entity unavailable");
        // back to good answers before the next case
        primary.serve_http(
            "/api/v1/query?query=up",
            "application/json",
            br#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[1700000000,"42.5"]}]}}"#.to_vec(),
            0,
        );
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut back = Vec::new();
        while Instant::now() < deadline
            && !back.iter().any(|m: &ServerMsg| matches!(m, ServerMsg::EntityDelta(d) if d.iter().any(|x| matches!(x, EntityDiff::Add { id, state } if id == &cpu && &*state.state == "42.5"))))
        {
            back.extend(c.drain_for(Duration::from_millis(200)));
        }
    }
}
