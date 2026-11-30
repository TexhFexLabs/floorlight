//! `--demo` end to end (P8.0.2): a hub running the demo source instead of Home
//! Assistant serves the demo entities, carries out commands and answers the history.

use std::time::{Duration, Instant};

use floorlight_protocol::{
    ClientMsg, Command, CommandId, CommandOutcome, EntityDiff, EntityRef, PROTOCOL_VERSION,
    ServerMsg, SourceId,
};
use floorlight_testkit::MockHubClient;

mod support;

fn r(id: &str) -> EntityRef {
    EntityRef::new(SourceId(0), id)
}

fn connect(hub: &support::TestHub, token: &str) -> (MockHubClient, Vec<EntityRef>) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut c = loop {
        match MockHubClient::connect_hello(&hub.url, Some(token)) {
            Ok(c) => break c,
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => panic!("cannot connect: {e}"),
        }
    };
    let snap = c
        .recv_until(|m| matches!(m, ServerMsg::Snapshot { .. }))
        .expect("snapshot");
    let ServerMsg::Snapshot { entities } = snap else {
        unreachable!()
    };
    (c, entities.into_iter().map(|(id, _)| id).collect())
}

#[test]
fn demo_works_as_hub_and_hub_app() {
    let hub = support::start_demo(true);
    let local = hub.local.as_ref().expect("hub+app");
    local
        .send(ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        })
        .unwrap();
    // a web client of the demo hub gets the demo entities
    let (mut web, ids) = connect(&hub, &hub.controller.token);
    for id in [
        "light.wohnzimmer_decke",
        "media_player.wohnzimmer",
        "binary_sensor.haustuer",
        "sensor.homelab_cpu",
    ] {
        assert!(ids.contains(&r(id)), "{id} in the snapshot");
    }
    // a command is carried out by the demo and confirmed
    web.send(&ClientMsg::Command {
        id: CommandId(1),
        cmd: Command::CallService {
            domain: "light".into(),
            service: "turn_on".into(),
            target: r("light.kueche_spots"),
            data: vec![],
            optimistic: None,
        },
    })
    .unwrap();
    let result = web
        .recv_until(|m| matches!(m, ServerMsg::CommandResult { .. }))
        .expect("result");
    assert_eq!(
        result,
        ServerMsg::CommandResult {
            id: CommandId(1),
            outcome: CommandOutcome::Ok
        }
    );
    // the local UI (hub+app) sees the change too
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut seen = false;
    while !seen && Instant::now() < deadline {
        while let Some(m) = local.try_recv() {
            if let ServerMsg::EntityDelta(d) = &m {
                seen |= d.iter().any(|d| {
                    matches!(d, EntityDiff::Add { id, state } if *id == r("light.kueche_spots") && &*state.state == "on")
                        || matches!(d, EntityDiff::Change { id, state: Some(s), .. } if *id == r("light.kueche_spots") && &**s == "on")
                });
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(seen, "the local UI sees the demo's answer");
}

#[test]
fn demo_history_is_full_at_once() {
    let hub = support::start_demo(false);
    let (mut c, _) = connect(&hub, &hub.viewer.token);
    let cpu = r("sensor.homelab_cpu");
    let deadline = Instant::now() + Duration::from_secs(10);
    let filled = loop {
        c.send(&ClientMsg::GetHistory {
            entities: vec![cpu.clone()],
        })
        .unwrap();
        let reply = c
            .recv_until(|m| matches!(m, ServerMsg::History(_)))
            .expect("history");
        let ServerMsg::History(series) = reply else {
            unreachable!()
        };
        let n = series
            .iter()
            .find(|s| s.id == cpu)
            .map_or(0, |s| s.buckets.iter().filter(|b| !b[0].is_nan()).count());
        if n >= 1_439 || Instant::now() > deadline {
            break n;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(filled >= 1_439, "24 h of minutes at once, got {filled}");
}
