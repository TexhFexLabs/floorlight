//! Presence: LD2450 radar targets and occupied rooms (P7.3.1, P7.3.2).

mod common;

use common::*;
use floorlight_ui::presence::{Presence, PresenceSensor, target_floor_xy};
use glam::Vec2;

fn sensor(yaw_deg: f32) -> PresenceSensor {
    PresenceSensor {
        floor: 0,
        origin: Vec2::new(2.0, 3.0),
        z: 0.05,
        yaw: yaw_deg.to_radians(),
        range_m: Some(6.0),
        half_fov: Some(60f32.to_radians()),
        targets: Vec::new(),
    }
}

fn near(a: Vec2, b: Vec2) -> bool {
    (a - b).length() < 1e-4
}

#[test]
fn target_maps_through_pose_and_yaw() {
    let p = target_floor_xy(&sensor(90.0), 0.0, 1000.0).unwrap();
    assert!(near(p, Vec2::new(1.0, 3.0)), "{p}");
    let p = target_floor_xy(&sensor(0.0), 500.0, 1000.0).unwrap();
    assert!(near(p, Vec2::new(2.5, 4.0)), "{p}");
}

#[test]
fn zero_target_is_absent() {
    assert!(target_floor_xy(&sensor(0.0), 0.0, 0.0).is_none());
}

#[test]
fn target_outside_range_or_fov_is_dropped() {
    assert!(
        target_floor_xy(&sensor(0.0), 0.0, 7000.0).is_none(),
        "beyond 6 m"
    );
    assert!(
        target_floor_xy(&sensor(0.0), 2000.0, 500.0).is_none(),
        "76° off axis"
    );
    assert!(
        target_floor_xy(&sensor(0.0), 0.0, -1000.0).is_none(),
        "behind"
    );
}

const RADAR: &str = r#"                Object(id: "radar", kind: Sensor(Presence), pos: (1.0, 1.0, 1.0), yaw: 0.0, size: (0.1, 0.1, 0.1), fov: Some(Fov(h_deg: 120.0, range_m: 6.0)), targets: [(Entity("sensor.ld_t1_x"), Entity("sensor.ld_t1_y")), (Entity("sensor.ld_t2_x"), Entity("sensor.ld_t2_y"))]),"#;

#[test]
fn markers_follow_the_replica() {
    let house = house_with_objects(RADAR);
    let mut presence = Presence::from_house(&house);
    let (shell, _s, _h) = shell_with(
        house,
        (800, 480),
        vec![
            (eref("sensor.ld_t1_x"), state("0", &[])),
            (eref("sensor.ld_t1_y"), state("1500", &[])),
            (eref("sensor.ld_t2_x"), state("0", &[])),
            (eref("sensor.ld_t2_y"), state("0", &[])),
        ],
        "en",
    );
    let markers = presence.markers(&shell.state.replica);
    assert_eq!(markers.len(), 1, "the second target is absent");
    assert!(
        near(markers[0].1.truncate(), Vec2::new(1.0, 2.5)),
        "{:?}",
        markers[0]
    );
}

#[test]
fn presence_entities_are_listed_for_the_redraw_policy() {
    let presence = Presence::from_house(&house_with_objects(RADAR));
    let ids: Vec<String> = presence
        .entities()
        .map(|(e, _, _)| e.id.0.to_string())
        .collect();
    assert_eq!(ids.len(), 4);
    assert!(ids.contains(&"sensor.ld_t2_y".to_owned()));
}

#[test]
fn ld2450_prefix_fills_three_targets() {
    use floorlight_ui::editor::gizmo::{ld2450_targets, radar_prefix_of};
    let t = ld2450_targets("sensor.hall_radar");
    assert_eq!(t.len(), 3);
    assert_eq!(&*t[2].1.0, "sensor.hall_radar_target_3_y");
    let house = house_with_objects(RADAR);
    let radar = house.floors[0]
        .objects
        .iter()
        .find(|o| o.id.as_str() == "radar")
        .unwrap();
    assert_eq!(
        radar_prefix_of(radar),
        "sensor.ld_t1_x",
        "no _target_ in the name: kept"
    );
}

#[test]
fn markers_do_not_rebuild_meshes() {
    let house = house_with_objects(RADAR);
    let (mut shell, server, mut host) = shell_with(
        house,
        (800, 480),
        vec![
            (eref("sensor.ld_t1_x"), state("0", &[])),
            (eref("sensor.ld_t1_y"), state("1500", &[])),
        ],
        "en",
    );
    settle(&mut shell, &mut host);
    let rev = shell.scene.rev;
    server
        .send(floorlight_protocol::ServerMsg::EntityDelta(vec![
            floorlight_protocol::EntityDiff::Add {
                id: eref("sensor.ld_t1_y"),
                state: state("2000", &[]),
            },
        ]))
        .unwrap();
    shell.wake(100, &mut host);
    shell.ui_pass_for_test(116, &mut host);
    assert_eq!(
        shell.scene.rev, rev,
        "a moving person never rebuilds the house"
    );
    assert!(host.redraws > 0, "but it is drawn");
}
