//! The wall view (P7.6.2): drag logic and the undoable edit.

use floorlight_house::OpeningKind;
use floorlight_ui::editor::elevation::{Grip, MIN_OPENING_M, Rect, drag, patch};

const WINDOW: Rect = Rect {
    offset: 1.0,
    width: 1.0,
    sill: 0.9,
    height: 1.2,
};

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn drag_opening_changes_offset_within_wall() {
    let r = drag(WINDOW, OpeningKind::Window, Grip::Body, 0.52, 0.0, 4.0, 2.5);
    assert!(near(r.offset, 1.5), "snapped to 5 cm: {}", r.offset);
    let r = drag(WINDOW, OpeningKind::Window, Grip::Body, 10.0, 0.0, 4.0, 2.5);
    assert!(near(r.offset, 3.0), "stops at the wall end: {}", r.offset);
    let r = drag(
        WINDOW,
        OpeningKind::Window,
        Grip::Body,
        -10.0,
        0.0,
        4.0,
        2.5,
    );
    assert!(near(r.offset, 0.0));
}

#[test]
fn drag_sill_clamped_to_wall_height() {
    let r = drag(WINDOW, OpeningKind::Window, Grip::Body, 0.0, 5.0, 4.0, 2.5);
    assert!(
        near(r.sill, 1.3),
        "top of the window at the wall top: {}",
        r.sill
    );
    let r = drag(WINDOW, OpeningKind::Window, Grip::Body, 0.0, -5.0, 4.0, 2.5);
    assert!(near(r.sill, 0.0));
    let door = Rect {
        sill: 0.0,
        ..WINDOW
    };
    let r = drag(door, OpeningKind::Door, Grip::Body, 0.0, 1.0, 4.0, 2.5);
    assert!(near(r.sill, 0.0), "a door stays on the floor");
}

#[test]
fn edges_resize_within_limits() {
    let r = drag(WINDOW, OpeningKind::Window, Grip::Right, 5.0, 0.0, 4.0, 2.5);
    assert!(near(r.width, 3.0), "to the wall end: {}", r.width);
    let r = drag(
        WINDOW,
        OpeningKind::Window,
        Grip::Right,
        -5.0,
        0.0,
        4.0,
        2.5,
    );
    assert!(near(r.width, MIN_OPENING_M));
    let r = drag(WINDOW, OpeningKind::Window, Grip::Top, 0.0, 5.0, 4.0, 2.5);
    assert!(near(r.height, 1.6), "to the wall top: {}", r.height);
}

#[test]
fn elevation_edit_is_undoable() {
    use floorlight_house::edit::{EditCommand, EditStack};
    let mut h =
        floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
            .unwrap();
    let f = &h.floors[0];
    let (wall, o) = f
        .walls
        .iter()
        .find_map(|w| w.openings.first().map(|o| (w.id.clone(), o.clone())))
        .expect("minimal.ron has an opening");
    let before = Rect::of(&o);
    let after = Rect {
        offset: before.offset + 0.1,
        ..before
    };
    assert!(patch(before, before).is_none(), "no change, no edit");
    let p = patch(before, after).unwrap();
    assert_eq!(p.width, None, "only what changed");
    let mut stack = EditStack::new(10);
    let floor = h.floors[0].id.clone();
    stack
        .apply(
            &mut h,
            EditCommand::SetOpening {
                floor,
                wall: wall.clone(),
                id: o.id.clone(),
                patch: p,
            },
        )
        .unwrap();
    let moved = h.floors[0]
        .walls
        .iter()
        .find(|w| w.id == wall)
        .unwrap()
        .openings[0]
        .offset;
    assert!(near(moved, before.offset + 0.1));
    stack.undo(&mut h);
    let back = h.floors[0]
        .walls
        .iter()
        .find(|w| w.id == wall)
        .unwrap()
        .openings[0]
        .offset;
    assert!(near(back, before.offset));
}
