//! The placement ghost (P8.12.1, plan decision D37): the chosen object, door or window
//! follows the pointer before the click, snapped exactly like the click.

use floorlight_house::edit::EditCommand;
use floorlight_house::{ObjectKind, WallId, from_ron_str};
use floorlight_ui::editor::tools::Tool;
use floorlight_ui::editor::{Editor, Ghost};
use glam::Vec2;

const VP: Vec2 = Vec2::new(800.0, 600.0);

fn house() -> floorlight_house::House {
    from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap()
}

#[test]
fn ghost_follows_pointer_snapped() {
    let h = house();
    let mut e = Editor::new(&h, VP);
    assert_eq!(e.ghost(&h, VP), None, "no tool, no ghost");
    e.tool = Tool::Object;
    e.object_kind = ObjectKind::Preset("sofa_3".into());
    assert_eq!(e.ghost(&h, VP), None, "no pointer, no ghost");
    e.hover = Some(e.plan.floor_to_screen(Vec2::new(1.23, 0.48), VP));
    let Some(Ghost::Object { at, size, .. }) = e.ghost(&h, VP) else {
        panic!("an object ghost")
    };
    assert!(at.distance(Vec2::new(1.2, 0.5)) < 1e-4, "{at}");
    let preset = floorlight_house::presets::preset("sofa_3").unwrap();
    assert_eq!(
        size,
        Vec2::new(preset.default_size.0, preset.default_size.1)
    );
    // without snapping it sits under the pointer (at 1 cm)
    e.snap_enabled = false;
    let Some(Ghost::Object { at, .. }) = e.ghost(&h, VP) else {
        panic!()
    };
    assert!(at.distance(Vec2::new(1.23, 0.48)) < 0.011, "{at}");
}

#[test]
fn ghost_opening_snaps_to_nearest_wall() {
    let h = house();
    let mut e = Editor::new(&h, VP);
    e.tool = Tool::Window;
    // a point just inside wall w3 (the north wall, y = 4)
    e.hover = Some(e.plan.floor_to_screen(Vec2::new(2.5, 3.95), VP));
    let Some(Ghost::Opening {
        wall,
        offset,
        width,
    }) = e.ghost(&h, VP)
    else {
        panic!("an opening ghost")
    };
    assert_eq!(wall, WallId::from("w3"));
    assert_eq!(width, floorlight_house::edit::WINDOW_DEFAULT.0);
    assert!(offset > 0.0);
    // far from every wall: no ghost
    e.hover = Some(e.plan.floor_to_screen(Vec2::new(2.5, 2.0), VP));
    assert_eq!(e.ghost(&h, VP), None);
}

#[test]
fn esc_drops_ghost() {
    let h = house();
    let mut e = Editor::new(&h, VP);
    e.tool = Tool::Door;
    e.hover = Some(e.plan.floor_to_screen(Vec2::new(2.5, 3.95), VP));
    assert!(e.ghost(&h, VP).is_some());
    assert!(e.drop_placement(), "a placement tool was active");
    assert_eq!(e.tool, Tool::Select);
    assert_eq!(e.ghost(&h, VP), None);
    assert!(!e.drop_placement(), "nothing to drop");
}

#[test]
fn click_places_where_ghost_was() {
    let h = house();
    let mut e = Editor::new(&h, VP);
    e.tool = Tool::Object;
    e.object_kind = ObjectKind::Preset("armchair".into());
    let px = e.plan.floor_to_screen(Vec2::new(3.37, 1.12), VP);
    e.hover = Some(px);
    let Some(Ghost::Object { at, .. }) = e.ghost(&h, VP) else {
        panic!()
    };
    let Some(EditCommand::AddObject { object, .. }) = e.place_object(&h, px, VP) else {
        panic!()
    };
    assert_eq!((object.pos.0, object.pos.1), (at.x, at.y));
    // the same for a door
    e.tool = Tool::Door;
    let px = e.plan.floor_to_screen(Vec2::new(2.2, 3.95), VP);
    e.hover = Some(px);
    let Some(Ghost::Opening { wall, offset, .. }) = e.ghost(&h, VP) else {
        panic!()
    };
    let Some(EditCommand::AddOpening {
        wall: w, opening, ..
    }) = e.place_opening(&h, px, VP)
    else {
        panic!()
    };
    assert_eq!((w, opening.offset), (wall, offset));
}
