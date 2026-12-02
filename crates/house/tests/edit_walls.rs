//! Drawing walls (P2.2.2): chains join existing nodes, split walls they end on, split
//! walls they cross, and never leave an invalid house.

use floorlight_house::edit::{
    EditCommand, EditError, EditStack, UNDO_DEPTH, WallPoint, exterior_walls,
};
use floorlight_house::*;
use glam::Vec2;
use proptest::prelude::*;

fn minimal() -> House {
    from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap()
}

fn empty() -> House {
    let mut h = minimal();
    let f = &mut h.floors[0];
    f.walls.clear();
    f.rooms.clear();
    f.nodes.clear();
    f.objects.clear();
    h
}

fn eg() -> FloorId {
    FloorId::from("eg")
}

fn chain(points: Vec<WallPoint>) -> EditCommand {
    EditCommand::AddWallChain {
        floor: eg(),
        points,
        thickness: 0.115,
    }
}

fn opening_world_x(h: &House, id: &str) -> f32 {
    let f = &h.floors[0];
    for w in &f.walls {
        if let Some(o) = w.openings.iter().find(|o| o.id.as_str() == id) {
            let a = Vec2::from(f.nodes[&w.from]);
            let b = Vec2::from(f.nodes[&w.to]);
            return (a + (b - a).normalize() * o.offset).x;
        }
    }
    panic!("no opening {id}");
}

#[test]
fn chain_creates_walls_and_nodes() {
    let mut h = empty();
    let mut s = EditStack::new(UNDO_DEPTH);
    s.apply(
        &mut h,
        chain(vec![
            WallPoint::New(0.0, 0.0),
            WallPoint::New(4.0, 0.0),
            WallPoint::New(4.0, 3.0),
        ]),
    )
    .unwrap();
    let f = &h.floors[0];
    assert_eq!(f.nodes.len(), 3);
    assert_eq!(f.walls.len(), 2);
    assert!(f.walls.iter().all(|w| w.thickness == 0.115));
    assert_eq!(f.walls[0].id, WallId::from("w1"), "smallest free id");
}

#[test]
fn chain_joins_existing_nodes() {
    let mut h = minimal();
    let nodes = h.floors[0].nodes.len();
    let mut s = EditStack::new(UNDO_DEPTH);
    // from n2 (5, 0) outwards
    s.apply(
        &mut h,
        chain(vec![
            WallPoint::Node(NodeId::from("n2")),
            WallPoint::New(7.0, 0.0),
        ]),
    )
    .unwrap();
    assert_eq!(h.floors[0].nodes.len(), nodes + 1);
    let w = h.floors[0].walls.last().unwrap();
    assert_eq!(w.from, NodeId::from("n2"));
    // a "new" point within 1 mm of a node is that node
    let before = h.floors[0].nodes.len();
    s.apply(
        &mut h,
        chain(vec![WallPoint::New(7.0005, 0.0), WallPoint::New(7.0, 2.0)]),
    )
    .unwrap();
    assert_eq!(h.floors[0].nodes.len(), before + 1);
}

/// Review focus 2: ending on the middle of a wall splits it; its openings keep their
/// world position.
#[test]
fn t_junction_splits_wall() {
    let mut h = minimal();
    let door_x = opening_world_x(&h, "d1");
    let walls = h.floors[0].walls.len();
    let mut s = EditStack::new(UNDO_DEPTH);
    // w1 runs (0,0) → (5,0) with door d1 at 0.5–1.4; split it at x = 3 with an interior wall
    s.apply(
        &mut h,
        chain(vec![
            WallPoint::OnWall(WallId::from("w1"), 0.6),
            WallPoint::New(3.0, 4.0),
        ]),
    )
    .unwrap();
    let f = &h.floors[0];
    // (3, 4) lies on w3, which is split too (review I4): two split parts and the new wall
    assert_eq!(f.walls.len(), walls + 3, "the split parts and the new wall");
    assert!((opening_world_x(&h, "d1") - door_x).abs() < 1e-4);
    build_geometry(&h).unwrap();
}

#[test]
fn split_through_opening_is_refused() {
    let mut h = minimal();
    let original = h.clone();
    let mut s = EditStack::new(UNDO_DEPTH);
    // the door d1 spans x 0.5–1.4 on w1: t = 0.2 is x = 1.0
    let err = s
        .apply(
            &mut h,
            chain(vec![
                WallPoint::OnWall(WallId::from("w1"), 0.2),
                WallPoint::New(1.0, 2.0),
            ]),
        )
        .unwrap_err();
    assert_eq!(err, EditError::Refused("split-hits-opening".into()));
    assert_eq!(h, original);
}

