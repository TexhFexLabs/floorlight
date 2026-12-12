//! Clean wall outlines from the footprint union, wall chains and floor outlines (ADR 0063).

use floorlight_house::outline::{OUTDOOR_DROP_M, kind};
use floorlight_house::walls::wall_chains;
use floorlight_house::*;
use glam::Vec3;

/// A one-floor house from its nodes, walls and rooms (RON fragments).
fn house(nodes: &str, walls: &str, rooms: &str) -> House {
    from_ron_str(&format!(
        r#"House(schema: 1, name: "t", north_deg: 0.0, floors: [Floor(id: "f", name: "f", elevation: 0.0, height: 2.5,
            nodes: {{{nodes}}}, walls: [{walls}], rooms: [{rooms}])])"#
    ))
    .unwrap()
}

fn geo(h: &House) -> FloorGeometry {
    build_floor_geometry(&h.floors[0]).unwrap().0
}

/// The edges of one kind, with their tags.
fn edges(g: &FloorGeometry, k: u8) -> Vec<([Vec3; 2], u32, u32)> {
    g.edges
        .iter()
        .zip(&g.edge_tags)
        .zip(&g.edge_tags2)
        .zip(&g.edge_kinds)
        .filter(|(_, kk)| **kk == k)
        .map(|(((e, t), t2), _)| (*e, *t, *t2))
        .collect()
}

fn vertical(e: &[Vec3; 2]) -> bool {
    e[0].truncate().distance(e[1].truncate()) < 1e-4 && (e[0].z - e[1].z).abs() > 0.05
}

fn near_xy(e: &[Vec3; 2], x: f32, y: f32) -> bool {
    (e[0].x - x).abs() < 1e-3 && (e[0].y - y).abs() < 1e-3
}

/// Whether some edge of `es` at height `z` covers the horizontal point `(x, y)`.
fn covers(es: &[([Vec3; 2], u32, u32)], x: f32, y: f32, z: f32) -> bool {
    es.iter().any(|([a, b], _, _)| {
        if (a.z - z).abs() > 1e-3 || (b.z - z).abs() > 1e-3 {
            return false;
        }
        let (a, b, p) = (a.truncate(), b.truncate(), glam::Vec2::new(x, y));
        let ab = b - a;
        let t = (p - a).dot(ab) / ab.length_squared();
        (0.0..=1.0).contains(&t) && (a + ab * t).distance(p) < 1e-3
    })
}

const STRAIGHT: &str = r#""a": (0.0, 0.0), "b": (4.0, 0.0), "c": (8.0, 0.0)"#;

/// The owner's complaint: a facade of two collinear walls where only one has a window
/// showed fake vertical lines at the shared node.
#[test]
fn straight_facade_with_one_window_has_no_fake_verticals() {
    let h = house(
        STRAIGHT,
        r#"Wall(id: "w1", from: "a", to: "b", thickness: 0.2, openings: [
                Opening(id: "o", kind: Window, offset: 1.0, width: 1.2, sill: 0.9, height: 1.2, hinge: Left, swing: Inward)]),
            Wall(id: "w2", from: "b", to: "c", thickness: 0.2)"#,
        "",
    );
    let g = geo(&h);
    let walls = edges(&g, kind::WALL);
    assert!(
        !walls
            .iter()
            .any(|(e, _, _)| vertical(e) && (e[0].x - 4.0).abs() < 0.05),
        "no vertical at the shared node b"
    );
    // the top line runs through in one piece on both faces
    for y in [-0.1, 0.1] {
        let tops: Vec<_> = walls
            .iter()
            .filter(|(e, _, _)| {
                e.iter()
                    .all(|p| (p.z - 2.5).abs() < 1e-4 && (p.y - y).abs() < 1e-4)
            })
            .collect();
        assert_eq!(tops.len(), 1, "one top line at y = {y}: {tops:?}");
    }
    // the window keeps its jambs: four verticals on the faces at x = 1 and 2.2
    let jambs = walls
        .iter()
        .filter(|(e, _, _)| {
            vertical(e)
                && (e[0].y.abs() - 0.1).abs() < 1e-3
                && ((e[0].x - 1.0).abs() < 1e-3 || (e[0].x - 2.2).abs() < 1e-3)
        })
        .count();
    assert_eq!(jambs, 4);
}

