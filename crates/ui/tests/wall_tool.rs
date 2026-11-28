//! The wall tool (P2.2.2): click-click polylines, snapping, typed lengths, finish.

use floorlight_house::edit::{EditCommand, INTERIOR_THICKNESS, WallPoint};
use floorlight_house::snap::SnapOpts;
use floorlight_house::{FloorId, NodeId, from_ron_str};
use floorlight_ui::editor::tools::WallTool;
use glam::Vec2;

fn floor() -> floorlight_house::Floor {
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

fn points(cmd: &EditCommand) -> &[WallPoint] {
    let EditCommand::AddWallChain { points, .. } = cmd else {
        panic!("{cmd:?}")
    };
    points
}

#[test]
fn click_click_finish() {
    let f = floor();
    let mut t = WallTool::default();
    assert_eq!(t.thickness, INTERIOR_THICKNESS);
    assert_eq!(INTERIOR_THICKNESS, 0.115);
    t.click(&f, Vec2::new(5.03, 0.02), OPTS); // n2
    t.click(&f, Vec2::new(7.01, 0.04), OPTS); // grid
    t.click(&f, Vec2::new(7.02, 2.03), OPTS);
    let cmd = t.finish(&FloorId::from("eg")).expect("three points");
    assert_eq!(
        points(&cmd),
        &[
            WallPoint::Node(NodeId::from("n2")),
            WallPoint::New(7.0, 0.0),
            WallPoint::New(7.0, 2.0),
        ]
    );
    assert!(t.points.is_empty(), "finishing resets the tool");
}

#[test]
fn a_single_point_is_no_wall() {
    let f = floor();
    let mut t = WallTool::default();
    t.click(&f, Vec2::new(8.0, 8.0), OPTS);
    assert!(t.finish(&FloorId::from("eg")).is_none());
    assert!(t.points.is_empty());
}

#[test]
fn typed_length_sets_the_segment() {
    let f = floor();
    let mut t = WallTool::default();
    t.click(&f, Vec2::new(8.0, 8.0), OPTS);
    for c in "2.5".chars() {
        t.type_char(c);
    }
    assert_eq!(t.typed, "2.5");
    // the cursor only gives the direction (+x)
    t.enter(&f, Vec2::new(9.17, 8.0), OPTS);
    assert_eq!(t.typed, "");
    assert_eq!(t.points.len(), 2);
    assert!(t.points[1].1.distance(Vec2::new(10.5, 8.0)) < 1e-5);
    // garbage is ignored
    t.type_char('x');
    assert_eq!(t.typed, "");
}

#[test]
fn preview_shows_the_live_length() {
    let f = floor();
    let mut t = WallTool::default();
    t.click(&f, Vec2::new(8.0, 8.0), OPTS);
    let (from, to) = t.preview(&f, Vec2::new(8.0, 10.04), OPTS).unwrap();
    assert_eq!(from, Vec2::new(8.0, 8.0));
    assert!((from.distance(to) - 2.0).abs() < 1e-4);
}
