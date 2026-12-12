//! Doors and windows: holes through walls, sill / lintel / reveal faces, hinge pivots.

use std::collections::BTreeMap;

use floorlight_house::*;
use glam::{Vec2, Vec3};

fn opening(
    id: &str,
    kind: OpeningKind,
    offset: f32,
    width: f32,
    sill: f32,
    height: f32,
) -> Opening {
    Opening {
        id: OpeningId::from(id),
        kind,
        offset,
        width,
        sill,
        height,
        hinge: Hinge::Left,
        swing: Swing::Inward,
        contact: None,
        contact_right: None,
    }
}

/// One free-standing wall (0,0) → (4,0), 0.2 thick, 2.5 high.
fn wall_floor(openings: Vec<Opening>) -> Floor {
    Floor {
        underlay: None,
        voids: Vec::new(),
        id: FloorId::from("f"),
        name: "f".into(),
        elevation: 0.0,
        height: 2.5,
        nodes: BTreeMap::from([
            (NodeId::from("a"), (0.0, 0.0)),
            (NodeId::from("b"), (4.0, 0.0)),
        ]),
        walls: vec![Wall {
            id: WallId::from("w"),
            from: "a".into(),
            to: "b".into(),
            thickness: 0.2,
            height: None,
            openings,
        }],
        rooms: vec![],
        objects: vec![],
        measurements: vec![],
        roof: None,
    }
}

/// Möller–Trumbore: does the ray hit any triangle?
fn hits(mesh: &Mesh, origin: Vec3, dir: Vec3) -> bool {
    mesh.indices.as_chunks::<3>().0.iter().any(|t| {
        let [a, b, c] = t.map(|i| Vec3::from(mesh.positions[i as usize]));
        let (e1, e2) = (b - a, c - a);
        let p = dir.cross(e2);
        let det = e1.dot(p);
        if det.abs() < 1e-9 {
            return false;
        }
        let s = origin - a;
        let u = s.dot(p) / det;
        let q = s.cross(e1);
        let v = dir.dot(q) / det;
        let t = e2.dot(q) / det;
        (0.0..=1.0).contains(&u) && v >= 0.0 && u + v <= 1.0 && t > 0.0
    })
}

fn through_y(mesh: &Mesh, x: f32, z: f32) -> bool {
    hits(mesh, Vec3::new(x, -1.0, z), Vec3::Y)
}

#[test]
fn window_creates_hole_with_sill_and_lintel() {
    let f = wall_floor(vec![opening("o", OpeningKind::Window, 1.5, 1.0, 0.9, 1.2)]);
    let m = build_wall_mesh(&f).unwrap().mesh;
    assert!(!through_y(&m, 2.0, 1.5), "the centre of the hole is open");
    assert!(through_y(&m, 2.0, 0.5), "below the sill is solid");
    assert!(through_y(&m, 2.0, 2.3), "above the lintel is solid");
    assert!(through_y(&m, 1.0, 1.5), "beside the window is solid");
    assert!(through_y(&m, 3.0, 1.5));
    // the sill face looks up, the lintel face down, the jambs sideways
    let has = |n: Vec3, z: f32| {
        m.normals
            .iter()
            .zip(&m.positions)
            .any(|(nn, p)| Vec3::from(*nn).distance(n) < 1e-5 && (p[2] - z).abs() < 1e-5)
    };
    assert!(has(Vec3::Z, 0.9));
    assert!(has(Vec3::NEG_Z, 2.1));
    assert!(
        m.normals
            .iter()
            .zip(&m.positions)
            .any(|(n, p)| Vec3::from(*n).distance(Vec3::X) < 1e-5 && (p[0] - 1.5).abs() < 1e-5)
    );
    assert!(
        m.normals
            .iter()
            .zip(&m.positions)
            .any(|(n, p)| Vec3::from(*n).distance(Vec3::NEG_X) < 1e-5 && (p[0] - 2.5).abs() < 1e-5)
    );
    // a vertical ray down through the opening hits the sill
    assert!(hits(&m, Vec3::new(2.0, 0.0, 1.5), Vec3::NEG_Z));
    // and the surface area dropped by the hole (two faces) but gained reveals
    let solid = build_wall_mesh(&wall_floor(vec![])).unwrap().mesh.area();
    let expected = solid - 2.0 * 1.0 * 1.2 + 2.0 * 0.2 * 1.2 + 2.0 * 0.2 * 1.0;
    assert!(
        (m.area() - expected).abs() < 1e-3,
        "{} vs {expected}",
        m.area()
    );
}

