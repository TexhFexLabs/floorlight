//! Room floors, the shadow-only ceiling, feature edges and the whole-house build.

use std::collections::BTreeMap;

use floorlight_house::*;
use glam::{Vec2, Vec3};

fn node_map(nodes: &[(&str, (f32, f32))]) -> BTreeMap<NodeId, (f32, f32)> {
    nodes
        .iter()
        .map(|(id, p)| (NodeId::from(*id), *p))
        .collect()
}

fn wall(id: &str, a: &str, b: &str, openings: Vec<Opening>) -> Wall {
    Wall {
        id: WallId::from(id),
        from: a.into(),
        to: b.into(),
        thickness: 0.2,
        height: None,
        openings,
    }
}

/// An L-shaped room: 6 × 4 with a 2 × 2 notch, walls all around.
fn l_floor() -> Floor {
    let nodes = [
        ("a", (0.0, 0.0)),
        ("b", (6.0, 0.0)),
        ("c", (6.0, 2.0)),
        ("d", (4.0, 2.0)),
        ("e", (4.0, 4.0)),
        ("f", (0.0, 4.0)),
    ];
    let ids: Vec<&str> = nodes.iter().map(|n| n.0).collect();
    let walls = (0..6)
        .map(|i| wall(&format!("w{i}"), ids[i], ids[(i + 1) % 6], vec![]))
        .collect();
    Floor {
        underlay: None,
        voids: Vec::new(),
        id: FloorId::from("eg"),
        name: "eg".into(),
        elevation: 0.0,
        height: 2.5,
        nodes: node_map(&nodes),
        walls,
        rooms: vec![Room {
            power: None,
            scenes: Vec::new(),
            vacuum_segment: None,
            id: RoomId::from("r"),
            name: "L".into(),
            boundary: ids.iter().map(|i| NodeId::from(*i)).collect(),
            climate: None,
            occupancy: None,
            outdoor: false,
        }],
        objects: vec![],
        measurements: vec![],
        roof: None,
    }
}

#[test]
fn l_room_area() {
    let fm = build_floor_meshes(&l_floor()).unwrap();
    assert!((fm.floor.area() - 20.0).abs() < 1e-4, "{}", fm.floor.area());
    assert!(fm.floor.normals.iter().all(|n| n[2] > 0.99));
    assert!(fm.floor.positions.iter().all(|p| p[2] == 0.0));
}

#[test]
fn reversed_room_boundary_still_faces_up() {
    let mut f = l_floor();
    f.rooms[0].boundary.reverse();
    let fm = build_floor_meshes(&f).unwrap();
    assert!((fm.floor.area() - 20.0).abs() < 1e-4);
    for t in fm.floor.indices.as_chunks::<3>().0 {
        let [a, b, c] = t.map(|i| Vec3::from(fm.floor.positions[i as usize]));
        assert!(
            (b - a).cross(c - a).z > 0.0,
            "triangles wind CCW seen from above"
        );
    }
}

#[test]
fn ceiling_covers_the_outer_outline_at_ceiling_height() {
    let fm = build_floor_meshes(&l_floor()).unwrap();
    // the outline of the walls' outer faces: the L grown by half the thickness
    let outer = 6.2 * 4.2 - 2.0 * 2.0;
    assert!(
        (fm.ceiling_shadow_only.area() - outer).abs() < 1e-3,
        "{}",
        fm.ceiling_shadow_only.area()
    );
    assert!(
        fm.ceiling_shadow_only
            .positions
            .iter()
            .all(|p| (p[2] - 2.5).abs() < 1e-6)
    );
}

#[test]
fn floor_without_walls_has_no_ceiling() {
    let mut f = l_floor();
    f.walls.clear();
    let fm = build_floor_meshes(&f).unwrap();
    assert!(fm.ceiling_shadow_only.is_empty());
    assert!(!fm.floor.is_empty());
}

