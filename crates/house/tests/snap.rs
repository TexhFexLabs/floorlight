//! Snapping while drawing walls (P2.2.2): endpoint, point on a wall, right angle, 15°
//! steps, grid; Alt disables it.

use floorlight_house::snap::{ANGLE_STEP_DEG, Snap, SnapKind, SnapOpts, SnapPrev, snap};
use floorlight_house::*;
use glam::Vec2;

fn floor() -> Floor {
    from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
        .unwrap()
        .floors
        .remove(0)
}

const OPTS: SnapOpts = SnapOpts {
    radius_m: 0.12,
    grid_m: 0.10,
    enabled: true,
};

fn polar(from: Vec2, deg: f32, len: f32) -> Vec2 {
    from + Vec2::from_angle(deg.to_radians()) * len
}

#[test]
fn endpoint_beats_wall() {
    let f = floor();
    // 5 cm from n1 (0, 0) and 3 cm from wall w1 (y = 0)
    let s = snap(&f, Vec2::new(0.04, 0.03), None, OPTS);
    assert_eq!(s.kind, SnapKind::Endpoint(NodeId::from("n1")));
    assert_eq!(s.pos, Vec2::ZERO);
}

#[test]
fn point_on_wall() {
    let f = floor();
    let s = snap(&f, Vec2::new(2.43, 0.05), None, OPTS);
    let SnapKind::OnWall(w, t) = &s.kind else {
        panic!("{s:?}")
    };
    assert_eq!(w, &WallId::from("w1"));
    assert!((t - 2.43 / 5.0).abs() < 1e-4);
    assert!(s.pos.distance(Vec2::new(2.43, 0.0)) < 1e-5);
}

#[test]
fn right_angle_then_15_degree_steps() {
    let mut f = floor();
    f.walls.clear();
    f.nodes.clear();
    let prev = SnapPrev {
        from: Vec2::new(10.0, 10.0),
        dir: Some(Vec2::X),
    };
    // 88° from the previous direction: a right angle
    let s = snap(&f, polar(prev.from, 88.0, 2.0), Some(prev), OPTS);
    assert_eq!(s.kind, SnapKind::RightAngle);
    assert!((s.pos - prev.from).normalize().dot(Vec2::Y) > 0.9999);
    // 31°: the 30° step
    let s = snap(&f, polar(prev.from, 31.0, 2.0), Some(prev), OPTS);
    assert_eq!(s.kind, SnapKind::Angle(30.0));
    assert_eq!(ANGLE_STEP_DEG, 15.0);
    let d = (s.pos - prev.from).normalize();
    assert!((d.y.atan2(d.x).to_degrees() - 30.0).abs() < 1e-3);
    // snapped lengths are whole grid steps
    let len = s.pos.distance(prev.from);
    assert!(((len / 0.1).round() * 0.1 - len).abs() < 1e-4, "{len}");
}

#[test]
fn grid_when_nothing_else_applies() {
    let mut f = floor();
    f.walls.clear();
    f.nodes.clear();
    let s = snap(&f, Vec2::new(1.234, 2.371), None, OPTS);
    assert_eq!(s.kind, SnapKind::Grid);
    assert!(s.pos.distance(Vec2::new(1.2, 2.4)) < 1e-5);
    // 37°: between steps (more than 3° from 30° and 45°), so the grid decides
    let prev = SnapPrev {
        from: Vec2::ZERO,
        dir: Some(Vec2::X),
    };
    let s = snap(&f, polar(Vec2::ZERO, 37.0, 3.0), Some(prev), OPTS);
    assert_eq!(s.kind, SnapKind::Grid);
}

#[test]
fn alt_disables_snapping() {
    let f = floor();
    let cursor = Vec2::new(0.04, 0.03);
    let s = snap(
        &f,
        cursor,
        None,
        SnapOpts {
            enabled: false,
            ..OPTS
        },
    );
    assert_eq!(
        s,
        Snap {
            pos: cursor,
            kind: SnapKind::Free
        }
    );
}