#[test]
fn door_has_no_sill_face() {
    let f = wall_floor(vec![opening("d", OpeningKind::Door, 1.0, 0.9, 0.0, 2.1)]);
    let m = build_wall_mesh(&f).unwrap().mesh;
    assert!(!through_y(&m, 1.45, 0.05));
    assert!(!through_y(&m, 1.45, 2.0));
    assert!(through_y(&m, 1.45, 2.3));
    assert!(
        !m.normals
            .iter()
            .zip(&m.positions)
            .any(|(n, p)| n[2] > 0.99 && p[2] < 1e-5),
        "no floor-level sill"
    );
}

#[test]
fn two_openings_on_one_wall() {
    let f = wall_floor(vec![
        opening("o1", OpeningKind::Window, 0.5, 1.0, 1.0, 1.0),
        opening("o2", OpeningKind::Window, 2.5, 1.0, 1.0, 1.0),
    ]);
    let m = build_wall_mesh(&f).unwrap().mesh;
    assert!(!through_y(&m, 1.0, 1.5));
    assert!(!through_y(&m, 3.0, 1.5));
    assert!(through_y(&m, 2.0, 1.5));
}

#[test]
fn openings_in_any_order_are_sorted() {
    let f = wall_floor(vec![
        opening("o2", OpeningKind::Window, 2.5, 1.0, 1.0, 1.0),
        opening("o1", OpeningKind::Window, 0.5, 1.0, 1.0, 1.0),
    ]);
    let m = build_wall_mesh(&f).unwrap().mesh;
    assert!(!through_y(&m, 1.0, 1.5) && !through_y(&m, 3.0, 1.5) && through_y(&m, 2.0, 1.5));
}

#[test]
fn opening_at_the_boundary_is_valid() {
    // ends exactly at the free end of the wall
    let f = wall_floor(vec![opening("o", OpeningKind::Window, 3.0, 1.0, 1.0, 1.0)]);
    let m = build_wall_mesh(&f).unwrap().mesh;
    assert!(m.positions.iter().flatten().all(|v| v.is_finite()));
    assert!(!through_y(&m, 3.5, 1.5));
    // touching openings are fine too
    let f = wall_floor(vec![
        opening("a", OpeningKind::Window, 1.0, 1.0, 1.0, 1.0),
        opening("b", OpeningKind::Window, 2.0, 1.0, 1.0, 1.0),
    ]);
    assert!(build_wall_mesh(&f).is_ok());
}

fn invalid(f: &Floor) -> Box<str> {
    match build_wall_mesh(f) {
        Err(GeometryError::InvalidOpening { id }) => id,
        other => panic!("expected InvalidOpening, got {other:?}"),
    }
}

#[test]
fn opening_wider_than_wall_errors() {
    let f = wall_floor(vec![opening(
        "big",
        OpeningKind::Window,
        0.0,
        5.0,
        1.0,
        1.0,
    )]);
    assert_eq!(&*invalid(&f), "big");
    assert!(matches!(
        opening_pivots(&f),
        Err(GeometryError::InvalidOpening { .. })
    ));
}

#[test]
fn opening_past_the_end_errors() {
    let f = wall_floor(vec![opening(
        "late",
        OpeningKind::Window,
        3.5,
        1.0,
        1.0,
        1.0,
    )]);
    assert_eq!(&*invalid(&f), "late");
}

#[test]
fn opening_taller_than_wall_errors() {
    let f = wall_floor(vec![opening("tall", OpeningKind::Door, 1.0, 0.9, 0.0, 2.6)]);
    assert_eq!(&*invalid(&f), "tall");
}

#[test]
fn opening_inside_a_junction_errors() {
    // L corner at b: the first 0.1 m of the second wall belong to the joint.
    let mut f = wall_floor(vec![]);
    f.nodes.insert(NodeId::from("c"), (4.0, 3.0));
    f.walls.push(Wall {
        id: WallId::from("w2"),
        from: "b".into(),
        to: "c".into(),
        thickness: 0.2,
        height: None,
        openings: vec![opening("j", OpeningKind::Window, 0.0, 1.0, 1.0, 1.0)],
    });
    assert_eq!(&*invalid(&f), "j");
}

#[test]
fn overlapping_openings_error() {
    let f = wall_floor(vec![
        opening("o1", OpeningKind::Window, 0.5, 1.0, 1.0, 1.0),
        opening("o2", OpeningKind::Window, 1.2, 1.0, 1.0, 1.0),
    ]);
    assert_eq!(&*invalid(&f), "o2");
}