fn cube() -> Mesh {
    let mut m = Mesh::default();
    let v = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    m.quad_facing(
        [v(0., 0., 0.), v(1., 0., 0.), v(1., 0., 1.), v(0., 0., 1.)],
        Vec3::NEG_Y,
        0,
    );
    m.quad_facing(
        [v(0., 1., 0.), v(1., 1., 0.), v(1., 1., 1.), v(0., 1., 1.)],
        Vec3::Y,
        0,
    );
    m.quad_facing(
        [v(0., 0., 0.), v(0., 1., 0.), v(0., 1., 1.), v(0., 0., 1.)],
        Vec3::NEG_X,
        0,
    );
    m.quad_facing(
        [v(1., 0., 0.), v(1., 1., 0.), v(1., 1., 1.), v(1., 0., 1.)],
        Vec3::X,
        0,
    );
    m.quad_facing(
        [v(0., 0., 0.), v(1., 0., 0.), v(1., 1., 0.), v(0., 1., 0.)],
        Vec3::NEG_Z,
        0,
    );
    m.quad_facing(
        [v(0., 0., 1.), v(1., 0., 1.), v(1., 1., 1.), v(0., 1., 1.)],
        Vec3::Z,
        0,
    );
    m
}

#[test]
fn cube_has_12_feature_edges() {
    let edges = feature_edges(&cube(), 30.0);
    assert_eq!(edges.len(), 12);
    for [a, b] in &edges {
        assert!(
            (a.distance(*b) - 1.0).abs() < 1e-6,
            "only the unit-length cube edges"
        );
    }
}

#[test]
fn coplanar_split_faces_produce_no_edge() {
    let mut m = Mesh::default();
    let v = |x: f32, y: f32| Vec3::new(x, y, 0.0);
    m.quad_facing([v(0., 0.), v(1., 0.), v(1., 1.), v(0., 1.)], Vec3::Z, 0);
    m.quad_facing([v(1., 0.), v(2., 0.), v(2., 1.), v(1., 1.)], Vec3::Z, 0);
    let edges = feature_edges(&m, 30.0);
    assert_eq!(edges.len(), 6, "outline only: {edges:?}");
    assert!(
        !edges.iter().any(|[a, b]| a.x == 1.0 && b.x == 1.0),
        "no edge on the shared seam"
    );
}

#[test]
fn shallow_angle_is_not_a_feature() {
    let mut m = Mesh::default();
    let tilt = 10f32.to_radians();
    m.quad_facing(
        [Vec3::ZERO, Vec3::X, Vec3::new(1., 1., 0.), Vec3::Y],
        Vec3::Z,
        0,
    );
    let (s, c) = tilt.sin_cos();
    let n = Vec3::new(0.0, -s, c);
    m.quad_facing(
        [
            Vec3::Y,
            Vec3::new(1., 1., 0.),
            Vec3::new(1., 1. + c, s),
            Vec3::new(0., 1. + c, s),
        ],
        n,
        0,
    );
    let edges = feature_edges(&m, 30.0);
    assert!(!edges.iter().any(|[a, b]| (a.y - 1.0).abs() < 1e-6
        && (b.y - 1.0).abs() < 1e-6
        && a.z == 0.0
        && b.z == 0.0));
}

#[test]
fn window_reveal_edges_do_not_run_floor_to_ceiling() {
    // A window: the jamb edges span sill..lintel only, never the full wall height.
    let o = Opening {
        id: OpeningId::from("o"),
        kind: OpeningKind::Window,
        offset: 1.5,
        width: 1.0,
        sill: 0.9,
        height: 1.2,
        hinge: Hinge::Left,
        swing: Swing::Inward,
        contact: None,
        contact_right: None,
    };
    let f = Floor {
        underlay: None,
        voids: Vec::new(),
        id: FloorId::from("f"),
        name: "f".into(),
        elevation: 0.0,
        height: 2.5,
        nodes: node_map(&[("a", (0.0, 0.0)), ("b", (4.0, 0.0))]),
        walls: vec![wall("w", "a", "b", vec![o])],
        rooms: vec![],
        objects: vec![],
        measurements: vec![],
        roof: None,
    };
    let wm = build_wall_mesh(&f).unwrap();
    let edges = feature_edges(&wm.mesh, 30.0);
    let vertical_at = |x: f32| {
        edges.iter().filter(move |[a, b]| {
            (a.x - x).abs() < 1e-5
                && (b.x - x).abs() < 1e-5
                && (a.y - b.y).abs() < 1e-6
                && (a.z - b.z).abs() > 1e-3
        })
    };
    for [a, b] in vertical_at(1.5).chain(vertical_at(2.5)) {
        let (lo, hi) = (a.z.min(b.z), a.z.max(b.z));
        assert!(lo >= 0.9 - 1e-5 && hi <= 2.1 + 1e-5, "jamb edge {lo}..{hi}");
    }
    assert!(
        vertical_at(1.5).count() >= 2,
        "both faces of the wall show the jamb edge"
    );
}

