//! Outline segments for the edge pass (ADR 0063): segments on one support line merge into
//! one run, so no edge is drawn twice and collinear pieces never leave a seam.

use glam::{Vec2, Vec3};

use crate::model::{Floor, OpeningKind};
use crate::openings::wall_holes;
use crate::walls::{EdgeKind, Footprint, GeometryError};

/// Two directions are parallel below this cross-product length.
const PARALLEL: f32 = 1e-4;
/// A segment lies on a line closer than this (metres).
const ON_LINE_M: f32 = 5e-4;
/// Intervals closer than this along their line join (metres); shorter runs are dropped.
const JOIN_M: f32 = 1e-4;

/// One outline segment with the slots it follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seg {
    pub a: Vec3,
    pub b: Vec3,
    /// The wall (or other tag) the segment belongs to.
    pub tag: u32,
    /// A second wall for segments two walls share (a corner); equal to `tag` otherwise.
    pub tag2: u32,
    /// Only segments with the same key merge (the wall chain, the edge kind).
    pub key: u32,
}

impl Seg {
    /// A segment of one tag.
    pub fn new(a: Vec3, b: Vec3, tag: u32, key: u32) -> Self {
        Self {
            a,
            b,
            tag,
            tag2: tag,
            key,
        }
    }
}

/// The direction of `d` with a fixed sign, so a segment and its reverse share it.
fn canonical(d: Vec3) -> Vec3 {
    let flip = if d.x.abs() > 1e-6 {
        d.x < 0.0
    } else if d.y.abs() > 1e-6 {
        d.y < 0.0
    } else {
        d.z < 0.0
    };
    if flip { -d } else { d }
}

struct Line {
    origin: Vec3,
    dir: Vec3,
    key: u32,
    /// `(t0, t1, index of the segment)` along `dir` from `origin`.
    spans: Vec<(f32, f32, usize)>,
}

impl Line {
    fn holds(&self, s: &Seg, dir: Vec3) -> bool {
        if s.key != self.key || self.dir.cross(dir).length() > PARALLEL {
            return false;
        }
        let off = s.a - self.origin;
        (off - self.dir * off.dot(self.dir)).length() < ON_LINE_M
    }
}

/// Merges the segments of each support line (and key) into disjoint runs: duplicates
/// collapse, overlapping and touching pieces join, gaps stay open. A run takes the tags of
/// its first piece. The order is deterministic: lines in the order they first appear,
/// runs along each line.
pub fn merge_segments(segs: &[Seg]) -> Vec<Seg> {
    let mut lines: Vec<Line> = Vec::new();
    for (i, s) in segs.iter().enumerate() {
        let d = s.b - s.a;
        let len = d.length();
        if !len.is_finite() || len < JOIN_M {
            continue;
        }
        let dir = canonical(d / len);
        let line = match lines.iter().position(|l| l.holds(s, dir)) {
            Some(k) => &mut lines[k],
            None => {
                lines.push(Line {
                    origin: s.a,
                    dir,
                    key: s.key,
                    spans: Vec::new(),
                });
                lines.last_mut().expect("just pushed")
            }
        };
        let (ta, tb) = (
            (s.a - line.origin).dot(line.dir),
            (s.b - line.origin).dot(line.dir),
        );
        line.spans.push((ta.min(tb), ta.max(tb), i));
    }
    let mut out = Vec::new();
    for line in &mut lines {
        line.spans
            .sort_by(|x, y| x.0.total_cmp(&y.0).then(x.2.cmp(&y.2)));
        let mut run: Option<(f32, f32, usize)> = None;
        let emit = |r: (f32, f32, usize), out: &mut Vec<Seg>| {
            if r.1 - r.0 >= JOIN_M {
                let first = segs[r.2];
                out.push(Seg {
                    a: line.origin + line.dir * r.0,
                    b: line.origin + line.dir * r.1,
                    ..first
                });
            }
        };
        for &span in &line.spans {
            run = match run {
                Some(r) if span.0 <= r.1 + JOIN_M => Some((r.0, r.1.max(span.1), r.2.min(span.2))),
                Some(r) => {
                    emit(r, &mut out);
                    Some(span)
                }
                None => Some(span),
            };
        }
        if let Some(r) = run {
            emit(r, &mut out);
        }
    }
    out
}