#[test]
fn pivot_left_inward_door() {
    let mut d = opening("d", OpeningKind::Door, 1.0, 0.9, 0.0, 2.1);
    let f = wall_floor(vec![d.clone()]);
    let p = &opening_pivots(&f).unwrap()[0];
    assert_eq!(p.id, OpeningId::from("d"));
    assert!(p.hinge_pos.distance(Vec3::new(1.0, 0.0, 0.0)) < 1e-6);
    assert_eq!(p.axis, Vec3::Z);
    assert_eq!((p.width, p.height, p.sill), (0.9, 2.1, 0.0));
    assert_eq!((p.kind, p.swing), (OpeningKind::Door, Swing::Inward));
    // the leaf points from the hinge along the wall when closed
    assert!(p.closed_dir.distance(Vec3::X) < 1e-6);
    // inward = the wall's left side (+n) when looking from `from` to `to`
    assert!(p.inward.distance(Vec3::Y) < 1e-6);

    d.hinge = Hinge::Right;
    let p = &opening_pivots(&wall_floor(vec![d])).unwrap()[0];
    assert!(p.hinge_pos.distance(Vec3::new(1.9, 0.0, 0.0)) < 1e-6);
    assert!(p.closed_dir.distance(Vec3::NEG_X) < 1e-6);
}

#[test]
fn pivots_respect_floor_elevation_and_sill() {
    let mut f = wall_floor(vec![opening("w", OpeningKind::Window, 1.0, 1.0, 0.9, 1.2)]);
    f.elevation = 3.0;
    let p = &opening_pivots(&f).unwrap()[0];
    assert!((p.hinge_pos.z - 3.9).abs() < 1e-6);
}

#[test]
fn bench_house_openings_build() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/houses/bench.ron"
    ))
    .unwrap();
    let h = from_ron_str(&text).unwrap();
    for f in &h.floors {
        build_wall_mesh(f).unwrap();
        let n: usize = f.walls.iter().map(|w| w.openings.len()).sum();
        assert_eq!(opening_pivots(f).unwrap().len(), n);
    }
    let _ = Vec2::ZERO;
}

/// Leaf space: x −0.5 (hinge) … 0.5 (free edge), y across the leaf, z −0.5 (bottom) … 0.5.
fn leaf_point(p: &OpeningPivot, open: f32, x: f32, z: f32) -> Vec3 {
    leaf_model(p, open).transform_point3(Vec3::new(x, 0.0, z))
}

#[test]
fn door_leaf_swings_to_the_swing_side() {
    let mut d = opening("d", OpeningKind::Door, 1.0, 0.9, 0.0, 2.1);
    let p = opening_pivots(&wall_floor(vec![d.clone()])).unwrap()[0].clone();
    // closed: the free edge lies along the wall
    let closed = leaf_point(&p, 0.0, 0.5, -0.5);
    assert!(
        closed.distance(p.hinge_pos + p.closed_dir * 0.9) < 1e-3,
        "{closed}"
    );
    // open inward: the free edge points to the inward side
    let open = leaf_point(&p, 1.0, 0.5, -0.5);
    assert!(open.distance(p.hinge_pos + p.inward * 0.9) < 1e-3, "{open}");
    // the hinge edge never moves, and the top is at the door height
    assert!(leaf_point(&p, 1.0, -0.5, -0.5).distance(p.hinge_pos) < 1e-3);
    assert!((leaf_point(&p, 0.3, 0.5, 0.5).z - 2.1).abs() < 1e-3);

    d.swing = Swing::Outward;
    let p = opening_pivots(&wall_floor(vec![d])).unwrap()[0].clone();
    let open = leaf_point(&p, 1.0, 0.5, -0.5);
    assert!(open.distance(p.hinge_pos - p.inward * 0.9) < 1e-3, "{open}");
}

#[test]
fn window_sash_tilts_at_the_top() {
    let w = opening("w", OpeningKind::Window, 1.0, 1.0, 0.9, 1.2);
    let p = opening_pivots(&wall_floor(vec![w])).unwrap()[0].clone();
    let mid = p.hinge_pos + p.closed_dir * 0.5;
    // the sill edge does not move
    assert!(leaf_point(&p, 1.0, 0.0, -0.5).distance(mid) < 1e-3);
    // the top edge moves by height × sin 30° toward the inward side
    let top = leaf_point(&p, 1.0, 0.0, 0.5);
    let tilt = 30f32.to_radians();
    let expected = mid + Vec3::Z * 1.2 * tilt.cos() + p.inward * 1.2 * tilt.sin();
    assert!(top.distance(expected) < 1e-3, "{top} vs {expected}");
    // closed: upright in the wall
    let top = leaf_point(&p, 0.0, 0.0, 0.5);
    assert!(top.distance(mid + Vec3::Z * 1.2) < 1e-3);
}