#[test]
fn edges_are_never_duplicated() {
    for text in [
        include_str!("../../../examples/houses/minimal.ron"),
        include_str!("../../../examples/houses/devices.ron"),
        include_str!("../../../examples/houses/bench.ron"),
    ] {
        let h = from_ron_str(text).unwrap();
        for f in &h.floors {
            let (g, _) = build_floor_geometry(f).unwrap();
            let segs: Vec<outline::Seg> = g
                .edges
                .iter()
                .map(|e| outline::Seg::new(e[0], e[1], 0, 0))
                .collect();
            assert_eq!(
                outline::merge_segments(&segs).len(),
                segs.len(),
                "{}: an edge overlaps a collinear one",
                f.id
            );
        }
    }
}

/// Review of the audit: a 0.3 m wall continuing as a 0.12 m wall is one outline with a
/// small step, not a busy set of boundary lines.
#[test]
fn thickness_step_is_one_clean_outline() {
    let h = house(
        STRAIGHT,
        r#"Wall(id: "w1", from: "a", to: "b", thickness: 0.3),
            Wall(id: "w2", from: "b", to: "c", thickness: 0.12)"#,
        "",
    );
    let g = geo(&h);
    let walls = edges(&g, kind::WALL);
    // the step face: verticals at both of its corners on each side
    for (x, y) in [(4.0, 0.15), (4.0, 0.06), (4.0, -0.15), (4.0, -0.06)] {
        assert!(
            walls
                .iter()
                .any(|(e, _, _)| vertical(e) && near_xy(e, x, y)),
            "a vertical at ({x}, {y})"
        );
    }
    // nothing on top across the inside of the thin wall at the joint
    assert!(!covers(&walls, 4.0, 0.0, 2.5), "no line across the joint");
    // the step's top line
    assert!(covers(&walls, 4.0, 0.1, 2.5));
}

#[test]
fn corner_vertical_carries_both_walls() {
    let h = house(
        r#""o": (0.0, 0.0), "x": (3.0, 0.0), "y": (0.0, 3.0)"#,
        r#"Wall(id: "w0", from: "o", to: "x", thickness: 0.2), Wall(id: "w1", from: "o", to: "y", thickness: 0.2)"#,
        "",
    );
    let g = geo(&h);
    let walls = edges(&g, kind::WALL);
    let outer = walls
        .iter()
        .find(|(e, _, _)| vertical(e) && near_xy(e, -0.1, -0.1))
        .expect("a vertical at the outer corner");
    let mut tags = [outer.1, outer.2];
    tags.sort();
    assert_eq!(tags, [0, 1], "it follows both walls");
    let inner = walls
        .iter()
        .find(|(e, _, _)| vertical(e) && near_xy(e, 0.1, 0.1))
        .expect("a vertical at the inner corner");
    assert_ne!(inner.1, inner.2);
    // no line across the mitre on top
    assert!(!covers(&walls, 0.0, 0.0, 2.5));
}

#[test]
fn t_junction_has_no_line_across_the_through_wall() {
    let h = house(
        r#""a": (0.0, 0.0), "b": (4.0, 0.0), "c": (8.0, 0.0), "d": (4.0, 3.0)"#,
        r#"Wall(id: "w1", from: "a", to: "b", thickness: 0.2),
            Wall(id: "w2", from: "b", to: "c", thickness: 0.2),
            Wall(id: "s", from: "b", to: "d", thickness: 0.2)"#,
        "",
    );
    let g = geo(&h);
    let walls = edges(&g, kind::WALL);
    // the through wall's back face is one line
    let back: Vec<_> = walls
        .iter()
        .filter(|(e, _, _)| {
            e.iter()
                .all(|p| (p.z - 2.5).abs() < 1e-4 && (p.y + 0.1).abs() < 1e-4)
        })
        .collect();
    assert_eq!(back.len(), 1, "{back:?}");
    // the front face stops where the stem meets it, and the stem gets two verticals
    assert!(!covers(&walls, 4.0, 0.1, 2.5));
    assert!(covers(&walls, 3.0, 0.1, 2.5) && covers(&walls, 5.0, 0.1, 2.5));
    for x in [3.9, 4.1] {
        assert!(
            walls
                .iter()
                .any(|(e, _, _)| vertical(e) && near_xy(e, x, 0.1))
        );
    }
    assert!(
        !covers(&walls, 4.0, 0.0, 2.5),
        "no line inside the junction"
    );
}