#[test]
fn build_geometry_for_bench_house() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/houses/bench.ron"
    ))
    .unwrap();
    let h = from_ron_str(&text).unwrap();
    let geo = build_geometry(&h).unwrap();
    assert_eq!(geo.floors.len(), 2);
    let openings: usize = h
        .floors
        .iter()
        .flat_map(|f| &f.walls)
        .map(|w| w.openings.len())
        .sum();
    assert_eq!(geo.pivots.len(), openings);
    for fg in &geo.floors {
        assert!(
            !fg.walls.mesh.is_empty()
                && !fg.meshes.floor.is_empty()
                && !fg.meshes.ceiling_shadow_only.is_empty()
        );
        assert!(!fg.edges.is_empty());
        assert!(fg.edges.iter().flatten().all(|v| v.is_finite()));
    }
    // the upper floor sits on its elevation
    let og = &geo.floors[1];
    let zmin = og
        .walls
        .mesh
        .positions
        .iter()
        .map(|p| p[2])
        .fold(f32::MAX, f32::min);
    assert!((zmin - h.floors[1].elevation).abs() < 1e-5);
    let _ = Vec2::ZERO;
}

#[test]
fn minimal_house_geometry() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/houses/minimal.ron"
    ))
    .unwrap();
    let geo = build_geometry(&from_ron_str(&text).unwrap()).unwrap();
    assert_eq!(geo.floors[0].id, FloorId::from("eg"));
    assert!((geo.floors[0].meshes.floor.area() - 20.0).abs() < 1e-4);
}

/// P2.3.1: every feature edge knows its wall (or `u32::MAX` for floor outlines), so the
/// cutaway can lower a wall's edges with the wall. ADR 0063: a room walled all around has
/// no floor outline (its border is the walls' bottom line).
#[test]
fn edges_carry_their_wall_tag() {
    let h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    let geo = build_geometry(&h).unwrap();
    let f = &geo.floors[0];
    assert_eq!(f.edge_tags.len(), f.edges.len());
    assert_eq!(f.edge_tags2.len(), f.edges.len());
    assert_eq!(f.edge_kinds.len(), f.edges.len());
    let walls = h.floors[0].walls.len() as u32;
    assert!(f.edge_tags.iter().any(|&t| t < walls), "wall edges");
    // only the door's swing symbol lies on the floor's slot: no outline along the walls
    for (i, &t) in f.edge_tags.iter().enumerate() {
        if t == u32::MAX {
            assert_eq!(f.edge_kinds[i], floorlight_house::outline::kind::DOOR_SWING);
        } else {
            assert!(t < walls && f.edge_tags2[i] < walls);
        }
    }
    // an edge at the top of wall w1 (y = -0.12 … 0.12, z = 2.6) belongs to w1
    let top_w1 = f
        .edges
        .iter()
        .zip(&f.edge_tags)
        .find(|([a, b], _)| {
            a.z > 2.59
                && b.z > 2.59
                && a.y.abs() < 0.13
                && b.y.abs() < 0.13
                && (a.x - b.x).abs() > 1.0
        })
        .expect("a top edge along w1");
    assert_eq!(*top_w1.1, 0);
}

/// Triangles of `tag` that are vertical and lie on the vertical plane through `p`–`q`
/// (an end cap across that line).
fn cap_tris(m: &Mesh, tag: u32, p: Vec2, q: Vec2) -> usize {
    let d = (q - p).normalize();
    let on = |v: Vec3| {
        let r = v.truncate() - p;
        r.perp_dot(d).abs() < 1e-4 && (-1e-4..=(q - p).length() + 1e-4).contains(&r.dot(d))
    };
    m.indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|t| {
            let [a, b, c] = t.map(|i| Vec3::from(m.positions[i as usize]));
            let n = (b - a).cross(c - a);
            m.wall_index[t[0] as usize] == tag
                && n.length_squared() > 1e-12
                && n.z.abs() < 1e-4
                && on(a)
                && on(b)
                && on(c)
        })
        .count()
}

/// Two walls meeting at a right angle at (0, 0): w0 along +x, w1 along +y, 0.2 thick.
fn corner_floor() -> Floor {
    Floor {
        underlay: None,
        voids: Vec::new(),
        id: FloorId::from("f"),
        name: "f".into(),
        elevation: 0.0,
        height: 2.5,
        nodes: node_map(&[("o", (0.0, 0.0)), ("x", (3.0, 0.0)), ("y", (0.0, 3.0))]),
        walls: vec![wall("w0", "o", "x", vec![]), wall("w1", "o", "y", vec![])],
        rooms: vec![],
        objects: vec![],
        measurements: vec![],
        roof: None,
    }
}