/// F7: a double casement window: two sashes of half the width, hinged at the outer edges,
/// turning to the swing side (left one to the left, right one to the right), with a
/// centre mullion that stays.
#[test]
fn double_window_sashes_open_left_and_right() {
    let w = opening("w2", OpeningKind::DoubleWindow, 1.0, 1.2, 0.9, 1.2);
    let p = opening_pivots(&wall_floor(vec![w])).unwrap()[0].clone();
    assert_eq!(p.kind, OpeningKind::DoubleWindow);
    let at = |sash: u8, open: f32, x: f32, z: f32| {
        sash_model(&p, open, sash).transform_point3(Vec3::new(x, 0.0, z))
    };
    let mid = p.hinge_pos + p.closed_dir * 0.6;
    let far = p.hinge_pos + p.closed_dir * 1.2;
    // closed: both free edges meet in the middle
    assert!(at(0, 0.0, 0.5, -0.5).distance(mid) < 1e-3);
    assert!(at(1, 0.0, 0.5, -0.5).distance(mid) < 1e-3);
    // open: each turns around its own outer hinge to the inward side
    assert!(at(0, 1.0, -0.5, -0.5).distance(p.hinge_pos) < 1e-3);
    assert!(at(1, 1.0, -0.5, -0.5).distance(far) < 1e-3);
    let left = at(0, 1.0, 0.5, -0.5);
    let right = at(1, 1.0, 0.5, -0.5);
    assert!(left.distance(p.hinge_pos + p.inward * 0.6) < 1e-3, "{left}");
    assert!(right.distance(far + p.inward * 0.6) < 1e-3, "{right}");
    // the top is at the window's top
    assert!((at(1, 0.5, 0.5, 0.5).z - (0.9 + 1.2)).abs() < 1e-3);
    // the mullion (sash 2) never moves
    assert!(at(2, 1.0, 0.0, -0.5).distance(mid) < 1e-3);
    assert_eq!(at(2, 0.0, 0.0, 0.5), at(2, 1.0, 0.0, 0.5));
    // every leaf matrix is a proper rotation (no mirrored faces)
    for sash in 0..3 {
        assert!(sash_model(&p, 0.7, sash).determinant() > 0.0, "{sash}");
    }
    // a single leaf's sash 0 is its leaf model
    let d = opening("d", OpeningKind::Door, 1.0, 0.9, 0.0, 2.1);
    let pd = opening_pivots(&wall_floor(vec![d])).unwrap()[0].clone();
    assert_eq!(sash_model(&pd, 0.4, 0), leaf_model(&pd, 0.4));
}

#[test]
fn double_window_parts_two_frames_and_a_mullion() {
    let parts = leaf_parts(OpeningKind::DoubleWindow);
    let count = |s: u8| parts.iter().filter(|(k, _)| *k == s).count();
    assert_eq!((count(0), count(1), count(2)), (4, 4, 1));
}

/// F7: the new kind loads and saves by name; old files stay as they are.
#[test]
fn double_window_round_trips_in_ron() {
    let k: OpeningKind = ron::from_str("DoubleWindow").unwrap();
    assert_eq!(k, OpeningKind::DoubleWindow);
    assert_eq!(ron::to_string(&OpeningKind::Window).unwrap(), "Window");
    assert!(OpeningKind::DoubleWindow.is_window());
    assert!(OpeningKind::Window.is_window());
    assert!(!OpeningKind::Door.is_window());
}

#[test]
fn leaf_parts_keep_windows_see_through() {
    let door = leaf_parts(OpeningKind::Door);
    assert_eq!(door.len(), 1, "a door is one solid leaf");
    let window = leaf_parts(OpeningKind::Window);
    assert_eq!(window.len(), 4, "a window sash is a frame of four bars");
    // the frame leaves the middle of the sash open
    let centre = Vec3::ZERO;
    for (_, bar) in window {
        let inv = bar.inverse();
        let q = inv.transform_point3(centre);
        assert!(q.abs().max_element() > 0.5, "bar covers the centre");
    }
}
