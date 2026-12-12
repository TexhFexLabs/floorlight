//! Editor state (P2.2.1): view switching, selection with a pixel tolerance, undo/redo.

use floorlight_house::edit::{EditCommand, Hit};
use floorlight_house::{FloorId, NodeId, from_ron_str};
use floorlight_ui::editor::{Editor, EditorView, GRID_M};
use glam::Vec2;

const VP: Vec2 = Vec2::new(800.0, 600.0);

fn house() -> floorlight_house::House {
    from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap()
}

#[test]
fn starts_in_plan_view_fitted_to_the_floor() {
    let h = house();
    let e = Editor::new(&h, VP);
    assert_eq!(e.view, EditorView::Plan);
    assert_eq!(e.grid_m, GRID_M);
    assert_eq!(GRID_M, 0.10);
    // the whole 5 × 4 m floor is on screen
    for corner in [Vec2::ZERO, Vec2::new(5.0, 4.0)] {
        let s = e.plan.floor_to_screen(corner, VP);
        assert!(
            s.x >= 0.0 && s.x <= VP.x && s.y >= 0.0 && s.y <= VP.y,
            "{s}"
        );
    }
}

#[test]
fn toggle_view() {
    let h = house();
    let mut e = Editor::new(&h, VP);
    e.toggle_view();
    assert_eq!(e.view, EditorView::Preview3d);
    e.toggle_view();
    assert_eq!(e.view, EditorView::Plan);
}

#[test]
fn select_uses_a_pixel_tolerance() {
    let h = house();
    let mut e = Editor::new(&h, VP);
    let n1 = e.plan.floor_to_screen(Vec2::ZERO, VP);
    e.select_at(&h, n1 + Vec2::new(8.0, 0.0), VP);
    assert_eq!(e.selection, Some(Hit::Node(NodeId::from("n1"))));
    e.select_at(&h, Vec2::new(-500.0, -500.0), VP);
    assert_eq!(e.selection, None, "a tap on nothing clears the selection");
}

#[test]
fn apply_undo_redo_and_errors() {
    let mut h = house();
    let original = h.clone();
    let mut e = Editor::new(&h, VP);
    let ok = EditCommand::MoveNode {
        floor: FloorId::from("eg"),
        node: NodeId::from("n3"),
        to: (5.5, 4.0),
    };
    assert_eq!(e.apply(&mut h, ok), Some(vec![FloorId::from("eg")]));
    assert_eq!(e.message, None);
    let bad = EditCommand::MoveNode {
        floor: FloorId::from("eg"),
        node: NodeId::from("n2"),
        to: (0.0, 0.0),
    };
    assert_eq!(e.apply(&mut h, bad), None);
    assert!(e.message.is_some(), "the error is shown");
    assert!(e.undo(&mut h).is_some());
    assert_eq!(h, original);
    assert!(e.redo(&mut h).is_some());
    assert_ne!(h, original);
}

#[test]
fn double_click_inside_a_region_asks_for_a_name() {
    let mut h = house();
    h.floors[0].rooms.clear();
    let mut e = Editor::new(&h, VP);
    let inside = e.plan.floor_to_screen(Vec2::new(2.5, 2.0), VP);
    e.double_click_room(&h, inside, VP);
    let prompt = e.room_prompt.as_ref().expect("a name prompt");
    assert_eq!(prompt.boundary.len(), 4);
    assert_eq!(prompt.name, "", "empty until the user types");
    assert_eq!(
        prompt.number, 1,
        "the default name is \"Room 1\" (localised by the shell)"
    );
    let cmd = e.confirm_room("Room 1").expect("an edit");
    let EditCommand::AddRoom { name, exterior, .. } = cmd else {
        panic!("{cmd:?}")
    };
    assert_eq!(name, "Room 1");
    assert!(exterior);
    assert!(e.room_prompt.is_none());
}

#[test]
fn double_click_in_an_open_region_shows_the_gaps() {
    let mut h = house();
    h.floors[0].rooms.clear();
    h.floors[0].walls.retain(|w| w.id.as_str() != "w4");
    let mut e = Editor::new(&h, VP);
    let inside = e.plan.floor_to_screen(Vec2::new(2.5, 2.0), VP);
    e.double_click_room(&h, inside, VP);
    assert!(e.room_prompt.is_none());
    assert!(e.message.is_some());
    let mut gaps: Vec<&str> = e.gaps.iter().map(NodeId::as_str).collect();
    gaps.sort_unstable();
    assert_eq!(gaps, ["n1", "n4"]);
}

