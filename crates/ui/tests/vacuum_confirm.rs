//! Owner decision E4 (2026-12-13): a tap that would start a robot vacuum asks first (the
//! tap-confirm dialog); a tap that pauses it acts at once.

mod common;

use std::sync::Arc;

use common::*;
use floorlight_core::{IN_PROC_CAPACITY, Waker, in_proc_pair};
use floorlight_protocol::{ClientMsg, Command, ConnectionState, ServerMsg};
use floorlight_render::{OrbitCamera, Palette, object_instances};
use floorlight_ui::Gesture;
use floorlight_ui::app::state::{AppState, house_bounds, project};
use glam::{Vec2, Vec3};

const ROBO: &str = r#"                Object(id: "robo", kind: Vacuum, pos: (2.5, 2.0, 0.0), yaw: 0.0, size: (0.6, 0.6, 0.6), entity: Some(Entity("vacuum.robo"))),"#;

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

fn services(msgs: &[ClientMsg]) -> Vec<String> {
    msgs.iter()
        .filter_map(|m| match m {
            ClientMsg::Command {
                cmd: Command::CallService { service, .. },
                ..
            } => Some(service.to_string()),
            _ => None,
        })
        .collect()
}

/// A tap on the robot in the 3D view, with the robot in `robot_state`: the outcome's
/// confirmation request and the services sent at once.
fn tap_robot(robot_state: &str) -> (Option<String>, Vec<String>, AppState) {
    let house = house_with_objects(ROBO);
    let objects = object_instances(&house, &Palette::blueprint_dark_placeholder());
    let mut app = AppState::new(OrbitCamera::framing(house_bounds(&house).unwrap()));
    app.set_scene(&house, &objects);
    let (server, client) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), IN_PROC_CAPACITY);
    server
        .send(ServerMsg::ConnectionState(ConnectionState::Connected))
        .unwrap();
    server
        .send(ServerMsg::Snapshot {
            entities: vec![(
                eref("vacuum.robo"),
                state(robot_state, &[("friendly_name", "Robo")]),
            )],
        })
        .unwrap();
    app.on_server_msgs(&client, 0);
    let vp = Vec2::new(800.0, 600.0);
    let px = project(app.camera.view_proj(vp), Vec3::new(2.5, 2.0, 0.3), vp).unwrap();
    let out = app.on_gesture(Gesture::Tap(px), vp, &client, 10);
    let mut sent = Vec::new();
    while let Some(m) = server.try_recv() {
        sent.push(m);
    }
    (
        out.confirm.map(|o| o.as_str().to_owned()),
        services(&sent),
        app,
    )
}

#[test]
fn a_tap_on_a_docked_robot_asks_before_it_starts() {
    let (confirm, sent, _) = tap_robot("docked");
    assert_eq!(confirm.as_deref(), Some("robo"));
    assert!(sent.is_empty(), "nothing starts before OK: {sent:?}");
    let (confirm, _, _) = tap_robot("idle");
    assert_eq!(confirm.as_deref(), Some("robo"));
}

#[test]
fn a_tap_on_a_cleaning_robot_pauses_at_once() {
    let (confirm, sent, _) = tap_robot("cleaning");
    assert_eq!(confirm, None);
    assert_eq!(sent, ["pause"]);
}

fn robot_shell() -> (
    floorlight_ui::app::shell::Shell,
    floorlight_core::ServerEnd,
    FakeHost,
) {
    let robo = (
        eref("vacuum.robo"),
        state("docked", &[("friendly_name", "Robo")]),
    );
    let (mut shell, server, mut host) =
        shell_with(house_with_objects(ROBO), (1280, 800), vec![robo], "en");
    shell.ui.confirm = Some("robo".into());
    settle(&mut shell, &mut host);
    drain(&server);
    (shell, server, host)
}

/// The dialog names the robot and the action; OK starts it, Cancel does not.
#[test]
fn the_dialog_starts_the_robot_only_after_ok() {
    let (mut shell, server, mut host) = robot_shell();
    let out = shell.ui_pass_for_test(48, &mut host);
    assert!(
        texts(&out).iter().any(|t| t == "Robo: Start?"),
        "{:?}",
        texts(&out)
    );
    let ok = text_pos(&out, "OK").expect("OK button");
    tap(&mut shell, &mut host, ok, 64);
    shell.ui_pass_for_test(120, &mut host);
    assert_eq!(services(&drain(&server)), ["start"]);
    assert!(shell.ui.confirm.is_none());

    let (mut shell, server, mut host) = robot_shell();
    let out = shell.ui_pass_for_test(48, &mut host);
    let cancel = text_pos(&out, "Cancel").expect("Cancel button");
    tap(&mut shell, &mut host, cancel, 64);
    shell.ui_pass_for_test(120, &mut host);
    assert!(services(&drain(&server)).is_empty());
}