#[test]
fn door_breaks_the_bottom_line() {
    let h = house(
        STRAIGHT,
        r#"Wall(id: "w1", from: "a", to: "c", thickness: 0.2, openings: [
                Opening(id: "d", kind: Door, offset: 1.0, width: 0.9, sill: 0.0, height: 2.1, hinge: Left, swing: Inward)])"#,
        "",
    );
    let walls = edges(&geo(&h), kind::WALL);
    for y in [-0.1, 0.1] {
        assert!(
            !covers(&walls, 1.4, y, 0.0),
            "no bottom line through the door"
        );
        assert!(covers(&walls, 0.5, y, 0.0) && covers(&walls, 3.0, y, 0.0));
        assert!(covers(&walls, 1.4, y, 2.1), "the lintel line");
    }
}

#[test]
fn floor_outline_skips_walls_and_doorways() {
    // walls all around (with a door): every room edge lies in a wall
    let h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    assert!(edges(&geo(&h), kind::FLOOR).is_empty());
    // an open-plan border between two rooms with no wall: one floor line, stopping at the
    // wall faces
    let h = house(
        r#""a": (0.0, 0.0), "b": (4.0, 0.0), "c": (8.0, 0.0), "d": (8.0, 4.0), "e": (4.0, 4.0), "f": (0.0, 4.0)"#,
        r#"Wall(id: "w1", from: "a", to: "c", thickness: 0.2), Wall(id: "w2", from: "c", to: "d", thickness: 0.2),
            Wall(id: "w3", from: "d", to: "f", thickness: 0.2), Wall(id: "w4", from: "f", to: "a", thickness: 0.2)"#,
        r#"Room(id: "r1", name: "1", boundary: ["a", "b", "e", "f"]), Room(id: "r2", name: "2", boundary: ["b", "c", "d", "e"])"#,
    );
    let floor = edges(&geo(&h), kind::FLOOR);
    assert_eq!(floor.len(), 1, "{floor:?}");
    let [a, b] = floor[0].0;
    let (lo, hi) = (a.y.min(b.y), a.y.max(b.y));
    assert!(
        (lo - 0.1).abs() < 1e-3 && (hi - 3.9).abs() < 1e-3,
        "{lo} … {hi}"
    );
    assert!((a.x - 4.0).abs() < 1e-4 && floor[0].1 == u32::MAX);
}

fn terrace() -> House {
    // a room 0..4 × 0..4 with walls, a terrace 3..7 × 1..3 overlapping it by 1 m
    house(
        r#""a": (0.0, 0.0), "b": (4.0, 0.0), "c": (4.0, 4.0), "d": (0.0, 4.0),
            "t1": (3.0, 1.0), "t2": (7.0, 1.0), "t3": (7.0, 3.0), "t4": (3.0, 3.0)"#,
        r#"Wall(id: "w1", from: "a", to: "b", thickness: 0.2), Wall(id: "w2", from: "b", to: "c", thickness: 0.2),
            Wall(id: "w3", from: "c", to: "d", thickness: 0.2), Wall(id: "w4", from: "d", to: "a", thickness: 0.2)"#,
        r#"Room(id: "r", name: "r", boundary: ["a", "b", "c", "d"]),
            Room(id: "t", name: "t", boundary: ["t1", "t2", "t3", "t4"], outdoor: true)"#,
    )
}

#[test]
fn outdoor_slab_sits_lower() {
    let g = geo(&terrace());
    let zs: Vec<f32> = g
        .meshes
        .floor
        .positions
        .iter()
        .zip(&g.meshes.floor.wall_index)
        .filter(|(_, t)| **t == OUTDOOR_TAG)
        .map(|(p, _)| p[2])
        .collect();
    assert!(!zs.is_empty());
    assert!(
        zs.iter().all(|&z| (z + OUTDOOR_DROP_M).abs() < 1e-6),
        "{zs:?}"
    );
}

#[test]
fn outdoor_outline_clipped_by_rooms() {
    let floor = edges(&geo(&terrace()), kind::FLOOR);
    let z = -OUTDOOR_DROP_M;
    // the terrace's outer edges stay
    assert!(covers(&floor, 7.0, 2.0, z) && covers(&floor, 5.0, 1.0, z));
    // its edges inside the room are gone
    assert!(!covers(&floor, 3.0, 2.0, z), "no line inside the room");
    assert!(!covers(&floor, 3.5, 1.0, z));
}