/// P8.9.1 (ADR 0044, D29): both walls of a mitre close their end, so a lowered neighbour
/// no longer shows the inside of the high wall.
#[test]
fn mitre_has_end_cap() {
    let m = build_wall_mesh(&corner_floor()).unwrap().mesh;
    // the mitre runs from the outer corner (-0.1, -0.1) to the inner one (0.1, 0.1)
    let (p, q) = (Vec2::new(-0.1, -0.1), Vec2::new(0.1, 0.1));
    assert!(cap_tris(&m, 0, p, q) >= 2, "w0 caps its mitre");
    assert!(cap_tris(&m, 1, p, q) >= 2, "w1 caps its mitre");
}

#[test]
fn free_end_has_end_cap() {
    let m = build_wall_mesh(&corner_floor()).unwrap().mesh;
    assert!(cap_tris(&m, 0, Vec2::new(3.0, -0.1), Vec2::new(3.0, 0.1)) >= 2);
    assert!(cap_tris(&m, 1, Vec2::new(-0.1, 3.0), Vec2::new(0.1, 3.0)) >= 2);
}

/// The caps carry their own wall's slot tag, so a cut wall's cap is lowered with it and
/// the high wall's cap stays up.
#[test]
fn cap_follows_wall_slot() {
    let m = build_wall_mesh(&corner_floor()).unwrap().mesh;
    let (p, q) = (Vec2::new(-0.1, -0.1), Vec2::new(0.1, 0.1));
    let total: usize = (0..2).map(|t| cap_tris(&m, t, p, q)).sum();
    assert_eq!(cap_tris(&m, u32::MAX, p, q), 0);
    assert!(total >= 4);
}

/// The caps add no outline: with both walls high the mitre on top stays without a line.
#[test]
fn caps_add_no_edge_on_the_mitre() {
    let (g, _) = build_floor_geometry(&corner_floor()).unwrap();
    let mitre_top = |e: &[Vec3; 2]| {
        e.iter()
            .all(|v| (v.x - v.y).abs() < 1e-4 && (v.z - 2.5).abs() < 1e-4)
    };
    assert!(
        !g.edges.iter().any(mitre_top),
        "no line across the top of the corner"
    );
}

/// L2 (ADR 0052): every wall and floor vertex knows the room it faces, so a lamp lights
/// only its own room: the floor slab by its room, a wall side by the room in front of it,
/// an outside face by none.
#[test]
fn vertices_know_the_room_they_face() {
    let house = from_ron_str(include_str!("fixtures/two_rooms.ron")).unwrap();
    let geo = build_geometry(&house).unwrap();
    let f = &geo.floors[0];
    assert_eq!(f.room_count, 2);
    assert_eq!(f.floor_rooms.len(), f.meshes.floor.positions.len());
    assert_eq!(f.wall_rooms.len(), f.walls.mesh.positions.len());
    for (p, &r) in f.meshes.floor.positions.iter().zip(&f.floor_rooms) {
        // the slabs meet on the middle wall's line; the west slab is room 0
        if p[0] < 3.9 {
            assert_eq!(r, 0, "{p:?}");
        } else if p[0] > 4.1 {
            assert_eq!(r, 1, "{p:?}");
        }
    }
    let at = |x: f32, nx: f32| {
        f.walls
            .mesh
            .positions
            .iter()
            .zip(&f.walls.mesh.normals)
            .zip(&f.wall_rooms)
            .filter(|((p, n), _)| (p[0] - x).abs() < 1e-3 && (n[0] - nx).abs() < 1e-3)
            .map(|(_, &r)| r)
            .collect::<Vec<_>>()
    };
    // the middle wall (x 4 ± 0.06): its west face looks into the west room
    let west_face = at(3.94, -1.0);
    assert!(!west_face.is_empty());
    assert!(west_face.iter().all(|&r| r == 0), "{west_face:?}");
    let east_face = at(4.06, 1.0);
    assert!(!east_face.is_empty());
    assert!(east_face.iter().all(|&r| r == 1), "{east_face:?}");
    // the outer west wall's outside face (x −0.12, facing −x) looks into no room
    let outside = at(-0.12, -1.0);
    assert!(!outside.is_empty());
    assert!(outside.iter().all(|&r| r == u32::MAX), "{outside:?}");
}