/// The kind of an outline edge, for the renderer (ADR 0063, 0064).
pub mod kind {
    /// A wall's outline: union boundary, corners, openings.
    pub const WALL: u8 = 0;
    /// A floor outline where no wall stands (open-plan borders, terraces).
    pub const FLOOR: u8 = 1;
    /// A roof crease.
    pub const ROOF: u8 = 2;
    /// A lamp's plan symbol, drop line or cord.
    pub const LAMP_SYMBOL: u8 = 3;
    /// An object's footprint on the floor.
    pub const FOOTPRINT: u8 = 4;
    /// A lamp's own outline.
    pub const LAMP_OUTLINE: u8 = 5;
    /// A door's swing arc and open leaf on the floor.
    pub const DOOR_SWING: u8 = 6;
}

/// Plan symbols on the floor (door swings, lamp symbols, footprints) sit this far above
/// the slab, clear of the walls' bottom lines (metres).
pub const SYMBOL_LIFT_M: f32 = 0.01;

const EPS: f32 = 1e-4;
/// A vertical line marks a union-boundary corner turning more than this.
const CORNER_DEG: f32 = 30.0;
/// Union-boundary pieces closer than this at their ends connect (metres).
const LINK_M: f32 = 1e-3;

fn canonical2(d: Vec2) -> Vec2 {
    if d.x < -1e-6 || (d.x.abs() <= 1e-6 && d.y < 0.0) {
        -d
    } else {
        d
    }
}

/// A directed piece of the footprint union's boundary (counter-clockwise around the solid,
/// the outside on the right) and the wall it belongs to.
#[derive(Clone, Copy, Debug)]
struct Piece {
    p: Vec2,
    q: Vec2,
    wall: usize,
}

struct Line2 {
    origin: Vec2,
    dir: Vec2,
    /// `(t0, t1, +1 along dir / −1 against, wall)`.
    spans: Vec<(f32, f32, i32, usize)>,
}

/// The boundary of the union of the footprints: every footprint edge goes onto its 2D
/// support line with its direction; edges two footprints share run opposite and cancel,
/// so what is left is the outline, thickness steps and T stems included.
fn union_boundary(fps: &[Footprint]) -> Vec<Piece> {
    let mut lines: Vec<Line2> = Vec::new();
    for (w, fp) in fps.iter().enumerate() {
        let n = fp.pts.len();
        for k in 0..n {
            let (p, q) = (fp.pts[k], fp.pts[(k + 1) % n]);
            let d = q - p;
            let len = d.length();
            if !len.is_finite() || len < JOIN_M {
                continue;
            }
            let dir = canonical2(d / len);
            let holds = |l: &Line2| {
                l.dir.perp_dot(dir).abs() < PARALLEL
                    && l.dir.perp_dot(p - l.origin).abs() < ON_LINE_M
            };
            let line = match lines.iter().position(holds) {
                Some(i) => &mut lines[i],
                None => {
                    lines.push(Line2 {
                        origin: p,
                        dir,
                        spans: Vec::new(),
                    });
                    lines.last_mut().expect("just pushed")
                }
            };
            let (tp, tq) = (
                (p - line.origin).dot(line.dir),
                (q - line.origin).dot(line.dir),
            );
            let sign = if tq > tp { 1 } else { -1 };
            line.spans.push((tp.min(tq), tp.max(tq), sign, w));
        }
    }
    let mut out = Vec::new();
    let mut cuts: Vec<f32> = Vec::new();
    for line in &lines {
        cuts.clear();
        cuts.extend(line.spans.iter().flat_map(|s| [s.0, s.1]));
        cuts.sort_by(f32::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < JOIN_M);
        for pair in cuts.windows(2) {
            let (u, v) = (pair[0], pair[1]);
            if v - u < JOIN_M {
                continue;
            }
            let m = (u + v) / 2.0;
            let covering = || line.spans.iter().filter(|s| s.0 < m && s.1 > m);
            let net: i32 = covering().map(|s| s.2).sum();
            if net == 0 {
                continue;
            }
            let sign = net.signum();
            let Some(&(_, _, _, wall)) = covering().find(|s| s.2 == sign) else {
                continue;
            };
            let (a, b) = (line.origin + line.dir * u, line.origin + line.dir * v);
            let (p, q) = if sign > 0 { (a, b) } else { (b, a) };
            out.push(Piece { p, q, wall });
        }
    }
    out
}

/// The point on the piece `p → q` at axis position `t` of a footprint.
fn at_t(fp: &Footprint, p: Vec2, q: Vec2, t: f32) -> Vec2 {
    let (tp, tq) = (fp.t(p), fp.t(q));
    p + (q - p) * ((t - tp) / (tq - tp))
}

