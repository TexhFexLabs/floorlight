//! Room detection (P2.2.3): the smallest enclosing face of the wall graph.

use std::collections::BTreeMap;

use floorlight_house::rooms::{RoomError, detect_room};
use floorlight_house::*;
use glam::Vec2;
use proptest::prelude::*;

/// A floor from nodes and walls given as (from, to) node names.
fn floor(nodes: &[(&str, (f32, f32))], walls: &[(&str, &str)]) -> Floor {
    Floor {
        underlay: None,
        voids: Vec::new(),
        id: FloorId::from("f"),
        name: "f".into(),
        elevation: 0.0,
        height: 2.5,
        nodes: nodes
            .iter()
            .map(|(n, p)| (NodeId::from(*n), *p))
            .collect::<BTreeMap<_, _>>(),
        walls: walls
            .iter()
            .enumerate()
            .map(|(i, (a, b))| Wall {
                id: WallId(format!("w{i}").into()),
                from: NodeId::from(*a),
                to: NodeId::from(*b),
                thickness: 0.1,
                height: None,
                openings: vec![],
            })
            .collect(),
        rooms: vec![],
        objects: vec![],
        measurements: vec![],
        roof: None,
    }
}

fn names(b: &[NodeId]) -> Vec<&str> {
    b.iter().map(NodeId::as_str).collect()
}

/// Same cycle, any rotation.
fn same_cycle(got: &[NodeId], want: &[&str]) -> bool {
    let got = names(got);
    got.len() == want.len()
        && (0..got.len()).any(|r| (0..got.len()).all(|i| got[(i + r) % got.len()] == want[i]))
}

fn rect() -> Floor {
    floor(
        &[
            ("a", (0.0, 0.0)),
            ("b", (4.0, 0.0)),
            ("c", (4.0, 3.0)),
            ("d", (0.0, 3.0)),
        ],
        &[("a", "b"), ("b", "c"), ("c", "d"), ("d", "a")],
    )
}

#[test]
fn rectangle() {
    let r = detect_room(&rect(), Vec2::new(1.0, 1.0)).unwrap();
    assert!(same_cycle(&r, &["a", "b", "c", "d"]), "{:?}", names(&r));
}

#[test]
fn outside_is_outside() {
    assert_eq!(
        detect_room(&rect(), Vec2::new(9.0, 9.0)),
        Err(RoomError::Outside)
    );
}

#[test]
fn shared_wall() {
    let f = floor(
        &[
            ("a", (0.0, 0.0)),
            ("b", (4.0, 0.0)),
            ("c", (8.0, 0.0)),
            ("d", (8.0, 3.0)),
            ("e", (4.0, 3.0)),
            ("g", (0.0, 3.0)),
        ],
        &[
            ("a", "b"),
            ("b", "c"),
            ("c", "d"),
            ("d", "e"),
            ("e", "g"),
            ("g", "a"),
            ("b", "e"),
        ],
    );
    let left = detect_room(&f, Vec2::new(1.0, 1.0)).unwrap();
    let right = detect_room(&f, Vec2::new(6.0, 1.0)).unwrap();
    assert!(
        same_cycle(&left, &["a", "b", "e", "g"]),
        "{:?}",
        names(&left)
    );
    assert!(
        same_cycle(&right, &["b", "c", "d", "e"]),
        "{:?}",
        names(&right)
    );
}

#[test]
fn l_shape() {
    let f = floor(
        &[
            ("a", (0.0, 0.0)),
            ("b", (6.0, 0.0)),
            ("c", (6.0, 2.0)),
            ("d", (2.0, 2.0)),
            ("e", (2.0, 5.0)),
            ("g", (0.0, 5.0)),
        ],
        &[
            ("a", "b"),
            ("b", "c"),
            ("c", "d"),
            ("d", "e"),
            ("e", "g"),
            ("g", "a"),
        ],
    );
    let r = detect_room(&f, Vec2::new(1.0, 1.0)).unwrap();
    assert_eq!(r.len(), 6);
}

