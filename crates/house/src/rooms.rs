//! Room detection (P2.2.3, ADR 0013): a double click inside a region finds the smallest
//! face of the planar wall graph that encloses it.

use std::collections::{BTreeMap, BTreeSet};

use glam::Vec2;

use crate::model::{Floor, NodeId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomError {
    /// The region around the point is not closed; `gaps` are the open wall ends (nodes
    /// with one wall), nearest first.
    NotClosed { gaps: Vec<NodeId> },
    /// The point is outside every closed region.
    Outside,
}

/// Signed area of a polygon (counter-clockwise positive).
pub fn signed_area(p: &[Vec2]) -> f32 {
    (0..p.len())
        .map(|i| p[i].perp_dot(p[(i + 1) % p.len()]))
        .sum::<f32>()
        / 2.0
}

/// Even-odd point in polygon.
pub fn contains(poly: &[Vec2], p: Vec2) -> bool {
    let mut inside = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            inside = !inside;
        }
    }
    inside
}

/// Removes back-and-forth spikes (`… a b a …`) left by dangling walls inside a face.
fn without_spikes(mut ring: Vec<NodeId>) -> Vec<NodeId> {
    loop {
        let n = ring.len();
        if n < 3 {
            return ring;
        }
        let spike = (0..n).find(|&i| ring[i] == ring[(i + 2) % n]);
        match spike {
            Some(i) => {
                // drop the tip and one copy of the repeated node
                let tip = (i + 1) % n;
                let again = (i + 2) % n;
                let (hi, lo) = if tip > again {
                    (tip, again)
                } else {
                    (again, tip)
                };
                ring.remove(hi);
                ring.remove(lo);
            }
            None => return ring,
        }
    }
}

/// The room whose outline contains `p` (the smallest one when rooms nest).
pub fn room_at(floor: &Floor, p: Vec2) -> Option<&crate::model::Room> {
    floor
        .rooms
        .iter()
        .filter_map(|r| {
            let pts: Vec<Vec2> = r
                .boundary
                .iter()
                .filter_map(|n| floor.nodes.get(n).map(|&q| Vec2::from(q)))
                .collect();
            contains(&pts, p).then(|| (signed_area(&pts).abs(), r))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, r)| r)
}

/// The x/y bounds (min, max) of a room's outline.
pub fn room_bounds(floor: &Floor, room: &crate::model::Room) -> Option<(Vec2, Vec2)> {
    let mut pts = room
        .boundary
        .iter()
        .filter_map(|n| floor.nodes.get(n).map(|&q| Vec2::from(q)));
    let first = pts.next()?;
    Some(pts.fold((first, first), |(lo, hi), q| (lo.min(q), hi.max(q))))
}

/// Where a room's label goes (P4.1.3): the area centroid if it lies inside the room,
/// otherwise the inside point of a 16 × 16 grid over the room's bounds that is farthest
/// from every edge (L-shaped rooms).
pub fn label_point(floor: &Floor, room: &crate::model::Room) -> Option<Vec2> {
    let pts: Vec<Vec2> = room
        .boundary
        .iter()
        .filter_map(|n| floor.nodes.get(n).map(|&q| Vec2::from(q)))
        .collect();
    if pts.len() < 3 {
        return None;
    }
    let area = signed_area(&pts);
    if area.abs() > 1e-6 {
        let mut c = Vec2::ZERO;
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            c += (a + b) * a.perp_dot(b);
        }
        let c = c / (6.0 * area);
        if contains(&pts, c) {
            return Some(c);
        }
    }
    let (lo, hi) = room_bounds(floor, room)?;
    let edge_dist = |p: Vec2| {
        (0..pts.len())
            .map(|i| {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                let ab = b - a;
                let t = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
                p.distance(a + ab * t)
            })
            .fold(f32::MAX, f32::min)
    };
    const N: usize = 16;
    let step = (hi - lo) / N as f32;
    (0..N * N)
        .map(|i| lo + step * Vec2::new((i % N) as f32 + 0.5, (i / N) as f32 + 0.5))
        .filter(|&p| contains(&pts, p))
        .map(|p| (edge_dist(p), p))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, p)| p)
}