/// The wall outline of a floor (ADR 0063): the footprint union's boundary at the bottom
/// and at each wall's top, a vertical at every boundary corner turning more than 30°
/// (carrying both walls, so it stays while either is high), steps where wall heights
/// differ, and the jambs, sills, lintels and reveal corners of every opening; doors break
/// the bottom line. Merged per support line and wall chain (`chains`).
pub(crate) fn wall_outline(
    floor: &Floor,
    fps: &[Footprint],
    chains: &[u32],
) -> Result<Vec<Seg>, GeometryError> {
    let z0 = floor.elevation;
    let top = |w: usize| floor.elevation + floor.wall_height(&floor.walls[w]);
    let tag = |w: usize| u32::try_from(w).expect("too many walls");
    let holes: Vec<_> = fps
        .iter()
        .zip(&floor.walls)
        .map(|(fp, w)| wall_holes(fp, w, floor.wall_height(w)))
        .collect::<Result<_, _>>()?;
    let pieces = union_boundary(fps);
    let mut segs: Vec<Seg> = Vec::new();
    let mut gaps: Vec<(f32, f32)> = Vec::new();
    for pc in &pieces {
        let (w, fp) = (pc.wall, &fps[pc.wall]);
        let key = chains[w];
        segs.push(Seg::new(
            pc.p.extend(top(w)),
            pc.q.extend(top(w)),
            tag(w),
            key,
        ));
        // the bottom line, broken where a door reaches the floor (side faces only)
        let along = (pc.q - pc.p).normalize_or_zero();
        gaps.clear();
        if fp.dir.perp_dot(along).abs() < 1e-3 {
            let (tp, tq) = (fp.t(pc.p), fp.t(pc.q));
            let (lo, hi) = (tp.min(tq), tp.max(tq));
            gaps.extend(
                holes[w]
                    .iter()
                    .filter(|h| h.opening.sill <= EPS && h.e > lo && h.s < hi)
                    .map(|h| (h.s.max(lo), h.e.min(hi))),
            );
            let mut t = lo;
            for &(s, e) in gaps.iter() {
                if s > t + EPS {
                    segs.push(Seg::new(
                        at_t(fp, pc.p, pc.q, t).extend(z0),
                        at_t(fp, pc.p, pc.q, s).extend(z0),
                        tag(w),
                        key,
                    ));
                }
                t = t.max(e);
            }
            if hi > t + EPS {
                segs.push(Seg::new(
                    at_t(fp, pc.p, pc.q, t).extend(z0),
                    at_t(fp, pc.p, pc.q, hi).extend(z0),
                    tag(w),
                    key,
                ));
            }
        } else {
            segs.push(Seg::new(pc.p.extend(z0), pc.q.extend(z0), tag(w), key));
        }
    }
    // verticals at the corners of the boundary
    let cos_corner = CORNER_DEG.to_radians().cos();
    for pc in &pieces {
        let d = (pc.q - pc.p).normalize_or_zero();
        let next = pieces
            .iter()
            .filter(|o| o.p.distance(pc.q) < LINK_M)
            .min_by(|a, b| {
                // at a vertex several pieces may start: take the sharpest left turn, which
                // keeps to one boundary loop
                let turn = |o: &Piece| d.perp_dot((o.q - o.p).normalize_or_zero());
                turn(b).total_cmp(&turn(a))
            });
        let (wa, za) = (pc.wall, top(pc.wall));
        match next {
            Some(o) => {
                let (wb, zb) = (o.wall, top(o.wall));
                let dn = (o.q - o.p).normalize_or_zero();
                if d.dot(dn) < cos_corner {
                    segs.push(Seg {
                        a: pc.q.extend(z0),
                        b: pc.q.extend(za.max(zb)),
                        tag: tag(wa),
                        tag2: tag(wb),
                        key: chains[wa],
                    });
                } else if (za - zb).abs() > EPS {
                    let tall = if za > zb { wa } else { wb };
                    segs.push(Seg::new(
                        pc.q.extend(za.min(zb)),
                        pc.q.extend(za.max(zb)),
                        tag(tall),
                        chains[tall],
                    ));
                }
            }
            None => segs.push(Seg::new(
                pc.q.extend(z0),
                pc.q.extend(za),
                tag(wa),
                chains[wa],
            )),
        }
    }
    // a lower wall's top meets a taller neighbour's face: the crease across its end
    for (w, (fp, wall)) in fps.iter().zip(&floor.walls).enumerate() {
        let own = top(w);
        let taller_at = |node: &crate::model::NodeId| {
            floor.walls.iter().any(|o| {
                (o.from == *node || o.to == *node)
                    && floor.elevation + floor.wall_height(o) > own + EPS
            })
        };
        let (ta, tb) = (taller_at(&wall.from), taller_at(&wall.to));
        if !(ta || tb) {
            continue;
        }
        let n = fp.pts.len();
        let b = floor.nodes.get(&wall.to).map(|&p| Vec2::from(p));
        for k in 0..n {
            if fp.kinds[k] != EdgeKind::Joint {
                continue;
            }
            let (p, q) = (fp.pts[k], fp.pts[(k + 1) % n]);
            let mid = (p + q) / 2.0;
            let near_b = b.is_some_and(|b| mid.distance(b) < mid.distance(fp.a));
            if (near_b && tb) || (!near_b && ta) {
                segs.push(Seg::new(p.extend(own), q.extend(own), tag(w), chains[w]));
            }
        }
    }
    // openings: jambs, sills, lintels and the reveal corners across the wall
    for (w, (fp, hs)) in fps.iter().zip(&holes).enumerate() {
        let (z1, key) = (top(w), chains[w]);
        let n = fp.dir.perp() * fp.half;
        for h in hs {
            let sill = z0 + h.opening.sill;
            let lintel = (sill + h.opening.height).min(z1);
            let raised = h.opening.sill > EPS;
            let below_top = lintel < z1 - EPS;
            let at = |t: f32, side: f32, z: f32| (fp.a + fp.dir * t + n * side).extend(z);
            let mut push = |a: Vec3, b: Vec3| segs.push(Seg::new(a, b, tag(w), key));
            for side in [-1.0, 1.0] {
                for t in [h.s, h.e] {
                    push(at(t, side, sill), at(t, side, lintel));
                }
                if raised {
                    push(at(h.s, side, sill), at(h.e, side, sill));
                }
                if below_top {
                    push(at(h.s, side, lintel), at(h.e, side, lintel));
                }
            }
            for t in [h.s, h.e] {
                push(at(t, -1.0, sill), at(t, 1.0, sill));
                if below_top {
                    push(at(t, -1.0, lintel), at(t, 1.0, lintel));
                }
            }
            // a window without a sash of its own (no contact): its frame on the reveals
            // and the glazing inset in the wall's middle, a mullion for a double window
            let o = h.opening;
            let leafless = o.contact.is_none() && o.contact_right.is_none();
            if o.kind != OpeningKind::Door && leafless {
                let rect = |push: &mut dyn FnMut(Vec3, Vec3), s: f32, e: f32, lo: f32, hi: f32| {
                    let c = |t: f32, z: f32| at(t, 0.0, z);
                    push(c(s, lo), c(e, lo));
                    push(c(e, lo), c(e, hi));
                    push(c(e, hi), c(s, hi));
                    push(c(s, hi), c(s, lo));
                };
                rect(&mut push, h.s, h.e, sill, lintel);
                let f = WINDOW_FRAME_M
                    .min((h.e - h.s) / 4.0)
                    .min((lintel - sill) / 4.0);
                rect(&mut push, h.s + f, h.e - f, sill + f, lintel - f);
                if o.kind == OpeningKind::DoubleWindow {
                    let mid = (h.s + h.e) / 2.0;
                    push(at(mid, 0.0, sill + f), at(mid, 0.0, lintel - f));
                }
            }
        }
    }
    Ok(merge_segments(&segs))
}

