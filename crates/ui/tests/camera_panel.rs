//! 1.3 cameras: a tap on a camera opens its panel, which asks the core host for a
//! snapshot at once and every 10 s while it stays open, shows the picture, and asks for
//! nothing once it closes.

mod common;

use common::*;
use floorlight_protocol::{ClientMsg, ServerMsg};

const CAM: &str = r#"                Object(id: "cam", kind: Camera, pos: (4.5, 0.5, 2.2), yaw: 45.0, size: (0.12, 0.12, 0.12), entity: Some(Entity("camera.door")), fov: Some(Fov(h_deg: 90.0, range_m: 5.0))),"#;

fn asks(server: &floorlight_core::ServerEnd) -> usize {
    drain(server)
        .into_iter()
        .filter(|m| matches!(m, ClientMsg::GetCameraSnapshot { entity } if entity.id.as_str() == "camera.door"))
        .count()
}

#[test]
fn camera_panel_refreshes_every_ten_seconds_while_open() {
    let entities = vec![(
        eref("camera.door"),
        state("idle", &[("friendly_name", "Door")]),
    )];
    let (mut shell, server, mut host) =
        shell_with(house_with_objects(CAM), (1280, 800), entities, "en");
    settle(&mut shell, &mut host);
    drain(&server);
    assert_eq!(shell.next_wake_ms(), None, "idle: no wake-ups");
    shell.ui.panel = Some(floorlight_ui::DetailPanel::new("cam".into()));
    for t in (100..=400).step_by(50) {
        shell.ui_pass_for_test(t, &mut host);
    }
    assert_eq!(asks(&server), 1, "asked once when it opened");
    let out = shell.ui_pass_for_test(450, &mut host);
    assert!(
        texts(&out)
            .iter()
            .any(|t| t.starts_with("Loading the picture")),
        "{:?}",
        texts(&out)
    );
    server
        .send(ServerMsg::CameraSnapshot {
            entity: eref("camera.door"),
            size: (4, 2),
            rgb: vec![128; 24],
            taken_ms: 1_800_000_000_000,
        })
        .unwrap();
    shell.wake(500, &mut host);
    shell.ui_pass_for_test(520, &mut host);
    assert!(shell.ui.cameras.picture(&eref("camera.door")).is_some());
    // the next ask is due 10 s after the first
    let due = shell.next_wake_ms().expect("a refresh is planned");
    assert!((10_100..=10_400).contains(&due), "{due}");
    shell.timer(due, &mut host);
    assert_eq!(asks(&server), 1);
    // closed: no more asks, no more wake-ups for it
    shell.ui.panel = None;
    shell.ui_pass_for_test(due + 50, &mut host);
    shell.timer(due + 20_000, &mut host);
    assert_eq!(asks(&server), 0);
    assert!(shell.next_wake_ms().is_none_or(|t| t > due + 20_000));
}
