//! The openings tool (P2.2.4): place, move, edit and delete doors and windows; invalid
//! positions are rejected and leave the house unchanged.

use floorlight_house::edit::{
    EditCommand, EditError, EditStack, Hit, OpeningPatch, UNDO_DEPTH, hit_test, new_opening,
    opening_offset_at,
};
use floorlight_house::*;
use glam::Vec2;

fn minimal() -> House {
    from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap()
}

fn eg() -> FloorId {
    FloorId::from("eg")
}

fn w(id: &str) -> WallId {
    WallId::from(id)
}

#[test]
fn add_door_defaults() {
    let mut h = minimal();
    let mut s = EditStack::new(UNDO_DEPTH);
    let door = new_opening(&h.floors[0], OpeningKind::Door, 2.5);
    assert_eq!((door.width, door.height, door.sill), (0.9, 2.1, 0.0));
    let window = new_opening(&h.floors[0], OpeningKind::Window, 0.0);
    assert_eq!((window.width, window.height, window.sill), (1.0, 1.2, 0.9));
    assert_ne!(door.id, OpeningId::from("d1"), "a fresh id");
    s.apply(
        &mut h,
        EditCommand::AddOpening {
            floor: eg(),
            wall: w("w3"),
            opening: door.clone(),
        },
    )
    .unwrap();
    assert_eq!(h.floors[0].walls[2].openings, vec![door]);
    build_geometry(&h).unwrap();
}

#[test]
fn offset_follows_the_cursor_and_stays_inside() {
    let h = minimal();
    let f = &h.floors[0];
    // w3 runs (5,4) → (0,4); a 0.9 m door centred under x = 2.0 starts 2.55 m from n3
    let off = opening_offset_at(f, &w("w3"), Vec2::new(2.0, 4.1), 0.9).unwrap();
    assert!((off - 2.55).abs() < 1e-4, "{off}");
    // near the end it is clamped to the wall's clear span (minus the join)
    let off = opening_offset_at(f, &w("w3"), Vec2::new(-3.0, 4.0), 0.9).unwrap();
    let len = 5.0;
    assert!(off + 0.9 <= len && off >= 0.0, "{off}");
}

#[test]
fn drag_moves_offset_in_one_step() {
    let mut h = minimal();
    let mut s = EditStack::new(UNDO_DEPTH);
    s.apply(
        &mut h,
        EditCommand::SetOpening {
            floor: eg(),
            wall: w("w1"),
            id: OpeningId::from("d1"),
            patch: OpeningPatch {
                offset: Some(3.0),
                hinge: Some(Hinge::Right),
                contact: Some(Some(Entity("binary_sensor.front".into()))),
                ..OpeningPatch::default()
            },
        },
    )
    .unwrap();
    let d = &h.floors[0].walls[0].openings[0];
    assert_eq!((d.offset, d.hinge), (3.0, Hinge::Right));
    assert_eq!(d.contact, Some(Entity("binary_sensor.front".into())));
    s.undo(&mut h);
    assert_eq!(h, minimal());
}

/// F7: a window becomes a double casement window and back (one undo step).
#[test]
fn window_kind_switches_to_double() {
    let mut h = minimal();
    let mut s = EditStack::new(UNDO_DEPTH);
    s.apply(
        &mut h,
        EditCommand::SetOpening {
            floor: eg(),
            wall: w("w2"),
            id: OpeningId::from("win1"),
            patch: OpeningPatch {
                kind: Some(OpeningKind::DoubleWindow),
                ..OpeningPatch::default()
            },
        },
    )
    .unwrap();
    assert_eq!(
        h.floors[0].walls[1].openings[0].kind,
        OpeningKind::DoubleWindow
    );
    build_geometry(&h).unwrap();
    let back = to_ron_string(&h);
    assert!(back.contains("kind: DoubleWindow"), "{back}");
    assert_eq!(from_ron_str(&back).unwrap(), h);
    s.undo(&mut h);
    assert_eq!(h, minimal());
    // a new double window gets its own defaults
    let o = new_opening(&h.floors[0], OpeningKind::DoubleWindow, 0.0);
    assert_eq!((o.width, o.sill), (1.4, 0.9));
    assert!(o.id.as_str().starts_with("win"));
}

#[test]
fn overlapping_openings_are_rejected() {
    let mut h = minimal();
    let mut s = EditStack::new(UNDO_DEPTH);
    let mut door = new_opening(&h.floors[0], OpeningKind::Door, 0.0);
    door.offset = 1.0; // d1 covers 0.5–1.4
    let err = s
        .apply(
            &mut h,
            EditCommand::AddOpening {
                floor: eg(),
                wall: w("w1"),
                opening: door,
            },
        )
        .unwrap_err();
    assert!(matches!(err, EditError::Geometry(_)), "{err:?}");
    assert_eq!(h, minimal());
}