/// The frame width of a window's glazing line (metres).
const WINDOW_FRAME_M: f32 = 0.05;
/// Segments of a door's swing arc.
const SWING_SEGMENTS: usize = 12;

/// The plan symbol of every door (ADR 0064): the swing arc on the floor from the closed
/// leaf to the open one, and the open leaf as a line, as on a blueprint.
pub(crate) fn door_swings(floor: &Floor, pivots: &[crate::openings::OpeningPivot]) -> Vec<Seg> {
    let mut segs = Vec::new();
    for p in pivots.iter().filter(|p| p.kind == OpeningKind::Door) {
        let side = match p.swing {
            crate::model::Swing::Inward => p.inward,
            crate::model::Swing::Outward => -p.inward,
        };
        let z = floor.elevation + p.sill + SYMBOL_LIFT_M;
        let hinge = p.hinge_pos.truncate().extend(z);
        let at = |a: f32| hinge + (p.closed_dir * a.cos() + side * a.sin()) * p.width;
        let step = std::f32::consts::FRAC_PI_2 / SWING_SEGMENTS as f32;
        for i in 0..SWING_SEGMENTS {
            let a = i as f32 * step;
            segs.push(Seg::new(at(a), at(a + step), u32::MAX, 0));
        }
        segs.push(Seg::new(
            hinge,
            at(std::f32::consts::FRAC_PI_2),
            u32::MAX,
            0,
        ));
    }
    segs
}