/// Review focus 2: a wall drawn across another one splits both at the crossing.
#[test]
fn crossing_splits_both() {
    let mut h = empty();
    let mut s = EditStack::new(UNDO_DEPTH);
    s.apply(
        &mut h,
        chain(vec![WallPoint::New(0.0, 2.0), WallPoint::New(4.0, 2.0)]),
    )
    .unwrap();
    s.apply(
        &mut h,
        chain(vec![WallPoint::New(2.0, 0.0), WallPoint::New(2.0, 4.0)]),
    )
    .unwrap();
    let f = &h.floors[0];
    assert_eq!(f.walls.len(), 4);
    let centre = f
        .nodes
        .iter()
        .find(|(_, p)| Vec2::from(**p).distance(Vec2::new(2.0, 2.0)) < 1e-4)
        .expect("a node at the crossing")
        .0;
    let degree = f
        .walls
        .iter()
        .filter(|w| &w.from == centre || &w.to == centre)
        .count();
    assert_eq!(degree, 4);
    build_geometry(&h).unwrap();
}

#[test]
fn exterior_walls_border_one_room() {
    let mut h = minimal();
    let mut s = EditStack::new(UNDO_DEPTH);
    // all four walls of the single room are exterior
    assert_eq!(exterior_walls(&h.floors[0]).len(), 4);
    // split the room with an interior wall from w1 to w3 (x = 3): no room changes yet
    s.apply(
        &mut h,
        chain(vec![
            WallPoint::OnWall(WallId::from("w1"), 0.6),
            WallPoint::OnWall(WallId::from("w3"), 0.4),
        ]),
    )
    .unwrap();
    let ext = exterior_walls(&h.floors[0]);
    assert!(
        !ext.iter()
            .any(|w| w == h.floors[0].walls.last().map(|w| &w.id).unwrap())
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Any chain on a 20 m grid gives a valid house or a typed error — never a panic.
    #[test]
    fn chain_is_valid_or_refused(points in prop::collection::vec((0u8..40, 0u8..40), 2..6)) {
        let mut h = minimal();
        let original = h.clone();
        let mut s = EditStack::new(UNDO_DEPTH);
        let pts = points
            .iter()
            .map(|&(x, y)| WallPoint::New(f32::from(x) * 0.5 - 5.0, f32::from(y) * 0.5 - 5.0))
            .collect();
        match s.apply(&mut h, chain(pts)) {
            Ok(_) => {
                validate(&h).unwrap();
                build_geometry(&h).unwrap();
            }
            Err(_) => prop_assert_eq!(&h, &original),
        }
    }
}

fn drawn_box(h: &mut House, s: &mut EditStack) {
    s.apply(
        h,
        chain(vec![
            WallPoint::New(0.0, 0.0),
            WallPoint::New(4.0, 0.0),
            WallPoint::New(4.0, 3.0),
            WallPoint::New(0.0, 3.0),
            WallPoint::New(0.0, 0.0),
        ]),
    )
    .unwrap();
}

#[test]
fn add_room_gets_an_id_and_sets_exterior_thickness() {
    use floorlight_house::edit::{EXTERIOR_THICKNESS, INTERIOR_THICKNESS};
    let mut h = empty();
    let mut s = EditStack::new(UNDO_DEPTH);
    drawn_box(&mut h, &mut s);
    // a custom thickness is kept
    s.apply(
        &mut h,
        EditCommand::SetWall {
            floor: eg(),
            wall: WallId::from("w2"),
            thickness: Some(0.2),
            height: None,
        },
    )
    .unwrap();
    let boundary = floorlight_house::rooms::detect_room(&h.floors[0], Vec2::new(1.0, 1.0)).unwrap();
    s.apply(
        &mut h,
        EditCommand::AddRoom {
            floor: eg(),
            boundary,
            name: "Kitchen".into(),
            exterior: true,
        },
    )
    .unwrap();
    let f = &h.floors[0];
    assert_eq!(f.rooms.len(), 1);
    assert_eq!(f.rooms[0].id, RoomId::from("r1"));
    assert_eq!(f.rooms[0].name, "Kitchen");
    for w in &f.walls {
        let want = if w.id.as_str() == "w2" {
            0.2
        } else {
            EXTERIOR_THICKNESS
        };
        assert_eq!(w.thickness, want, "{}", w.id);
    }
    // one undo step removes the room and restores the thickness
    s.undo(&mut h);
    assert!(h.floors[0].rooms.is_empty());
    assert!(
        h.floors[0]
            .walls
            .iter()
            .any(|w| w.thickness == INTERIOR_THICKNESS)
    );
}

#[test]
fn rename_and_delete_room() {
    let mut h = minimal();
    let mut s = EditStack::new(UNDO_DEPTH);
    s.apply(
        &mut h,
        EditCommand::RenameRoom {
            floor: eg(),
            room: RoomId::from("r1"),
            name: "Wohnen".into(),
        },
    )
    .unwrap();
    assert_eq!(h.floors[0].rooms[0].name, "Wohnen");
    s.apply(
        &mut h,
        EditCommand::DeleteRoom {
            floor: eg(),
            room: RoomId::from("r1"),
        },
    )
    .unwrap();
    assert!(h.floors[0].rooms.is_empty());
    let err = s
        .apply(
            &mut h,
            EditCommand::DeleteRoom {
                floor: eg(),
                room: RoomId::from("r1"),
            },
        )
        .unwrap_err();
    assert!(matches!(err, EditError::NotFound(_)));
}

/// Phase 2 review I4 (a): unsnapped points on an existing wall split it instead of adding
/// an overlapping duplicate.
#[test]
fn collinear_chain_on_a_wall_does_not_overlap() {
    let mut h = minimal();
    let mut s = EditStack::new(UNDO_DEPTH);
    // w3 runs (5,4) → (0,4) without openings
    s.apply(
        &mut h,
        chain(vec![WallPoint::New(1.0, 4.0), WallPoint::New(3.0, 4.0)]),
    )
    .unwrap();
    let f = &h.floors[0];
    let on_y4: Vec<_> = f
        .walls
        .iter()
        .filter(|w| f.nodes[&w.from].1 == 4.0 && f.nodes[&w.to].1 == 4.0)
        .collect();
    let total: f32 = on_y4
        .iter()
        .map(|w| (f.nodes[&w.from].0 - f.nodes[&w.to].0).abs())
        .sum();
    assert!(
        (total - 5.0).abs() < 1e-4,
        "w3 is split, not doubled: {total}"
    );
    build_geometry(&h).unwrap();
}

/// (b): a segment through an existing node is split at that node.
#[test]
fn segment_through_a_node_is_split_there() {
    let mut h = empty();
    let mut s = EditStack::new(UNDO_DEPTH);
    s.apply(
        &mut h,
        chain(vec![
            WallPoint::New(0.0, 0.0),
            WallPoint::New(2.0, 0.0),
            WallPoint::New(4.0, 0.0),
        ]),
    )
    .unwrap();
    s.apply(
        &mut h,
        chain(vec![WallPoint::New(2.0, -1.0), WallPoint::New(2.0, 1.0)]),
    )
    .unwrap();
    let f = &h.floors[0];
    let mid = f.nodes.iter().find(|(_, p)| **p == (2.0, 0.0)).unwrap().0;
    let degree = f
        .walls
        .iter()
        .filter(|w| &w.from == mid || &w.to == mid)
        .count();
    assert_eq!(degree, 4);
}

/// (c): moving a node so that two walls cross without a shared node is refused.
#[test]
fn moving_a_node_into_a_crossing_is_refused() {
    let mut h = empty();
    let mut s = EditStack::new(UNDO_DEPTH);
    s.apply(
        &mut h,
        chain(vec![WallPoint::New(0.0, 0.0), WallPoint::New(4.0, 0.0)]),
    )
    .unwrap();
    s.apply(
        &mut h,
        chain(vec![WallPoint::New(2.0, 1.0), WallPoint::New(2.0, 3.0)]),
    )
    .unwrap();
    let before = h.clone();
    let n = h.floors[0]
        .nodes
        .iter()
        .find(|(_, p)| **p == (2.0, 1.0))
        .unwrap()
        .0
        .clone();
    let err = s
        .apply(
            &mut h,
            EditCommand::MoveNode {
                floor: eg(),
                node: n,
                to: (2.0, -1.0),
            },
        )
        .unwrap_err();
    assert_eq!(err, EditError::Refused("walls-cross".into()));
    assert_eq!(h, before);
}

/// P9.4 (ADR 0051): the area tool's edit. Points reuse nodes they land on, the new room is
/// outdoor and gets no walls; one undo step removes room and new nodes.
#[test]
fn add_area_makes_an_outdoor_room_without_walls() {
    let mut h = minimal();
    let before = h.clone();
    let mut s = EditStack::new(UNDO_DEPTH);
    s.apply(
        &mut h,
        EditCommand::AddArea {
            floor: eg(),
            points: vec![(0.0, 0.0), (5.0, 0.0), (5.0, -2.5), (0.0, -2.5)],
            name: "Terrace".into(),
        },
    )
    .unwrap();
    let f = &h.floors[0];
    assert_eq!(f.walls.len(), before.floors[0].walls.len(), "no walls");
    let r = f.rooms.last().unwrap();
    assert!(r.outdoor);
    assert_eq!(r.name, "Terrace");
    assert_eq!(r.id, RoomId::from("r2"));
    // drawn clockwise, stored counter-clockwise; the house corners are reused
    assert!(r.boundary.contains(&NodeId::from("n1")) && r.boundary.contains(&NodeId::from("n2")));
    assert_eq!(f.nodes.len(), 6, "two new nodes");
    assert!(build_geometry(&h).is_ok());
    s.undo(&mut h);
    assert_eq!(h, before);
    s.redo(&mut h);
    assert!(h.floors[0].rooms.last().unwrap().outdoor);
}

#[test]
fn add_area_needs_three_distinct_points_and_an_area() {
    let mut h = minimal();
    let mut s = EditStack::new(UNDO_DEPTH);
    for points in [
        vec![(7.0, 0.0), (8.0, 0.0)],
        vec![(7.0, 0.0), (8.0, 0.0), (7.0, 0.0)],
        vec![(7.0, 0.0), (8.0, 0.0), (9.0, 0.0)],
    ] {
        let err = s
            .apply(
                &mut h,
                EditCommand::AddArea {
                    floor: eg(),
                    points,
                    name: "x".into(),
                },
            )
            .unwrap_err();
        assert!(matches!(err, EditError::Refused(_)), "{err:?}");
    }
    assert_eq!(h, minimal());
}

/// P9.4: the inspector's Outdoors switch, undoable; indoor rooms can be switched too.
#[test]
fn set_outdoor_switches_a_room() {
    let mut h = minimal();
    let mut s = EditStack::new(UNDO_DEPTH);
    s.apply(
        &mut h,
        EditCommand::SetOutdoor {
            floor: eg(),
            room: RoomId::from("r1"),
            outdoor: true,
        },
    )
    .unwrap();
    assert!(h.floors[0].rooms[0].outdoor);
    s.undo(&mut h);
    assert!(!h.floors[0].rooms[0].outdoor);
    let err = s
        .apply(
            &mut h,
            EditCommand::SetOutdoor {
                floor: eg(),
                room: RoomId::from("nope"),
                outdoor: true,
            },
        )
        .unwrap_err();
    assert!(matches!(err, EditError::NotFound(_)));
}

/// Review M2: a bow-tie (self-crossing) area is refused; N2: corners drawn clockwise are
/// stored counter-clockwise.
#[test]
fn add_area_refuses_crossings_and_stores_ccw() {
    let mut h = minimal();
    let mut s = EditStack::new(UNDO_DEPTH);
    let err = s
        .apply(
            &mut h,
            EditCommand::AddArea {
                floor: eg(),
                points: vec![(7.0, 0.0), (9.0, 2.0), (9.0, 0.0), (7.0, 2.0)],
                name: "x".into(),
            },
        )
        .unwrap_err();
    assert_eq!(err, EditError::Refused("area-crosses".into()));
    assert_eq!(h, minimal());
    // clockwise
    s.apply(
        &mut h,
        EditCommand::AddArea {
            floor: eg(),
            points: vec![(7.0, 0.0), (7.0, 2.0), (9.0, 2.0), (9.0, 0.0)],
            name: "x".into(),
        },
    )
    .unwrap();
    let f = &h.floors[0];
    let pts: Vec<Vec2> = f.rooms[1]
        .boundary
        .iter()
        .map(|n| Vec2::from(f.nodes[n]))
        .collect();
    assert!(floorlight_house::rooms::signed_area(&pts) > 0.0);
}

/// Review M6: deleting an outdoor area removes the corners nothing else uses; the nodes it
/// shares with the house stay. One undo step brings everything back.
#[test]
fn deleting_an_area_removes_its_own_nodes() {
    let mut h = minimal();
    let nodes = h.floors[0].nodes.clone();
    let mut s = EditStack::new(UNDO_DEPTH);
    s.apply(
        &mut h,
        EditCommand::AddArea {
            floor: eg(),
            points: vec![(0.0, 0.0), (5.0, 0.0), (5.0, -2.5), (0.0, -2.5)],
            name: "Terrace".into(),
        },
    )
    .unwrap();
    let with_area = h.clone();
    s.apply(
        &mut h,
        EditCommand::DeleteRoom {
            floor: eg(),
            room: RoomId::from("r2"),
        },
    )
    .unwrap();
    assert_eq!(h.floors[0].nodes, nodes);
    s.undo(&mut h);
    assert_eq!(h, with_area);
    // an indoor room's nodes are wall nodes: they stay
    s.apply(
        &mut h,
        EditCommand::DeleteRoom {
            floor: eg(),
            room: RoomId::from("r1"),
        },
    )
    .unwrap();
    assert_eq!(h.floors[0].nodes, with_area.floors[0].nodes);
}