#[test]
fn opening_wider_than_wall_is_rejected() {
    let mut h = minimal();
    let mut s = EditStack::new(UNDO_DEPTH);
    let err = s
        .apply(
            &mut h,
            EditCommand::SetOpening {
                floor: eg(),
                wall: w("w2"),
                id: OpeningId::from("win1"),
                patch: OpeningPatch {
                    width: Some(9.0),
                    ..OpeningPatch::default()
                },
            },
        )
        .unwrap_err();
    assert!(matches!(err, EditError::Geometry(_)), "{err:?}");
    assert_eq!(h, minimal());
}

/// Review focus 3.
#[test]
fn shortening_wall_under_opening_is_rejected() {
    let mut h = minimal();
    let mut s = EditStack::new(UNDO_DEPTH);
    // w2 (5,0)→(5,4) holds win1 at 1.4–2.6; moving n3 to (5, 2) cuts into it
    let err = s
        .apply(
            &mut h,
            EditCommand::MoveNode {
                floor: eg(),
                node: NodeId::from("n3"),
                to: (5.0, 2.0),
            },
        )
        .unwrap_err();
    assert!(matches!(err, EditError::Geometry(_)), "{err:?}");
    assert_eq!(h, minimal());
}

#[test]
fn delete_opening_and_hit_test_finds_openings() {
    let mut h = minimal();
    // the door d1 spans x 0.5–1.4 on w1 (y = 0)
    assert_eq!(
        hit_test(&h.floors[0], Vec2::new(1.0, 0.02), 0.05),
        Some(Hit::Opening(w("w1"), OpeningId::from("d1")))
    );
    let mut s = EditStack::new(UNDO_DEPTH);
    s.apply(
        &mut h,
        EditCommand::DeleteOpening {
            floor: eg(),
            wall: w("w1"),
            id: OpeningId::from("d1"),
        },
    )
    .unwrap();
    assert!(h.floors[0].walls[0].openings.is_empty());
}

/// F14: a double window can bind a second contact sensor for the right sash; switching
/// back to a single window or door clears it, and undo restores it cleanly.
#[test]
fn double_window_second_contact_sets_undoes_and_clears_when_switched_to_single() {
    use floorlight_house::edit::EntityTarget;
    use floorlight_house::{Entity, OpeningKind};

    let mut h = minimal();
    let mut s = EditStack::new(UNDO_DEPTH);
    s.apply(
        &mut h,
        EditCommand::SetOpening {
            floor: eg(),
            wall: w("w2"),
            id: OpeningId::from("win1"),
            patch: OpeningPatch {
                kind: Some(OpeningKind::DoubleWindow),
                contact: Some(Some(Entity("binary_sensor.win_left".into()))),
                ..OpeningPatch::default()
            },
        },
    )
    .unwrap();
    s.apply(
        &mut h,
        EditCommand::SetEntity {
            floor: eg(),
            target: EntityTarget::OpeningContactRight(w("w2"), OpeningId::from("win1")),
            entity: Some(Entity("binary_sensor.win_right".into())),
        },
    )
    .unwrap();
    let o = &h.floors[0].walls[1].openings[0];
    assert_eq!(o.kind, OpeningKind::DoubleWindow);
    assert_eq!(
        o.contact.as_ref().map(|e| e.0.as_ref()),
        Some("binary_sensor.win_left")
    );
    assert_eq!(
        o.contact_right.as_ref().map(|e| e.0.as_ref()),
        Some("binary_sensor.win_right")
    );
    assert_eq!(o.contacts().count(), 2);

    // round-trip through RON preserves contact_right
    let ron = floorlight_house::to_ron_string(&h);
    let back = floorlight_house::from_ron_str(&ron).unwrap();
    assert_eq!(back, h);

    // switching to single window clears contact_right
    s.apply(
        &mut h,
        EditCommand::SetOpening {
            floor: eg(),
            wall: w("w2"),
            id: OpeningId::from("win1"),
            patch: OpeningPatch {
                kind: Some(OpeningKind::Window),
                ..OpeningPatch::default()
            },
        },
    )
    .unwrap();
    assert_eq!(h.floors[0].walls[1].openings[0].contact_right, None);
    // undo restores both kind and contact_right
    s.undo(&mut h).unwrap();
    assert_eq!(
        h.floors[0].walls[1].openings[0]
            .contact_right
            .as_ref()
            .map(|e| e.0.as_ref()),
        Some("binary_sensor.win_right")
    );
}
