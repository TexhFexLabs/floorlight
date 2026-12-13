//! 1.3 room control (ADR 0067): the room sheet lists the room's devices and "All off"
//! sends one optimistic command per device that is on.

mod common;

use common::*;
use floorlight_protocol::{ClientMsg, Command};

const LAMPS: &str = r#"                Object(id: "l1", kind: Lamp(Ceiling), pos: (1.0, 3.0, 2.4), yaw: 0.0, size: (0.4, 0.4, 0.1), entity: Some(Entity("light.ceiling"))),
                Object(id: "l2", kind: Lamp(FloorLamp), pos: (4.0, 3.0, 0.0), yaw: 0.0, size: (0.3, 0.3, 1.6), entity: Some(Entity("light.reading"))),
                Object(id: "s1", kind: Box, pos: (4.5, 0.5, 0.0), yaw: 0.0, size: (0.3, 0.3, 0.3), entity: Some(Entity("switch.heater"))),"#;

fn calls(msgs: &[ClientMsg]) -> Vec<(String, String)> {
    msgs.iter()
        .filter_map(|m| match m {
            ClientMsg::Command {
                cmd:
                    Command::CallService {
                        service, target, ..
                    },
                ..
            } => Some((target.id.as_str().to_owned(), service.to_string())),
            _ => None,
        })
        .collect()
}

#[test]
fn all_off_in_the_room_sheet_switches_every_device_that_is_on() {
    let entities = vec![
        (
            eref("light.ceiling"),
            state("on", &[("friendly_name", "Ceiling")]),
        ),
        (
            eref("light.reading"),
            state("off", &[("friendly_name", "Reading")]),
        ),
        (
            eref("switch.heater"),
            state("on", &[("friendly_name", "Heater")]),
        ),
    ];
    let (mut shell, server, mut host) =
        shell_with(house_with_objects(LAMPS), (1280, 800), entities, "en");
    settle(&mut shell, &mut host);
    drain(&server);
    shell.ui.room = Some(floorlight_ui::features::room_view::RoomSheet::new(
        0,
        "r1".into(),
    ));
    // the panel slides in (200 ms)
    for t in (100..=400).step_by(50) {
        shell.ui_pass_for_test(t, &mut host);
    }
    let out = shell.ui_pass_for_test(416, &mut host);
    assert!(shell.ui.room.is_some(), "the sheet stays open");
    let all = texts(&out);
    for want in [
        "Living", "Lights", "Ceiling", "Reading", "Heater", "All off",
    ] {
        assert!(all.iter().any(|t| t == want), "{want} missing: {all:?}");
    }
    let at = text_pos(&out, "All off").unwrap();
    tap(&mut shell, &mut host, at, 440);
    shell.ui_pass_for_test(520, &mut host);
    let mut sent = calls(&drain(&server));
    sent.sort();
    assert_eq!(
        sent,
        [
            ("light.ceiling".into(), "turn_off".into()),
            ("switch.heater".into(), "turn_off".into())
        ]
    );
    // the next frame shows them off (optimistic)
    for id in ["light.ceiling", "switch.heater"] {
        assert_eq!(&*shell.state.replica.view(&eref(id)).unwrap().state, "off");
    }
}

/// Owner decision E3 (2026-12-13): an object marked `room_switch: false` in the house file
/// (a fridge plug) stays on when "All off" is tapped.
#[test]
fn all_off_skips_an_object_that_opted_out() {
    let objects = format!(
        "{LAMPS}\n                Object(id: \"fridge\", kind: Box, pos: (0.5, 0.5, 0.0), yaw: 0.0, size: (0.6, 0.6, 1.8), entity: Some(Entity(\"switch.fridge\")), room_switch: false),"
    );
    let entities = vec![
        (
            eref("light.ceiling"),
            state("on", &[("friendly_name", "Ceiling")]),
        ),
        (
            eref("light.reading"),
            state("off", &[("friendly_name", "Reading")]),
        ),
        (
            eref("switch.heater"),
            state("off", &[("friendly_name", "Heater")]),
        ),
        (
            eref("switch.fridge"),
            state("on", &[("friendly_name", "Fridge")]),
        ),
    ];
    let (mut shell, server, mut host) =
        shell_with(house_with_objects(&objects), (1280, 800), entities, "en");
    settle(&mut shell, &mut host);
    drain(&server);
    shell.ui.room = Some(floorlight_ui::features::room_view::RoomSheet::new(
        0,
        "r1".into(),
    ));
    for t in (100..=400).step_by(50) {
        shell.ui_pass_for_test(t, &mut host);
    }
    let out = shell.ui_pass_for_test(416, &mut host);
    assert!(texts(&out).iter().any(|t| t == "Fridge"), "still listed");
    let at = text_pos(&out, "All off").unwrap();
    tap(&mut shell, &mut host, at, 440);
    shell.ui_pass_for_test(520, &mut host);
    assert_eq!(
        calls(&drain(&server)),
        [("light.ceiling".to_owned(), "turn_off".to_owned())]
    );
    assert_eq!(
        &*shell
            .state
            .replica
            .view(&eref("switch.fridge"))
            .unwrap()
            .state,
        "on"
    );
}