/// Whether `p` lies inside `poly` or within `EPS` of its boundary.
fn inside_or_on(poly: &[Vec2], p: Vec2) -> bool {
    if crate::rooms::contains(poly, p) {
        return true;
    }
    let n = poly.len();
    (0..n).any(|i| {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
        (a + ab * t).distance(p) < EPS
    })
}

/// The parameters (0…1) where `p → q` crosses the edges of `poly`.
fn crossings(poly: &[Vec2], p: Vec2, q: Vec2, out: &mut Vec<f32>) {
    let d = q - p;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let e = b - a;
        let den = d.perp_dot(e);
        if den.abs() < 1e-9 {
            // parallel: the overlap's ends count
            if d.perp_dot(a - p).abs() < EPS {
                let len2 = d.length_squared().max(1e-12);
                for c in [a, b] {
                    let t = (c - p).dot(d) / len2;
                    if (0.0..=1.0).contains(&t) {
                        out.push(t);
                    }
                }
            }
            continue;
        }
        let t = (a - p).perp_dot(e) / den;
        let u = (a - p).perp_dot(d) / den;
        if (-1e-6..=1.0 + 1e-6).contains(&u) && (0.0..=1.0).contains(&t) {
            out.push(t);
        }
    }
}

/// How far an outdoor slab sits below its floor's elevation, so a terrace polygon that
/// overlaps a room never fights with the room's slab (ADR 0063).
pub const OUTDOOR_DROP_M: f32 = 0.02;