#[test]
fn nested() {
    let f = floor(
        &[
            ("a", (0.0, 0.0)),
            ("b", (10.0, 0.0)),
            ("c", (10.0, 8.0)),
            ("d", (0.0, 8.0)),
            ("p", (2.0, 2.0)),
            ("q", (4.0, 2.0)),
            ("r", (4.0, 4.0)),
            ("s", (2.0, 4.0)),
        ],
        &[
            ("a", "b"),
            ("b", "c"),
            ("c", "d"),
            ("d", "a"),
            ("p", "q"),
            ("q", "r"),
            ("r", "s"),
            ("s", "p"),
        ],
    );
    let closet = detect_room(&f, Vec2::new(3.0, 3.0)).unwrap();
    assert!(same_cycle(&closet, &["p", "q", "r", "s"]));
    let hall = detect_room(&f, Vec2::new(8.0, 6.0)).unwrap();
    assert!(same_cycle(&hall, &["a", "b", "c", "d"]));
}

#[test]
fn open_region_reports_gap() {
    let f = floor(
        &[
            ("a", (0.0, 0.0)),
            ("b", (4.0, 0.0)),
            ("c", (4.0, 3.0)),
            ("d", (0.0, 3.0)),
        ],
        &[("a", "b"), ("b", "c"), ("c", "d")],
    );
    let Err(RoomError::NotClosed { gaps }) = detect_room(&f, Vec2::new(1.0, 1.0)) else {
        panic!("open region");
    };
    let mut g = names(&gaps);
    g.sort_unstable();
    assert_eq!(g, ["a", "d"]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// A grid of cols × rows rectangular cells: every cell centre detects a face with
    /// exactly the cell's area.
    #[test]
    fn grid_cells(cols in 1usize..5, rows in 1usize..4, w in 1.0f32..4.0, h in 1.0f32..4.0) {
        let mut nodes = Vec::new();
        let name = |i: usize, j: usize| format!("n{i}_{j}");
        for i in 0..=cols {
            for j in 0..=rows {
                nodes.push((name(i, j), (i as f32 * w, j as f32 * h)));
            }
        }
        let mut walls = Vec::new();
        for i in 0..=cols {
            for j in 0..=rows {
                if i < cols { walls.push((name(i, j), name(i + 1, j))); }
                if j < rows { walls.push((name(i, j), name(i, j + 1))); }
            }
        }
        let n: Vec<(&str, (f32, f32))> = nodes.iter().map(|(a, p)| (a.as_str(), *p)).collect();
        let ws: Vec<(&str, &str)> = walls.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let f = floor(&n, &ws);
        for i in 0..cols {
            for j in 0..rows {
                let c = Vec2::new((i as f32 + 0.5) * w, (j as f32 + 0.5) * h);
                let r = detect_room(&f, c).unwrap();
                let pts: Vec<Vec2> = r.iter().map(|id| Vec2::from(f.nodes[id])).collect();
                let area: f32 = (0..pts.len())
                    .map(|k| pts[k].perp_dot(pts[(k + 1) % pts.len()]))
                    .sum::<f32>() / 2.0;
                prop_assert!((area - w * h).abs() < 1e-3, "area {} vs {}", area, w * h);
            }
        }
    }
}

#[test]
fn room_at_concave() {
    use floorlight_house::rooms::{room_at, room_bounds};
    let mut f = floor(
        &[
            ("a", (0.0, 0.0)),
            ("b", (6.0, 0.0)),
            ("c", (6.0, 2.0)),
            ("d", (2.0, 2.0)),
            ("e", (2.0, 5.0)),
            ("g", (0.0, 5.0)),
        ],
        &[
            ("a", "b"),
            ("b", "c"),
            ("c", "d"),
            ("d", "e"),
            ("e", "g"),
            ("g", "a"),
        ],
    );
    f.rooms.push(Room {
        power: None,
        scenes: Vec::new(),
        vacuum_segment: None,
        id: RoomId::from("r1"),
        name: "L".into(),
        boundary: ["a", "b", "c", "d", "e", "g"].map(NodeId::from).to_vec(),
        climate: None,
        occupancy: None,
        outdoor: false,
    });
    assert_eq!(
        room_at(&f, Vec2::new(1.0, 4.0)).map(|r| r.id.as_str()),
        Some("r1")
    );
    assert!(
        room_at(&f, Vec2::new(4.0, 4.0)).is_none(),
        "the notch of the L is outside"
    );
    let (lo, hi) = room_bounds(&f, &f.rooms[0]).unwrap();
    assert_eq!((lo, hi), (Vec2::ZERO, Vec2::new(6.0, 5.0)));
}
