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

/// The boundary nodes (counter-clockwise) of the smallest closed region around `p`.
pub fn detect_room(floor: &Floor, p: Vec2) -> Result<Vec<NodeId>, RoomError> {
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
    let mut best: Option<(f32, Vec<NodeId>)> = None;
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
            let area = signed_area(&pts);
            if area > 1e-6 && contains(&pts, p) && best.as_ref().is_none_or(|(a, _)| area < *a) {
                best = Some((area, ring));
            }
        }
    }
    if let Some((_, ring)) = best {
        return Ok(ring);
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