#[test]
fn chains_join_collinear_and_t_through_pairs() {
    let h = house(
        r#""a": (0.0, 0.0), "b": (4.0, 0.0), "c": (8.0, 0.05), "d": (4.0, 3.0), "e": (8.0, 3.0)"#,
        r#"Wall(id: "w1", from: "a", to: "b", thickness: 0.2),
            Wall(id: "w2", from: "b", to: "c", thickness: 0.2),
            Wall(id: "s", from: "d", to: "b", thickness: 0.2),
            Wall(id: "k", from: "c", to: "e", thickness: 0.2),
            Wall(id: "m", from: "e", to: "d", thickness: 0.2)"#,
        "",
    );
    let c = wall_chains(&h.floors[0]);
    assert_eq!(c[0], c[1], "the through pair of the T");
    assert_ne!(c[0], c[2], "the stem");
    assert_ne!(c[1], c[3], "a corner breaks the chain");
    assert_ne!(c[3], c[4]);
    assert_eq!(c[0], 0, "numbered from the first wall");
    // all ids dense
    let mut ids = c.clone();
    ids.sort();
    ids.dedup();
    assert_eq!(ids, (0..ids.len() as u32).collect::<Vec<_>>());
}

fn window_house(kind: &str, contact: &str) -> House {
    house(
        STRAIGHT,
        &format!(
            r#"Wall(id: "w1", from: "a", to: "c", thickness: 0.2, openings: [
                Opening(id: "o", kind: {kind}, offset: 1.0, width: 1.2, sill: 0.9, height: 1.2, hinge: Left, swing: Inward{contact})])"#
        ),
        "",
    )
}

/// ADR 0064: a window without a sash shows its frame and glazing in the wall's middle.
#[test]
fn window_has_glazing_lines() {
    let walls = edges(&geo(&window_house("Window", "")), kind::WALL);
    // the glazing inset by 5 cm in the plane y = 0
    assert!(covers(&walls, 1.6, 0.0, 0.95), "the glazing's bottom");
    assert!(covers(&walls, 1.6, 0.0, 2.05), "the glazing's top");
    assert!(covers(&walls, 1.6, 0.0, 0.9), "the frame on the sill");
    // no mullion in a single window
    assert!(!covers(&walls, 1.6, 0.0, 1.5));
    // a window with a contact has its own 3D sash: no glazing lines
    let with_sash = edges(
        &geo(&window_house(
            "Window",
            r#", contact: Some(Entity("binary_sensor.w"))"#,
        )),
        kind::WALL,
    );
    assert!(!covers(&with_sash, 1.6, 0.0, 0.95));
}

#[test]
fn double_window_has_a_mullion() {
    let walls = edges(&geo(&window_house("DoubleWindow", "")), kind::WALL);
    let mullion = walls
        .iter()
        .any(|(e, _, _)| vertical(e) && near_xy(e, 1.6, 0.0) && (e[0].z - e[1].z).abs() > 1.0);
    assert!(mullion);
}

/// ADR 0064: every door draws its swing on the floor: a quarter arc of its width from the
/// closed leaf to the open one, and the open leaf.
#[test]
fn door_has_a_swing_arc() {
    // the door from x = 1 to 1.9 hinged left, swinging inward (the wall's left, +y)
    let h = house(
        STRAIGHT,
        r#"Wall(id: "w1", from: "a", to: "c", thickness: 0.2, openings: [
                Opening(id: "d", kind: Door, offset: 1.0, width: 0.9, sill: 0.0, height: 2.1, hinge: Left, swing: Inward)])"#,
        "",
    );
    let floor = edges(&geo(&h), kind::DOOR_SWING);
    let z = outline::SYMBOL_LIFT_M;
    // the open leaf from the hinge (1, 0) to (1, 0.9)
    assert!(covers(&floor, 1.0, 0.45, z), "{floor:?}");
    // the arc passes 45° between closed and open
    let mid = (
        1.0 + 0.9 * std::f32::consts::FRAC_1_SQRT_2,
        0.9 * std::f32::consts::FRAC_1_SQRT_2,
    );
    let near_arc = floor.iter().any(|([a, b], _, _)| {
        let m = (*a + *b) / 2.0;
        (m.x - mid.0).abs() < 0.06 && (m.y - mid.1).abs() < 0.06
    });
    assert!(near_arc);
    assert!(
        floor.iter().all(|(_, t, _)| *t == u32::MAX),
        "on the floor's slot"
    );
}
