//! Undoable edits and the per-floor geometry cache (P2.2.1).

use floorlight_house::edit::{EditCommand, EditError, EditStack, UNDO_DEPTH};
use floorlight_house::*;

fn minimal() -> House {
    from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap()
}

fn bench() -> House {
    from_ron_str(include_str!("../../../examples/houses/bench.ron")).unwrap()
}

fn move_node(node: &str, to: (f32, f32)) -> EditCommand {
    EditCommand::MoveNode {
        floor: FloorId::from("eg"),
        node: NodeId::from(node),
        to,
    }
}

#[test]
fn undo_redo_roundtrip() {
    let original = minimal();
    let mut house = original.clone();
    let mut stack = EditStack::new(UNDO_DEPTH);
    let floors = stack
        .apply(&mut house, move_node("n3", (5.5, 4.5)))
        .unwrap();
    assert_eq!(floors, vec![FloorId::from("eg")]);
    let edited = house.clone();
    assert_ne!(edited, original);
    assert_eq!(stack.undo(&mut house), Some(vec![FloorId::from("eg")]));
    assert_eq!(house, original);
    assert_eq!(stack.redo(&mut house), Some(vec![FloorId::from("eg")]));
    assert_eq!(house, edited);
    assert_eq!(stack.redo(&mut house), None, "nothing left to redo");
}

#[test]
fn depth_is_200() {
    assert_eq!(UNDO_DEPTH, 200);
    let mut house = minimal();
    let mut stack = EditStack::new(UNDO_DEPTH);
    for i in 0..205 {
        let x = 5.0 + (i % 2) as f32 * 0.1;
        stack.apply(&mut house, move_node("n3", (x, 4.0))).unwrap();
    }
    let mut undone = 0;
    while stack.undo(&mut house).is_some() {
        undone += 1;
    }
    assert_eq!(undone, 200);
}

/// Review focus 3: an edit that makes the house invalid changes nothing.
#[test]
fn invalid_edit_is_rolled_back() {
    let original = minimal();
    let mut house = original.clone();
    let mut stack = EditStack::new(UNDO_DEPTH);
    // n2 onto n1: wall w1 gets zero length
    let err = stack
        .apply(&mut house, move_node("n2", (0.0, 0.0)))
        .unwrap_err();
    assert!(matches!(err, EditError::Invalid(_)), "{err:?}");
    assert_eq!(house, original);
    assert!(!stack.can_undo());
    // a node that does not exist
    let err = stack
        .apply(&mut house, move_node("nope", (1.0, 1.0)))
        .unwrap_err();
    assert!(matches!(err, EditError::NotFound(_)), "{err:?}");
    // the geometry check runs too: shrinking w2 under its window
    let err = stack
        .apply(&mut house, move_node("n3", (5.0, 1.0)))
        .unwrap_err();
    assert!(matches!(err, EditError::Geometry(_)), "{err:?}");
    assert_eq!(house, original);
}

#[test]
fn new_apply_clears_redo() {
    let mut house = minimal();
    let mut stack = EditStack::new(UNDO_DEPTH);
    stack
        .apply(&mut house, move_node("n3", (5.2, 4.0)))
        .unwrap();
    stack.undo(&mut house);
    assert!(stack.can_redo());
    stack
        .apply(&mut house, move_node("n3", (5.4, 4.0)))
        .unwrap();
    assert!(!stack.can_redo());
}

#[test]
fn set_wall_and_batch() {
    let mut house = minimal();
    let mut stack = EditStack::new(UNDO_DEPTH);
    let cmd = EditCommand::Batch(vec![
        EditCommand::SetWall {
            floor: FloorId::from("eg"),
            wall: WallId::from("w3"),
            thickness: Some(0.115),
            height: None,
        },
        move_node("n4", (0.0, 4.2)),
    ]);
    stack.apply(&mut house, cmd).unwrap();
    assert_eq!(house.floors[0].walls[2].thickness, 0.115);
    assert_eq!(house.floors[0].nodes[&NodeId::from("n4")], (0.0, 4.2));
    stack.undo(&mut house);
    assert_eq!(house, minimal(), "a batch undoes as one step");
}

#[test]
fn cache_rebuilds_only_changed_floor() {
    let house = bench();
    assert!(house.floors.len() >= 2);
    let mut cache = GeometryCache::new();
    cache.get(&house).unwrap();
    assert_eq!(cache.rebuilt_last(), house.floors.len());
    let first = house.floors[0].id.clone();
    cache.invalidate(&first);
    let geo = cache.get(&house).unwrap();
    assert_eq!(geo.floors.len(), house.floors.len());
    assert_eq!(cache.rebuilt_last(), 1);
    cache.get(&house).unwrap();
    assert_eq!(cache.rebuilt_last(), 0);
    assert!(cache.get(&house).unwrap() == &build_geometry(&house).unwrap());
}

