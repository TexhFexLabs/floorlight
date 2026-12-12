//! House validator (ADR 0063): finds wall graphs that build but look wrong — crossing
//! walls, a node lying on a wall without splitting it, overlapping room or outdoor
//! polygons, duplicate or zero-length walls — and suggests merging collinear walls. Pure;
//! the editor shows the findings. House files load unchanged.

use std::collections::BTreeMap;

use glam::Vec2;

use crate::model::{Floor, FloorId, House, NodeId, RoomId, WallId};

/// Below this a wall has no length (metres).
const MIN_WALL_M: f32 = 0.01;
/// Two walls are collinear below this angle from straight.
const COLLINEAR_DEG: f32 = 2.0;
/// Geometric tolerance (metres).
const TOL_M: f32 = 1e-3;

/// What a finding is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FindingKind {
    /// Two walls cross each other between their nodes.
    CrossingWalls,
    /// A node lies on or inside a wall that does not end there (a T without a split).
    NodeOnWall,
    /// Two room (or outdoor) polygons overlap by area.
    OverlappingRooms,
    /// Two walls meet straight at a node no other wall uses; they could be one wall.
    CollinearMerge,
    /// A wall shorter than 1 cm.
    ZeroLengthWall,
    /// Two walls join the same two nodes.
    DuplicateWall,
    /// A wall or room names a node the floor does not have.
    UnknownNode,
    /// Two nodes sit on the same spot under different ids (walls that look joined but
    /// are not; phase 11 review I5).
    CoincidentNodes,
    /// Two straight walls lie on top of each other along part of their length.
    OverlappingWalls,
}

impl FindingKind {
    /// A stable id (for i18n keys and logs).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CrossingWalls => "crossing-walls",
            Self::NodeOnWall => "node-on-wall",
            Self::OverlappingRooms => "overlapping-rooms",
            Self::CollinearMerge => "collinear-merge",
            Self::ZeroLengthWall => "zero-length-wall",
            Self::DuplicateWall => "duplicate-wall",
            Self::UnknownNode => "unknown-node",
            Self::CoincidentNodes => "coincident-nodes",
            Self::OverlappingWalls => "overlapping-walls",
        }
    }

    /// Whether the finding is a problem (`false`: a suggestion).
    pub fn is_problem(self) -> bool {
        !matches!(self, Self::CollinearMerge)
    }
}

/// One finding, with the ids it is about and a point to show it at.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub kind: FindingKind,
    pub floor: FloorId,
    pub walls: Vec<WallId>,
    pub nodes: Vec<NodeId>,
    pub rooms: Vec<RoomId>,
    /// Where to show it (floor x/y, metres).
    pub at: [f32; 2],
}

/// The findings of every floor, in floor order.
pub fn validate_house(house: &House) -> Vec<Finding> {
    house.floors.iter().flat_map(validate_floor).collect()
}

/// Proper crossing of the open segments `a`–`b` and `c`–`d`: the parameters on both,
/// strictly inside.
fn crossing(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<(f32, f32)> {
    let (r, s) = (b - a, d - c);
    let den = r.perp_dot(s);
    if den.abs() < 1e-9 {
        return None;
    }
    let t = (c - a).perp_dot(s) / den;
    let u = (c - a).perp_dot(r) / den;
    let (et, eu) = (TOL_M / r.length(), TOL_M / s.length());
    (t > et && t < 1.0 - et && u > eu && u < 1.0 - eu).then_some((t, u))
}

/// Distance from `p` to the segment `a`–`b`.
fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
    (a + ab * t).distance(p)
}

fn poly_dist(poly: &[Vec2], p: Vec2) -> f32 {
    let n = poly.len();
    (0..n)
        .map(|i| seg_dist(p, poly[i], poly[(i + 1) % n]))
        .fold(f32::MAX, f32::min)
}

/// Whether two simple polygons overlap by area: an edge of one properly crosses an edge
/// of the other, a vertex of one lies well inside the other, or they are the same.
fn overlap(a: &[Vec2], b: &[Vec2]) -> Option<Vec2> {
    for i in 0..a.len() {
        let (p, q) = (a[i], a[(i + 1) % a.len()]);
        for j in 0..b.len() {
            let (r, s) = (b[j], b[(j + 1) % b.len()]);
            if let Some((t, _)) = crossing(p, q, r, s) {
                return Some(p + (q - p) * t);
            }
        }
    }
    let deep = |poly: &[Vec2], p: Vec2| {
        crate::rooms::contains(poly, p) && poly_dist(poly, p) > TOL_M * 10.0
    };
    if let Some(&p) = a.iter().find(|&&p| deep(b, p)) {
        return Some(p);
    }
    if let Some(&p) = b.iter().find(|&&p| deep(a, p)) {
        return Some(p);
    }
    // the same outline: every vertex of each on the other's boundary, and a's centre inside b
    let on = |poly: &[Vec2], others: &[Vec2]| others.iter().all(|&p| poly_dist(poly, p) < TOL_M);
    let centre = a.iter().copied().sum::<Vec2>() / a.len().max(1) as f32;
    (on(a, b) && on(b, a) && crate::rooms::contains(b, centre)).then_some(centre)
}