#[test]
fn door_tool_places_on_walls_only() {
    use floorlight_ui::editor::tools::Tool;
    let h = house();
    let mut e = Editor::new(&h, VP);
    e.tool = Tool::Door;
    // on w3 (y = 4) at x = 2.5
    let on_wall = e.plan.floor_to_screen(Vec2::new(2.5, 4.0), VP);
    let cmd = e.place_opening(&h, on_wall, VP).expect("a door");
    let EditCommand::AddOpening { wall, opening, .. } = cmd else {
        panic!("{cmd:?}")
    };
    assert_eq!(wall.as_str(), "w3");
    assert!((opening.offset - 2.05).abs() < 1e-3, "{}", opening.offset);
    let middle = e.plan.floor_to_screen(Vec2::new(2.5, 2.0), VP);
    assert!(e.place_opening(&h, middle, VP).is_none());
    assert_eq!(e.message.as_deref(), Some("opening-needs-wall"));
}

#[test]
fn dragging_the_selected_opening_is_one_edit() {
    let h = house();
    let mut e = Editor::new(&h, VP);
    let door = e.plan.floor_to_screen(Vec2::new(1.0, 0.0), VP);
    e.select_at(&h, door, VP);
    assert!(matches!(e.selection, Some(Hit::Opening(..))));
    let to = e.plan.floor_to_screen(Vec2::new(3.0, 0.0), VP);
    assert!(e.drag_opening(&h, door, to, VP));
    let cmd = e.end_drag(&h).expect("one edit");
    let EditCommand::SetOpening { patch, .. } = cmd else {
        panic!("{cmd:?}")
    };
    assert!((patch.offset.unwrap() - 2.55).abs() < 1e-3);
    assert!(e.end_drag(&h).is_none());
    // a drag that starts elsewhere pans instead
    let elsewhere = e.plan.floor_to_screen(Vec2::new(2.5, 2.0), VP);
    assert!(!e.drag_opening(&h, elsewhere, to, VP));
}

#[test]
fn edits_mark_the_house_unsaved() {
    let mut h = house();
    let mut e = Editor::new(&h, VP);
    assert!(!e.dirty);
    e.apply(
        &mut h,
        EditCommand::MoveNode {
            floor: FloorId::from("eg"),
            node: NodeId::from("n3"),
            to: (5.2, 4.0),
        },
    );
    assert!(e.dirty);
    e.dirty = false; // saved
    e.undo(&mut h);
    assert!(e.dirty, "an undo is an unsaved change too");
}

#[test]
fn touch_scope_allows_only_moving_and_assigning() {
    use floorlight_house::edit::EntityTarget;
    use floorlight_house::{Entity, ObjectId};
    use floorlight_ui::editor::EditorScope;
    let mut h = house();
    let original = h.clone();
    let mut e = Editor::new(&h, VP);
    e.scope = EditorScope::Touch;
    let wall = EditCommand::MoveNode {
        floor: FloorId::from("eg"),
        node: NodeId::from("n3"),
        to: (5.2, 4.0),
    };
    assert_eq!(e.apply(&mut h, wall), None);
    assert_eq!(e.message.as_deref(), Some("not allowed: touch-scope"));
    assert_eq!(h, original);
    // resizing is not allowed either
    let resize = EditCommand::SetObjectTransform {
        floor: FloorId::from("eg"),
        id: ObjectId::from("sofa"),
        pos: (2.0, 3.3, 0.0),
        yaw: 0.0,
        size: (3.0, 0.9, 0.8),
    };
    assert_eq!(e.apply(&mut h, resize), None);
    // moving, rotating and assigning are
    let mv = EditCommand::SetObjectTransform {
        floor: FloorId::from("eg"),
        id: ObjectId::from("sofa"),
        pos: (2.5, 3.0, 0.0),
        yaw: 90.0,
        size: (2.2, 0.9, 0.8),
    };
    assert!(e.apply(&mut h, mv).is_some());
    let assign = EditCommand::SetEntity {
        floor: FloorId::from("eg"),
        target: EntityTarget::Object(ObjectId::from("sofa")),
        entity: Some(Entity("switch.x".into())),
    };
    assert!(e.apply(&mut h, assign).is_some());
}

/// P4.1.3: a double click inside an existing room opens its form, whose sensor buttons
/// open the picker for that climate slot (sensors only).
#[test]
fn double_click_in_a_room_opens_its_climate_form() {
    use floorlight_house::edit::{ClimateSlot, EntityTarget};
    use floorlight_ui::editor::picker::{Target, accepts};
    let mut h = house();
    let mut e = Editor::new(&h, VP);
    let px = e.plan.floor_to_screen(Vec2::new(2.5, 2.0), VP);
    e.double_click_room(&h, px, VP);
    assert!(e.room_prompt.is_none(), "no second room over the first");
    let form = e.room_form.as_ref().expect("the room form");
    assert_eq!(form.room.as_str(), "r1");
    e.choose_climate(ClimateSlot::Co2);
    let p = e.picker.as_ref().expect("the picker");
    assert_eq!(
        p.assign,
        EntityTarget::RoomClimate("r1".into(), ClimateSlot::Co2)
    );
    assert_eq!(p.target, Target::Climate(ClimateSlot::Co2));
    let ok = accepts(&p.target);
    assert!(ok("sensor") && !ok("light") && !ok("binary_sensor"));
    // clearing queues the edit
    e.clear_climate(ClimateSlot::Co2);
    let cmd = e.pending.pop().unwrap();
    assert!(e.apply(&mut h, cmd).is_some());
}