#[test]
fn cache_rebuilds_all_when_the_floor_list_changes() {
    let mut house = bench();
    let mut cache = GeometryCache::new();
    cache.get(&house).unwrap();
    house.floors.pop();
    let geo = cache.get(&house).unwrap();
    assert_eq!(geo.floors.len(), house.floors.len());
    assert_eq!(cache.rebuilt_last(), house.floors.len());
}

/// Found while testing the cache: the ceiling outline started at a random hash-map key.
#[test]
fn geometry_is_deterministic() {
    let house = bench();
    assert!(build_geometry(&house).unwrap() == build_geometry(&house).unwrap());
}

#[test]
fn hit_test_prefers_nodes_then_objects_then_walls() {
    use floorlight_house::edit::{Hit, hit_test};
    use glam::Vec2;
    let house = minimal();
    let f = &house.floors[0];
    // n1 at (0, 0)
    assert_eq!(
        hit_test(f, Vec2::new(0.05, 0.03), 0.12),
        Some(Hit::Node(NodeId::from("n1")))
    );
    // on wall w1 (y = 0), away from nodes
    assert_eq!(
        hit_test(f, Vec2::new(2.5, 0.05), 0.12),
        Some(Hit::Wall(WallId::from("w1")))
    );
    // inside the sofa (2.0, 3.3, 2.2 × 0.9)
    assert_eq!(
        hit_test(f, Vec2::new(2.3, 3.4), 0.12),
        Some(Hit::Object(ObjectId::from("sofa")))
    );
    // empty floor
    assert_eq!(hit_test(f, Vec2::new(2.5, 1.5), 0.12), None);
}

#[test]
fn views_save_delete_and_one_home_per_floor() {
    let mut h = minimal();
    let mut s = EditStack::new(UNDO_DEPTH);
    let v = View {
        name: "Sofa".into(),
        floor: FloorId::from("eg"),
        target: (2.0, 3.0, 0.0),
        yaw: 30.0,
        pitch: 50.0,
        dist: 6.0,
        home: false,
    };
    s.apply(&mut h, EditCommand::SaveView { view: v.clone() })
        .unwrap();
    assert_eq!(h.views.len(), 2);
    // saving under an existing name replaces it
    s.apply(
        &mut h,
        EditCommand::SaveView {
            view: View {
                yaw: 60.0,
                ..v.clone()
            },
        },
    )
    .unwrap();
    assert_eq!(h.views.len(), 2);
    assert_eq!(h.views[1].yaw, 60.0);
    s.apply(
        &mut h,
        EditCommand::SetHomeView {
            floor: FloorId::from("eg"),
            name: "Sofa".into(),
        },
    )
    .unwrap();
    let homes: Vec<&str> = h
        .views
        .iter()
        .filter(|v| v.home)
        .map(|v| v.name.as_str())
        .collect();
    assert_eq!(homes, ["Sofa"], "one home view per floor");
    s.apply(
        &mut h,
        EditCommand::DeleteView {
            name: "Sofa".into(),
        },
    )
    .unwrap();
    assert_eq!(h.views.len(), 1);
    // two home views on one floor are invalid
    let mut bad = minimal();
    bad.views[0].home = true;
    bad.views.push(View { home: true, ..v });
    assert!(matches!(validate(&bad), Err(HouseError::Invalid { .. })));
}

#[test]
fn set_triggers_is_undoable() {
    let mut house =
        floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
            .unwrap();
    assert!(house.triggers.is_empty(), "an old file has no triggers");
    let mut stack = floorlight_house::edit::EditStack::new(10);
    let t = vec![floorlight_house::Entity("scene.movie".into())];
    stack
        .apply(
            &mut house,
            floorlight_house::edit::EditCommand::SetTriggers {
                triggers: t.clone(),
            },
        )
        .unwrap();
    assert_eq!(house.triggers, t);
    stack.undo(&mut house);
    assert!(house.triggers.is_empty());
    assert!(
        !floorlight_house::to_ron_string(&house).contains("triggers"),
        "an empty list is not written"
    );
}

#[test]
fn set_presence_targets_and_fov() {
    let mut house = minimal();
    let floor = house.floors[0].id.clone();
    let id = house.floors[0].objects[0].id.clone();
    let mut stack = EditStack::new(10);
    let t = vec![(
        Entity("sensor.r_target_1_x".into()),
        Entity("sensor.r_target_1_y".into()),
    )];
    let fov = Some(Fov {
        h_deg: 120.0,
        range_m: 6.0,
    });
    stack
        .apply(
            &mut house,
            EditCommand::SetPresence {
                floor,
                id,
                targets: t.clone(),
                fov,
            },
        )
        .unwrap();
    assert_eq!(house.floors[0].objects[0].targets, t);
    assert_eq!(house.floors[0].objects[0].fov, fov);
    stack.undo(&mut house);
    assert!(house.floors[0].objects[0].targets.is_empty());
}