/// The floor outlines (ADR 0063): each room polygon's edges where no wall stands (an
/// edge along a wall is the wall's bottom line already; across a doorway it would be a
/// stray line). Outdoor outlines also leave out what lies in an indoor room, and sit at
/// the dropped slab height.
pub(crate) fn floor_outline(floor: &Floor, fps: &[Footprint]) -> Vec<Seg> {
    let rooms: Vec<(bool, Vec<Vec2>)> = floor
        .rooms
        .iter()
        .map(|r| {
            let pts: Vec<Vec2> = r
                .boundary
                .iter()
                .filter_map(|n| floor.nodes.get(n))
                .map(|&p| Vec2::from(p))
                .collect();
            (r.outdoor, pts)
        })
        .collect();
    let mut segs = Vec::new();
    let mut cuts: Vec<f32> = Vec::new();
    for (outdoor, pts) in &rooms {
        let z = if *outdoor {
            floor.elevation - OUTDOOR_DROP_M
        } else {
            floor.elevation
        };
        let n = pts.len();
        if n < 3 {
            continue;
        }
        for i in 0..n {
            let (p, q) = (pts[i], pts[(i + 1) % n]);
            if p.distance(q) < JOIN_M {
                continue;
            }
            cuts.clear();
            cuts.extend([0.0, 1.0]);
            for fp in fps {
                crossings(&fp.pts, p, q, &mut cuts);
            }
            if *outdoor {
                for (o, poly) in &rooms {
                    if !o {
                        crossings(poly, p, q, &mut cuts);
                    }
                }
            }
            cuts.sort_by(f32::total_cmp);
            cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
            for pair in cuts.windows(2) {
                let (u, v) = (pair[0], pair[1]);
                let m = p + (q - p) * ((u + v) / 2.0);
                let walled = fps.iter().any(|fp| inside_or_on(&fp.pts, m));
                let indoors = *outdoor
                    && rooms
                        .iter()
                        .any(|(o, poly)| !o && crate::rooms::contains(poly, m));
                if !walled && !indoors {
                    let a = p + (q - p) * u;
                    let b = p + (q - p) * v;
                    segs.push(Seg::new(a.extend(z), b.extend(z), u32::MAX, 0));
                }
            }
        }
    }
    merge_segments(&segs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn s(a: [f32; 3], b: [f32; 3], tag: u32) -> Seg {
        Seg::new(Vec3::from(a), Vec3::from(b), tag, 0)
    }

    fn ends(v: &[Seg]) -> Vec<([f32; 3], [f32; 3])> {
        v.iter()
            .map(|s| {
                let r = |p: Vec3| (p * 1e4).round().to_array().map(|c| c / 1e4);
                (r(s.a), r(s.b))
            })
            .collect()
    }

    #[test]
    fn duplicates_collapse() {
        let out = merge_segments(&[
            s([0.0, 0.0, 2.5], [4.0, 0.0, 2.5], 1),
            s([4.0, 0.0, 2.5], [0.0, 0.0, 2.5], 2),
            s([0.0, 0.0, 2.5], [4.0, 0.0, 2.5], 3),
        ]);
        assert_eq!(ends(&out), [([0.0, 0.0, 2.5], [4.0, 0.0, 2.5])]);
        assert_eq!(out[0].tag, 1, "the first piece's tag");
    }

    #[test]
    fn collinear_touching_pieces_join() {
        let out = merge_segments(&[
            s([0.0, 1.0, 0.0], [0.0, 1.0, 0.9], 0),
            s([0.0, 1.0, 0.9], [0.0, 1.0, 2.1], 0),
            s([0.0, 1.0, 2.1], [0.0, 1.0, 2.5], 0),
        ]);
        assert_eq!(ends(&out), [([0.0, 1.0, 0.0], [0.0, 1.0, 2.5])]);
    }

    #[test]
    fn overlapping_pieces_join() {
        let out = merge_segments(&[
            s([0.0, 0.0, 0.0], [3.0, 0.0, 0.0], 0),
            s([2.0, 0.0, 0.0], [5.0, 0.0, 0.0], 0),
        ]);
        assert_eq!(ends(&out), [([0.0, 0.0, 0.0], [5.0, 0.0, 0.0])]);
    }

    #[test]
    fn gaps_stay_open() {
        let out = merge_segments(&[
            s([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0),
            s([2.0, 0.0, 0.0], [3.0, 0.0, 0.0], 0),
        ]);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn different_keys_never_merge() {
        let mut b = s([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0);
        b.key = 7;
        let out = merge_segments(&[s([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0), b]);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn parallel_lines_stay_apart() {
        let out = merge_segments(&[
            s([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0),
            s([0.0, 0.01, 0.0], [1.0, 0.01, 0.0], 0),
            s([0.0, 0.0, 0.01], [1.0, 0.0, 0.01], 0),
        ]);
        assert_eq!(out.len(), 3);
    }

    #[test]
    fn zero_length_segments_are_dropped() {
        assert!(merge_segments(&[s([1.0, 1.0, 1.0], [1.0, 1.0, 1.0], 0)]).is_empty());
    }

    /// Whether `t` lies in one of the closed intervals.
    fn covered(spans: &[(f32, f32)], t: f32) -> bool {
        spans.iter().any(|&(a, b)| t >= a && t <= b)
    }

    proptest! {
        /// The merged runs cover exactly the inputs' union, are disjoint and sorted.
        #[test]
        fn merge_preserves_covered_set(
            raw in proptest::collection::vec((-50i32..50, 1i32..20), 1..12),
            angle in 0.0f32..std::f32::consts::TAU,
        ) {
            let dir = Vec3::new(angle.cos(), angle.sin(), 0.0);
            let origin = Vec3::new(1.5, -2.0, 2.5);
            let spans: Vec<(f32, f32)> = raw
                .iter()
                .map(|&(start, len)| (start as f32 * 0.1, (start + len) as f32 * 0.1))
                .collect();
            let segs: Vec<Seg> = spans
                .iter()
                .enumerate()
                .map(|(i, &(a, b))| {
                    // alternate the direction: reversed segments count the same
                    let (p, q) = (origin + dir * a, origin + dir * b);
                    if i % 2 == 0 { Seg::new(p, q, 0, 0) } else { Seg::new(q, p, 0, 0) }
                })
                .collect();
            let out = merge_segments(&segs);
            let mut runs: Vec<(f32, f32)> = out
                .iter()
                .map(|s| {
                    let (a, b) = ((s.a - origin).dot(dir), (s.b - origin).dot(dir));
                    (a.min(b), a.max(b))
                })
                .collect();
            runs.sort_by(|x, y| x.0.total_cmp(&y.0));
            for w in runs.windows(2) {
                prop_assert!(w[0].1 < w[1].0, "runs overlap or touch: {:?}", runs);
            }
            // sample between the 0.1 m grid points: in a run ⇔ in an input
            for k in -500..700 {
                let t = k as f32 * 0.1 + 0.05;
                prop_assert_eq!(covered(&runs, t), covered(&spans, t), "t = {}", t);
            }
        }
    }
}