/// The findings of one floor: problems first by kind, then suggestions; within a kind in
/// file order.
pub fn validate_floor(floor: &Floor) -> Vec<Finding> {
    let mut out = Vec::new();
    let finding =
        |kind, walls: &[&WallId], nodes: &[&NodeId], rooms: &[&RoomId], at: Vec2| Finding {
            kind,
            floor: floor.id.clone(),
            walls: walls.iter().map(|&w| w.clone()).collect(),
            nodes: nodes.iter().map(|&n| n.clone()).collect(),
            rooms: rooms.iter().map(|&r| r.clone()).collect(),
            at: at.to_array(),
        };
    let node = |id: &NodeId| floor.nodes.get(id).map(|&p| Vec2::from(p));
    // walls with both nodes, as segments
    let mut segs: Vec<(usize, Vec2, Vec2)> = Vec::new();
    for (i, w) in floor.walls.iter().enumerate() {
        match (node(&w.from), node(&w.to)) {
            (Some(a), Some(b)) => {
                if a.distance(b) < MIN_WALL_M {
                    out.push(finding(
                        FindingKind::ZeroLengthWall,
                        &[&w.id],
                        &[&w.from, &w.to],
                        &[],
                        a,
                    ));
                } else {
                    segs.push((i, a, b));
                }
            }
            (a, b) => {
                let missing: Vec<&NodeId> = [(&w.from, a), (&w.to, b)]
                    .into_iter()
                    .filter(|(_, p)| p.is_none())
                    .map(|(n, _)| n)
                    .collect();
                let at = a.or(b).unwrap_or(Vec2::ZERO);
                out.push(finding(
                    FindingKind::UnknownNode,
                    &[&w.id],
                    &missing,
                    &[],
                    at,
                ));
            }
        }
    }
    for r in &floor.rooms {
        let missing: Vec<&NodeId> = r.boundary.iter().filter(|n| node(n).is_none()).collect();
        if !missing.is_empty() {
            out.push(finding(
                FindingKind::UnknownNode,
                &[],
                &missing,
                &[&r.id],
                Vec2::ZERO,
            ));
        }
    }
    // duplicates
    let mut pairs: BTreeMap<(&NodeId, &NodeId), usize> = BTreeMap::new();
    for &(i, a, b) in &segs {
        let w = &floor.walls[i];
        let key = if w.from <= w.to {
            (&w.from, &w.to)
        } else {
            (&w.to, &w.from)
        };
        match pairs.get(&key) {
            Some(&first) => out.push(finding(
                FindingKind::DuplicateWall,
                &[&floor.walls[first].id, &w.id],
                &[key.0, key.1],
                &[],
                (a + b) / 2.0,
            )),
            None => {
                pairs.insert(key, i);
            }
        }
    }
    // crossings between walls that share no node
    for (x, &(i, a, b)) in segs.iter().enumerate() {
        for &(j, c, d) in &segs[x + 1..] {
            let (wi, wj) = (&floor.walls[i], &floor.walls[j]);
            let shared = [&wi.from, &wi.to]
                .iter()
                .any(|n| **n == wj.from || **n == wj.to);
            if shared {
                continue;
            }
            if let Some((t, _)) = crossing(a, b, c, d) {
                out.push(finding(
                    FindingKind::CrossingWalls,
                    &[&wi.id, &wj.id],
                    &[],
                    &[],
                    a + (b - a) * t,
                ));
            }
        }
    }
    // nodes on walls that do not end there; only nodes something uses
    let used = |n: &NodeId| {
        floor.walls.iter().any(|w| w.from == *n || w.to == *n)
            || floor.rooms.iter().any(|r| r.boundary.contains(n))
    };
    for (id, &p) in &floor.nodes {
        if !used(id) {
            continue;
        }
        let p = Vec2::from(p);
        for &(i, a, b) in &segs {
            let w = &floor.walls[i];
            if w.from == *id || w.to == *id {
                continue;
            }
            let half = w.thickness / 2.0;
            // inside the wall body, away from its own junctions
            let along = (p - a).dot((b - a).normalize());
            let len = a.distance(b);
            if along > half && along < len - half && seg_dist(p, a, b) <= half + TOL_M {
                out.push(finding(FindingKind::NodeOnWall, &[&w.id], &[id], &[], p));
            }
        }
    }
    // nodes on the same spot under different ids (phase 11 review I5)
    let used_pts: Vec<(&NodeId, Vec2)> = floor
        .nodes
        .iter()
        .filter(|(id, _)| used(id))
        .map(|(id, &p)| (id, Vec2::from(p)))
        .collect();
    for (x, &(ia, pa)) in used_pts.iter().enumerate() {
        for &(ib, pb) in &used_pts[x + 1..] {
            if pa.distance(pb) < MIN_WALL_M {
                out.push(finding(
                    FindingKind::CoincidentNodes,
                    &[],
                    &[ia, ib],
                    &[],
                    pa,
                ));
            }
        }
    }
    // straight walls on top of each other (not just meeting end to end)
    for (x, &(i, a, b)) in segs.iter().enumerate() {
        let dir = (b - a).normalize();
        let len = a.distance(b);
        for &(j, c, d) in &segs[x + 1..] {
            let dj = (d - c).normalize();
            if dir.dot(dj).abs() < COLLINEAR_DEG.to_radians().cos() {
                continue;
            }
            // both ends of the other wall close to this wall's line
            let off = |p: Vec2| (p - a).perp_dot(dir).abs();
            if off(c) > TOL_M * 10.0 || off(d) > TOL_M * 10.0 {
                continue;
            }
            let (tc, td) = ((c - a).dot(dir), (d - a).dot(dir));
            let (lo, hi) = (tc.min(td), tc.max(td));
            let overlap = hi.min(len) - lo.max(0.0);
            if overlap > MIN_WALL_M {
                let (wi, wj) = (&floor.walls[i], &floor.walls[j]);
                let mid = a + dir * ((lo.max(0.0) + hi.min(len)) / 2.0);
                out.push(finding(
                    FindingKind::OverlappingWalls,
                    &[&wi.id, &wj.id],
                    &[],
                    &[],
                    mid,
                ));
            }
        }
    }
    // overlapping rooms
    let polys: Vec<Vec<Vec2>> = floor
        .rooms
        .iter()
        .map(|r| r.boundary.iter().filter_map(node).collect())
        .collect();
    for i in 0..polys.len() {
        for j in i + 1..polys.len() {
            if polys[i].len() < 3 || polys[j].len() < 3 {
                continue;
            }
            if let Some(at) = overlap(&polys[i], &polys[j]) {
                out.push(finding(
                    FindingKind::OverlappingRooms,
                    &[],
                    &[],
                    &[&floor.rooms[i].id, &floor.rooms[j].id],
                    at,
                ));
            }
        }
    }
    // collinear merge suggestions: a straight node with exactly two walls of one kind
    let limit = -COLLINEAR_DEG.to_radians().cos();
    for (id, &p) in &floor.nodes {
        let inc: Vec<(usize, Vec2)> = segs
            .iter()
            .filter_map(|&(i, a, b)| {
                let w = &floor.walls[i];
                if w.from == *id {
                    Some((i, (b - a).normalize()))
                } else if w.to == *id {
                    Some((i, (a - b).normalize()))
                } else {
                    None
                }
            })
            .collect();
        if let [(i, di), (j, dj)] = inc.as_slice() {
            let (wi, wj) = (&floor.walls[*i], &floor.walls[*j]);
            if di.dot(*dj) < limit
                && (wi.thickness - wj.thickness).abs() < TOL_M
                && wi.height == wj.height
            {
                out.push(finding(
                    FindingKind::CollinearMerge,
                    &[&wi.id, &wj.id],
                    &[id],
                    &[],
                    Vec2::from(p),
                ));
            }
        }
    }
    out.sort_by_key(|f| (!f.kind.is_problem(), f.kind));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::from_ron_str;

    fn floor(nodes: &str, walls: &str, rooms: &str) -> Floor {
        from_ron_str(&format!(
            r#"House(schema: 1, name: "t", north_deg: 0.0, floors: [Floor(id: "f", name: "f", elevation: 0.0, height: 2.5,
                nodes: {{{nodes}}}, walls: [{walls}], rooms: [{rooms}])])"#
        ))
        .unwrap()
        .floors
        .remove(0)
    }

    fn kinds(f: &Floor) -> Vec<FindingKind> {
        validate_floor(f).iter().map(|f| f.kind).collect()
    }

    fn w(id: &str, a: &str, b: &str) -> String {
        format!(r#"Wall(id: "{id}", from: "{a}", to: "{b}", thickness: 0.2)"#)
    }

    const SQUARE: &str = r#""a": (0.0, 0.0), "b": (4.0, 0.0), "c": (4.0, 4.0), "d": (0.0, 4.0)"#;

    fn square_walls() -> String {
        [
            w("w1", "a", "b"),
            w("w2", "b", "c"),
            w("w3", "c", "d"),
            w("w4", "d", "a"),
        ]
        .join(",")
    }

    #[test]
    fn clean_square_has_no_findings() {
        let f = floor(
            SQUARE,
            &square_walls(),
            r#"Room(id: "r", name: "r", boundary: ["a", "b", "c", "d"])"#,
        );
        assert!(validate_floor(&f).is_empty(), "{:?}", validate_floor(&f));
    }

    #[test]
    fn crossing_walls_are_found() {
        let nodes = format!(r#"{SQUARE}, "e": (2.0, -1.0), "g": (2.0, 1.0)"#);
        let walls = format!("{}, {}", square_walls(), w("x", "e", "g"));
        let found = validate_floor(&floor(&nodes, &walls, ""));
        let c = found
            .iter()
            .find(|f| f.kind == FindingKind::CrossingWalls)
            .expect("a crossing");
        assert_eq!(c.walls, [WallId::from("w1"), WallId::from("x")]);
        assert!(
            (c.at[0] - 2.0).abs() < 1e-4 && c.at[1].abs() < 1e-4,
            "{:?}",
            c.at
        );
    }

    #[test]
    fn walls_meeting_at_a_node_do_not_cross() {
        assert!(!kinds(&floor(SQUARE, &square_walls(), "")).contains(&FindingKind::CrossingWalls));
    }

    #[test]
    fn t_without_split_is_a_node_on_a_wall() {
        // the stem ends on w1's centre line, but w1 is not split at e
        let nodes = format!(r#"{SQUARE}, "e": (2.0, 0.0), "g": (2.0, 2.0)"#);
        let walls = format!("{}, {}", square_walls(), w("s", "e", "g"));
        let found = validate_floor(&floor(&nodes, &walls, ""));
        let f = found
            .iter()
            .find(|f| f.kind == FindingKind::NodeOnWall)
            .expect("node on wall");
        assert_eq!(f.walls, [WallId::from("w1")]);
        assert_eq!(f.nodes, [NodeId::from("e")]);
        // a node inside the wall's thickness counts too
        let nodes = format!(r#"{SQUARE}, "e": (2.0, 0.08), "g": (2.0, 2.0)"#);
        assert!(kinds(&floor(&nodes, &walls, "")).contains(&FindingKind::NodeOnWall));
        // and a node clear of it does not
        let nodes = format!(r#"{SQUARE}, "e": (2.0, 0.3), "g": (2.0, 2.0)"#);
        assert!(!kinds(&floor(&nodes, &walls, "")).contains(&FindingKind::NodeOnWall));
    }

    #[test]
    fn overlapping_outdoor_polygon_is_found() {
        let nodes = format!(
            r#"{SQUARE}, "t1": (3.0, 1.0), "t2": (7.0, 1.0), "t3": (7.0, 3.0), "t4": (3.0, 3.0)"#
        );
        let rooms = r#"Room(id: "r", name: "r", boundary: ["a", "b", "c", "d"]),
            Room(id: "t", name: "t", boundary: ["t1", "t2", "t3", "t4"], outdoor: true)"#;
        let found = validate_floor(&floor(&nodes, &square_walls(), rooms));
        let f = found
            .iter()
            .find(|f| f.kind == FindingKind::OverlappingRooms)
            .expect("overlap");
        assert_eq!(f.rooms, [RoomId::from("r"), RoomId::from("t")]);
    }

    #[test]
    fn rooms_sharing_an_edge_do_not_overlap() {
        let nodes = r#""a": (0.0, 0.0), "b": (4.0, 0.0), "c": (8.0, 0.0), "d": (8.0, 4.0), "e": (4.0, 4.0), "f": (0.0, 4.0)"#;
        let rooms = r#"Room(id: "r1", name: "1", boundary: ["a", "b", "e", "f"]), Room(id: "r2", name: "2", boundary: ["b", "c", "d", "e"])"#;
        assert!(!kinds(&floor(nodes, "", rooms)).contains(&FindingKind::OverlappingRooms));
        // a room fully inside another overlaps
        let nodes = format!(r#"{SQUARE}, "i1": (1.0, 1.0), "i2": (2.0, 1.0), "i3": (2.0, 2.0)"#);
        let rooms = r#"Room(id: "r", name: "r", boundary: ["a", "b", "c", "d"]), Room(id: "i", name: "i", boundary: ["i1", "i2", "i3"])"#;
        assert!(kinds(&floor(&nodes, "", rooms)).contains(&FindingKind::OverlappingRooms));
        // the same outline twice overlaps
        let rooms = r#"Room(id: "r", name: "r", boundary: ["a", "b", "c", "d"]), Room(id: "s", name: "s", boundary: ["b", "c", "d", "a"])"#;
        assert!(kinds(&floor(SQUARE, "", rooms)).contains(&FindingKind::OverlappingRooms));
    }

    #[test]
    fn straight_node_suggests_a_merge() {
        let nodes = r#""a": (0.0, 0.0), "b": (2.0, 0.0), "c": (5.0, 0.0)"#;
        let walls = [w("w1", "a", "b"), w("w2", "b", "c")].join(",");
        let found = validate_floor(&floor(nodes, &walls, ""));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, FindingKind::CollinearMerge);
        assert!(!found[0].kind.is_problem());
        assert_eq!(found[0].nodes, [NodeId::from("b")]);
        // a different thickness is a deliberate step: no suggestion
        let walls = format!(
            r#"{}, Wall(id: "w2", from: "b", to: "c", thickness: 0.12)"#,
            w("w1", "a", "b")
        );
        assert!(validate_floor(&floor(nodes, &walls, "")).is_empty());
    }

    #[test]
    fn zero_length_duplicate_and_unknown_nodes() {
        // the loader refuses some of these; the validator still names them (editor states)
        let nodes = r#""a": (0.0, 0.0), "b": (4.0, 0.0), "z": (0.0, 0.004)"#;
        let mut f = floor(nodes, &w("w1", "a", "b"), "");
        let mut extra = |id: &str, a: &str, b: &str| {
            let mut wall = f.walls[0].clone();
            wall.id = id.into();
            wall.from = a.into();
            wall.to = b.into();
            f.walls.push(wall);
        };
        extra("w2", "b", "a");
        extra("short", "a", "z");
        extra("ghost", "a", "nowhere");
        let k = kinds(&f);
        for kind in [
            FindingKind::DuplicateWall,
            FindingKind::ZeroLengthWall,
            FindingKind::UnknownNode,
        ] {
            assert!(k.contains(&kind), "{kind:?} in {k:?}");
        }
        // problems come before suggestions
        let sorted: Vec<bool> = k.iter().map(|k| k.is_problem()).collect();
        assert!(sorted.windows(2).all(|p| p[0] >= p[1]));
    }

    #[test]
    fn example_houses_have_no_problems() {
        for text in [
            include_str!("../../../examples/houses/minimal.ron"),
            include_str!("../../../examples/houses/devices.ron"),
            include_str!("../../../examples/houses/bench.ron"),
            include_str!("../../app/assets/demo.house.ron"),
        ] {
            let problems: Vec<_> = validate_house(&from_ron_str(text).unwrap())
                .into_iter()
                .filter(|f| f.kind.is_problem())
                .collect();
            assert!(problems.is_empty(), "{problems:?}");
        }
    }

    #[test]
    fn kind_ids_are_stable() {
        assert_eq!(FindingKind::NodeOnWall.as_str(), "node-on-wall");
        assert_eq!(FindingKind::OverlappingRooms.as_str(), "overlapping-rooms");
    }

    /// Phase 11 review I5: two nodes on one spot and two walls on top of each other.
    #[test]
    fn coincident_nodes_and_overlapping_walls() {
        let f = floor(
            r#""a": (0.0, 0.0), "b": (4.0, 0.0), "c": (2.0, 0.0), "d": (6.0, 0.0), "b2": (4.0, 0.0), "e": (4.0, 3.0)"#,
            r#"Wall(id: "w1", from: "a", to: "b", thickness: 0.2),
               Wall(id: "w2", from: "c", to: "d", thickness: 0.2),
               Wall(id: "w3", from: "b2", to: "e", thickness: 0.2),"#,
            "",
        );
        let kinds: Vec<FindingKind> = validate_floor(&f).iter().map(|x| x.kind).collect();
        assert!(kinds.contains(&FindingKind::CoincidentNodes), "{kinds:?}");
        assert!(kinds.contains(&FindingKind::OverlappingWalls), "{kinds:?}");
    }
}
