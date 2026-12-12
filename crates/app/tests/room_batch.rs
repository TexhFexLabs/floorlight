//! 1.3 room control against the mock Home Assistant (ADR 0067): "all off" sends one
//! optimistic `call_service` per entity that is on; a call HA rejects reverts only that
//! entity, the others stay off.

use std::sync::Arc;
use std::time::{Duration, Instant};

use floorlight_app::io_thread::{IoConfig, IoThread, IoWake};
use floorlight_core::{
    BatchAction, ClientEnd, IN_PROC_CAPACITY, Replica, Waker, batch_commands, in_proc_pair,
};
use floorlight_ha::Token;
use floorlight_protocol::{
    ClientMsg, CommandOutcome, EntityRef, PROTOCOL_VERSION, ServerMsg, SourceId,
};
use floorlight_testkit::{Faults, MockEntity, MockHa, Scenario};
use serde_json::json;

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

fn r(id: &str) -> EntityRef {
    EntityRef::new(SourceId(0), id)
}

fn pump(
    client: &ClientEnd,
    replica: &mut Replica,
    until: Instant,
    mut done: impl FnMut(&ServerMsg) -> bool,
) -> bool {
    while Instant::now() < until {
        match client.try_recv() {
            Some(m) => {
                replica.apply(&m, 0);
                if done(&m) {
                    return true;
                }
            }
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    false
}

#[test]
fn all_off_reverts_only_the_rejected_entity() {
    let mock = MockHa::start(Scenario {
        entities: vec![
            MockEntity::new("light.ceiling", "on")
                .with_attr("supported_color_modes", json!(["brightness"]))
                .with_attr("brightness", json!(200)),
            MockEntity::new("light.reading", "on"),
            MockEntity::new("light.off", "off"),
            MockEntity::new("switch.heater", "on"),
            MockEntity::new("sensor.temp", "21.5"),
        ],
        faults: Faults {
            reject_services: vec!["switch".into()],
            ..Faults::default()
        },
        ..Scenario::default()
    });
    let wake = IoWake::new();
    let (server, client) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
    let _io = IoThread::spawn(
        IoConfig {
            ha_url: mock.url.clone(),
            token: Token::new("mock-token"),
            ca_file: None,
            refresh: None,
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
    let mut replica = Replica::new();
    let t = Instant::now() + Duration::from_secs(3);
    assert!(pump(&client, &mut replica, t, |m| {
        matches!(m, ServerMsg::Snapshot { entities } if !entities.is_empty())
    }));

    let room = [
        "light.ceiling",
        "light.reading",
        "light.off",
        "switch.heater",
        "sensor.temp",
    ]
    .map(r);
    let cmds = batch_commands(&replica, &room, BatchAction::Power(false));
    assert_eq!(cmds.len(), 3, "only what is on gets a call");
    let mut ids = Vec::new();
    for c in cmds {
        let msg = replica.command(c, 0);
        if let ClientMsg::Command { id, .. } = &msg {
            ids.push(*id);
        }
        client.send(msg).unwrap();
    }
    // the next frame already shows everything off
    for id in ["light.ceiling", "light.reading", "switch.heater"] {
        assert_eq!(&*replica.view(&r(id)).unwrap().state, "off", "{id}");
    }

    let mut results = Vec::new();
    let t = Instant::now() + Duration::from_secs(3);
    assert!(pump(&client, &mut replica, t, |m| {
        if let ServerMsg::CommandResult { id, outcome } = m
            && ids.contains(id)
        {
            results.push(matches!(outcome, CommandOutcome::Ok));
        }
        results.len() == 3
    }));
    assert_eq!(results.iter().filter(|ok| **ok).count(), 2);
    // the lights stay off (HA confirmed them), the rejected switch is back on
    assert_eq!(&*replica.view(&r("light.ceiling")).unwrap().state, "off");
    assert_eq!(&*replica.view(&r("light.reading")).unwrap().state, "off");
    assert_eq!(&*replica.view(&r("switch.heater")).unwrap().state, "on");
    assert_eq!(mock.state_of("light.ceiling").as_deref(), Some("off"));
    assert_eq!(mock.state_of("switch.heater").as_deref(), Some("on"));
}
