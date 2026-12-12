//! Object transforms in the plan (P2.2.6): move with grid snap, rotate in 15° steps,
//! scale by corners; every value at 1 cm precision.

use floorlight_house::edit::{EditCommand, Hit};
use floorlight_house::{ObjectId, ObjectKind, from_ron_str};
use floorlight_ui::editor::Editor;
use floorlight_ui::editor::gizmo::{GizmoHandle, round_cm, snap_yaw};
use floorlight_ui::editor::tools::Tool;
use glam::Vec2;

const VP: Vec2 = Vec2::new(800.0, 600.0);

fn house() -> floorlight_house::House {
    from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap()
}

#[test]
fn values_round_to_cm() {
    assert_eq!(round_cm(1.23456), 1.23);
    assert_eq!(round_cm(-0.005), -0.01);
    assert_eq!(round_cm(2.0), 2.0);
}

#[test]
fn rotate_snaps_to_15() {
    assert_eq!(snap_yaw(37.0, true), 30.0);
    assert_eq!(snap_yaw(38.0, true), 45.0);
    assert_eq!(snap_yaw(-10.0, true), 345.0);
    assert_eq!(snap_yaw(37.25, false), 37.25);
}

fn sofa_px(e: &Editor) -> Vec2 {
    // the sofa sits at (2.0, 3.3), 2.2 × 0.9
    e.plan.floor_to_screen(Vec2::new(2.0, 3.3), VP)
}

#[test]
fn moving_an_object_snaps_to_the_grid_in_one_edit() {
    let h = house();
    let mut e = Editor::new(&h, VP);
    e.select_at(&h, sofa_px(&e), VP);
    assert_eq!(e.selection, Some(Hit::Object(ObjectId::from("sofa"))));
    let start = sofa_px(&e);
    let to = e.plan.floor_to_screen(Vec2::new(3.04, 3.27), VP);
    assert!(e.drag_object(&h, start, to, VP));
    let Some(EditCommand::SetObjectTransform { pos, yaw, size, .. }) = e.end_object_drag(&h) else {
        panic!("one edit")
    };
    assert_eq!((pos.0, pos.1), (3.0, 3.3), "grid 10 cm");
    assert_eq!((yaw, size), (0.0, (2.2, 0.9, 0.8)));
}

#[test]
fn the_rotate_handle_turns_in_15_degree_steps() {
    let h = house();
    let mut e = Editor::new(&h, VP);
    e.select_at(&h, sofa_px(&e), VP);
    let handle = e
        .gizmo_handle_px(&h, GizmoHandle::Rotate, VP)
        .expect("a rotate handle");
    // drag the handle to 50° around the centre
    let c = Vec2::new(2.0, 3.3);
    let target = c + Vec2::from_angle(50f32.to_radians()) * 2.0;
    let to = e.plan.floor_to_screen(target, VP);
    assert!(e.drag_object(&h, handle, to, VP));
    let Some(EditCommand::SetObjectTransform { yaw, pos, .. }) = e.end_object_drag(&h) else {
        panic!("one edit")
    };
    assert_eq!(yaw, 45.0);
    assert_eq!((pos.0, pos.1), (2.0, 3.3), "rotating does not move");
}

#[test]
fn a_corner_handle_scales_x_and_y() {
    let h = house();
    let mut e = Editor::new(&h, VP);
    e.select_at(&h, sofa_px(&e), VP);
    let corner = e.gizmo_handle_px(&h, GizmoHandle::Corner, VP).unwrap();
    // the +x/+y corner is at (3.1, 3.75); drag it to (3.5, 4.05)
    let to = e.plan.floor_to_screen(Vec2::new(3.5, 4.05), VP);
    assert!(e.drag_object(&h, corner, to, VP));
    let Some(EditCommand::SetObjectTransform { size, pos, .. }) = e.end_object_drag(&h) else {
        panic!("one edit")
    };
    assert_eq!(
        (size.0, size.1),
        (2.6, 1.2),
        "the opposite corner stays put"
    );
    assert_eq!((pos.0, pos.1), (2.2, 3.45));
}

#[test]
fn the_object_tool_places_the_chosen_kind() {
    let h = house();
    let mut e = Editor::new(&h, VP);
    e.tool = Tool::Object;
    e.object_kind = ObjectKind::Preset("tv".into());
    let at = e.plan.floor_to_screen(Vec2::new(1.23, 0.48), VP);
    let Some(EditCommand::AddObject { object, .. }) = e.place_object(&h, at, VP) else {
        panic!("an object")
    };
    assert_eq!(object.kind, ObjectKind::Preset("tv".into()));
    assert_eq!((object.pos.0, object.pos.1), (1.2, 0.5));
}

#[test]
fn an_led_strip_is_redrawn_with_the_wall_snapping() {
    let mut h = house();
    let mut e = Editor::new(&h, VP);
    e.tool = Tool::Object;
    e.object_kind = ObjectKind::Lamp(floorlight_house::LampKind::LedStrip);
    let at = e.plan.floor_to_screen(Vec2::new(1.0, 1.0), VP);
    let Some(EditCommand::AddObject { object, .. }) = e.place_object(&h, at, VP) else {
        panic!()
    };
    let id = object.id.clone();
    h.floors[0].objects.push(*object);
    e.redraw_strip(id.clone());
    assert_eq!(e.tool, Tool::Wall);
    let f = h.floors[0].clone();
    let opts = e.snap_opts();
    e.wall.click(&f, Vec2::new(0.52, 3.6), opts);
    e.wall.click(&f, Vec2::new(4.48, 3.6), opts);
    let Some(EditCommand::SetObjectPoints {
        id: got, points, ..
    }) = e.finish_chain(&h)
    else {
        panic!("the strip gets the polyline, no walls are drawn")
    };
    assert_eq!(got, id);
    assert_eq!(points, vec![(0.5, 3.6), (4.5, 3.6)]);
    assert_eq!(e.tool, Tool::Select);
    // without a strip, finishing makes walls
    e.tool = Tool::Wall;
    e.wall.click(&f, Vec2::new(8.0, 8.0), opts);
    e.wall.click(&f, Vec2::new(9.0, 8.0), opts);
    assert!(matches!(
        e.finish_chain(&h),
        Some(EditCommand::AddWallChain { .. })
    ));
}