/// P4.1.1: the touch editor may set an object's overlay visibility too.
#[test]
fn overlay_visibility_is_allowed_in_the_touch_editor() {
    use floorlight_house::{ObjectId, OverlayVisibility};
    use floorlight_ui::editor::EditorScope;
    let mut h = house();
    let mut e = Editor::new(&h, VP);
    e.scope = EditorScope::Touch;
    let cmd = EditCommand::SetOverlay {
        floor: FloorId::from("eg"),
        id: ObjectId::from("sofa"),
        visibility: OverlayVisibility::Never,
    };
    assert!(e.apply(&mut h, cmd).is_some());
}

/// P4.3.1: binding a station by device takes every entity of the device; the shown
/// values keep the user's order.
#[test]
fn station_form_binds_a_device() {
    use floorlight_house::{ObjectId, ObjectKind, SensorKind};
    use floorlight_protocol::{EntityInfo, EntityRef, SourceId};
    use floorlight_ui::editor::station_form::StationForm;
    let mut h = house();
    let obj = floorlight_house::edit::new_object(
        &h,
        0,
        ObjectKind::Sensor(SensorKind::Station),
        (-2.0, -2.0),
    );
    let id: ObjectId = obj.id.clone();
    let mut e = Editor::new(&h, VP);
    assert!(
        e.apply(
            &mut h,
            EditCommand::AddObject {
                floor: FloorId::from("eg"),
                object: Box::new(obj)
            }
        )
        .is_some()
    );
    let info = |eid: &str, name: &str| EntityInfo {
        id: EntityRef::new(SourceId(0), eid),
        name: name.into(),
        device: Some("Garden".into()),
        device_id: Some("dev1".into()),
        platform: None,
        category: None,
        hidden: false,
        area: None,
    };
    let list = vec![info("sensor.wind", "Wind"), info("sensor.temp", "Temp")];
    let mut form = StationForm::new(FloorId::from("eg"), id.clone(), None);
    form.choose_device(&list, "dev1");
    assert_eq!(form.entities.len(), 2);
    // the user shows wind first, then temperature
    form.toggle_shown(&EntityRef::new(SourceId(0), "sensor.wind"));
    form.toggle_shown(&EntityRef::new(SourceId(0), "sensor.temp"));
    let cmd = form.command();
    assert!(e.apply(&mut h, cmd).is_some());
    let o = h.floors[0].objects.iter().find(|o| o.id == id).unwrap();
    let b = o.station.as_ref().unwrap();
    assert_eq!(b.device.as_deref(), Some("dev1"));
    let shown: Vec<_> = b.shown.iter().map(|e| e.0.as_ref()).collect();
    assert_eq!(shown, ["sensor.wind", "sensor.temp"]);
    // move temperature up
    let mut form = StationForm::new(FloorId::from("eg"), id.clone(), Some(b.clone()));
    form.move_up(1);
    assert_eq!(form.shown[0].id.as_str(), "sensor.temp");
}

/// P7.3.2: the room form binds an occupancy sensor (binary sensors only).
#[test]
fn room_form_binds_an_occupancy_sensor() {
    use floorlight_house::edit::EntityTarget;
    use floorlight_ui::editor::picker::{Target, accepts};
    let mut h = house();
    let mut e = Editor::new(&h, VP);
    let px = e.plan.floor_to_screen(Vec2::new(2.5, 2.0), VP);
    e.double_click_room(&h, px, VP);
    e.choose_occupancy();
    let p = e.picker.as_ref().expect("the picker");
    assert_eq!(p.assign, EntityTarget::RoomOccupancy("r1".into()));
    assert_eq!(p.target, Target::Occupancy);
    let ok = accepts(&p.target);
    assert!(ok("binary_sensor") && !ok("sensor"));
    let set = EditCommand::SetEntity {
        floor: FloorId::from("eg"),
        target: EntityTarget::RoomOccupancy("r1".into()),
        entity: Some(floorlight_house::Entity("binary_sensor.fp2_living".into())),
    };
    assert!(e.apply(&mut h, set).is_some());
    assert_eq!(
        h.floors[0].rooms[0].occupancy,
        Some(floorlight_house::Entity("binary_sensor.fp2_living".into()))
    );
}