/// Every bounded face of the wall graph: its boundary nodes (counter-clockwise) and their
/// positions. The unbounded outside face is left out.
pub fn closed_faces(floor: &Floor) -> Vec<(Vec<NodeId>, Vec<Vec2>)> {
    let pos = |n: &NodeId| floor.nodes.get(n).map(|&q| Vec2::from(q));
    // neighbours of every node, sorted counter-clockwise by direction
    let mut adj: BTreeMap<&NodeId, Vec<&NodeId>> = BTreeMap::new();
    for w in &floor.walls {
        if pos(&w.from).is_none() || pos(&w.to).is_none() || w.from == w.to {
            continue;
        }
        adj.entry(&w.from).or_default().push(&w.to);
        adj.entry(&w.to).or_default().push(&w.from);
    }
    for (n, list) in &mut adj {
        let o = pos(n).unwrap_or_default();
        list.sort_by(|a, b| {
            let (da, db) = (
                pos(a).unwrap_or_default() - o,
                pos(b).unwrap_or_default() - o,
            );
            da.y.atan2(da.x).total_cmp(&db.y.atan2(db.x))
        });
        list.dedup();
    }
    // walk every face: from u→v, turn to the neighbour of v just clockwise of u
    let mut seen: BTreeSet<(&NodeId, &NodeId)> = BTreeSet::new();
    let mut faces = Vec::new();
    for (&u0, list) in &adj {
        for &v0 in list {
            if seen.contains(&(u0, v0)) {
                continue;
            }
            let mut ring = Vec::new();
            let (mut u, mut v) = (u0, v0);
            while seen.insert((u, v)) {
                ring.push(u.clone());
                let around = &adj[v];
                let i = around.iter().position(|x| *x == u).unwrap_or(0);
                let w = around[(i + around.len() - 1) % around.len()];
                (u, v) = (v, w);
            }
            let ring = without_spikes(ring);
            let pts: Vec<Vec2> = ring.iter().filter_map(&pos).collect();
            if signed_area(&pts) > 1e-6 {
                faces.push((ring, pts));
            }
        }
    }
    faces
}

/// The boundary nodes (counter-clockwise) of the smallest closed region around `p`.
pub fn detect_room(floor: &Floor, p: Vec2) -> Result<Vec<NodeId>, RoomError> {
    let pos = |n: &NodeId| floor.nodes.get(n).map(|&q| Vec2::from(q));
    let best = closed_faces(floor)
        .into_iter()
        .filter(|(_, pts)| contains(pts, p))
        .map(|(ring, pts)| (signed_area(&pts), ring))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, ring)) = best {
        return Ok(ring);
    }
    // open wall ends: nodes with one neighbour
    let mut adj: BTreeMap<&NodeId, BTreeSet<&NodeId>> = BTreeMap::new();
    for w in &floor.walls {
        if pos(&w.from).is_none() || pos(&w.to).is_none() || w.from == w.to {
            continue;
        }
        adj.entry(&w.from).or_default().insert(&w.to);
        adj.entry(&w.to).or_default().insert(&w.from);
    }
    let mut gaps: Vec<&NodeId> = adj
        .iter()
        .filter(|(_, l)| l.len() == 1)
        .map(|(n, _)| *n)
        .collect();
    if gaps.is_empty() {
        return Err(RoomError::Outside);
    }
    gaps.sort_by(|a, b| {
        let (da, db) = (
            pos(a).unwrap_or_default().distance(p),
            pos(b).unwrap_or_default().distance(p),
        );
        da.total_cmp(&db)
    });
    Err(RoomError::NotClosed {
        gaps: gaps.into_iter().cloned().collect(),
    })
}

#[cfg(test)]
mod label_tests {
    use super::*;
    use crate::model::Room;

    fn floor_with(points: &[(f32, f32)]) -> (Floor, Room) {
        let mut f: Floor =
            crate::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
                .unwrap()
                .floors
                .remove(0);
        f.nodes.clear();
        let boundary: Vec<NodeId> = points
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                let id = NodeId::from(format!("q{i}").as_str());
                f.nodes.insert(id.clone(), p);
                id
            })
            .collect();
        let room = Room {
            power: None,
            scenes: Vec::new(),
            vacuum_segment: None,
            id: "r".into(),
            name: "L".into(),
            boundary,
            climate: None,
            occupancy: None,
            outdoor: false,
        };
        (f, room)
    }

    #[test]
    fn label_point_of_an_l_room_is_inside() {
        // an L whose area centroid lies outside it: a thin, long L
        let (f, room) = floor_with(&[
            (0.0, 0.0),
            (10.0, 0.0),
            (10.0, 1.0),
            (1.0, 1.0),
            (1.0, 10.0),
            (0.0, 10.0),
        ]);
        let pts: Vec<Vec2> = room
            .boundary
            .iter()
            .map(|n| Vec2::from(f.nodes[n]))
            .collect();
        let p = label_point(&f, &room).unwrap();
        assert!(contains(&pts, p), "{p} lies outside the room");
        // and not hugging an edge
        assert!(p.x > 0.2 && p.y > 0.2, "{p}");
    }

    #[test]
    fn label_point_of_a_rectangle_is_its_centre() {
        let (f, room) = floor_with(&[(0.0, 0.0), (4.0, 0.0), (4.0, 2.0), (0.0, 2.0)]);
        let p = label_point(&f, &room).unwrap();
        assert!((p - Vec2::new(2.0, 1.0)).length() < 1e-4, "{p}");
    }
}
