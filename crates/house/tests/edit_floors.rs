//! Floors management (P2.2.5): add, rename, reorder, delete (views follow), levels.

use floorlight_house::edit::{EditCommand, EditError, EditStack, UNDO_DEPTH};
use floorlight_house::*;

fn bench() -> House {
    from_ron_str(include_str!("../../../examples/houses/bench.ron")).unwrap()
}

fn ids(h: &House) -> Vec<&str> {
    h.floors.iter().map(|f| f.id.as_str()).collect()
}

#[test]
fn add_floor_stacks_on_top() {
    let mut h = bench();
    let top = h
        .floors
        .iter()
        .map(|f| f.elevation + f.height)
        .fold(f32::MIN, f32::max);
    let mut s = EditStack::new(UNDO_DEPTH);
    let touched = s
        .apply(
            &mut h,
            EditCommand::AddFloor {
                name: "Attic".into(),
            },
        )
        .unwrap();
    let f = h.floors.last().unwrap();
    assert_eq!(f.name, "Attic");
    assert_eq!(f.elevation, top);
    assert_eq!(f.height, 2.6);
    assert!(f.walls.is_empty() && f.nodes.is_empty());
    assert!(touched.contains(&f.id));
    s.undo(&mut h);
    assert_eq!(h, bench());
}

#[test]
fn rename_reorder_and_undo() {
    let mut h = bench();
    let before = ids(&h).iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let first = h.floors[0].id.clone();
    let mut s = EditStack::new(UNDO_DEPTH);
    s.apply(
        &mut h,
        EditCommand::RenameFloor {
            floor: first.clone(),
            name: "Erdgeschoss".into(),
        },
    )
    .unwrap();
    assert_eq!(h.floors[0].name, "Erdgeschoss");
    s.apply(
        &mut h,
        EditCommand::MoveFloor {
            floor: first.clone(),
            to_index: 1,
        },
    )
    .unwrap();
    assert_eq!(h.floors[1].id, first);
    s.undo(&mut h);
    s.undo(&mut h);
    assert_eq!(ids(&h), before);
    assert_eq!(h, bench());
}

#[test]
fn delete_floor_removes_its_views_and_undo_restores_them() {
    let mut h = bench();
    let gone = h.floors[1].id.clone();
    assert!(
        h.views.iter().any(|v| v.floor == gone),
        "the bench house has a view per floor"
    );
    let mut s = EditStack::new(UNDO_DEPTH);
    s.apply(
        &mut h,
        EditCommand::DeleteFloor {
            floor: gone.clone(),
        },
    )
    .unwrap();
    assert!(h.floors.iter().all(|f| f.id != gone));
    assert!(h.views.iter().all(|v| v.floor != gone));
    validate(&h).unwrap();
    s.undo(&mut h);
    assert_eq!(h, bench());
}

#[test]
fn the_last_floor_cannot_be_deleted() {
    let mut h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    let mut s = EditStack::new(UNDO_DEPTH);
    let err = s
        .apply(
            &mut h,
            EditCommand::DeleteFloor {
                floor: FloorId::from("eg"),
            },
        )
        .unwrap_err();
    assert_eq!(err, EditError::Refused("last-floor".into()));
}

#[test]
fn levels_are_validated() {
    let mut h = bench();
    let f = h.floors[0].id.clone();
    let mut s = EditStack::new(UNDO_DEPTH);
    s.apply(
        &mut h,
        EditCommand::SetFloorLevels {
            floor: f.clone(),
            elevation: 0.5,
            height: 2.8,
        },
    )
    .unwrap();
    assert_eq!((h.floors[0].elevation, h.floors[0].height), (0.5, 2.8));
    let err = s
        .apply(
            &mut h,
            EditCommand::SetFloorLevels {
                floor: f,
                elevation: 0.0,
                height: -1.0,
            },
        )
        .unwrap_err();
    assert!(matches!(err, EditError::Invalid(_)));
}
