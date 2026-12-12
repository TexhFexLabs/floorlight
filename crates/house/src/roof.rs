//! Roofs (P7.6.1, plan decision D14; hip and shed in 1.3): a flat slab, a gable, a hip
//! or a shed roof over a floor's walls.
//! Built with the rest of the floor geometry, so only on edits.

use glam::{Vec2, Vec3};

use crate::edges::feature_edges;
use crate::mesh::Mesh;
use crate::model::{Floor, Roof, RoofKind};

/// `Mesh::wall_index` of roof vertices (and the tag of roof feature edges).
pub const ROOF_TAG: u32 = u32::MAX - 1;

/// A roof's triangles and its feature edges.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoofGeometry {
    pub mesh: Mesh,
    /// Taken from the outside faces only: the two-sided gable sheets would make every
    /// edge non-manifold (and so a feature edge).
    pub edges: Vec<[Vec3; 2]>,
}

/// The roof of `floor` over its outer outlines (counter-clockwise rings of the outer wall
/// faces). Empty without a roof or without walls.
pub fn build_roof(floor: &Floor, outlines: &[Vec<Vec2>], edge_angle_deg: f32) -> RoofGeometry {
    let mut out = Mesh::default();
    let mut back = Mesh::default();
    let Some(roof) = floor.roof else {
        return RoofGeometry::default();
    };
    if outlines.is_empty() {
        return RoofGeometry::default();
    }
    // the roof sits on the highest wall, so no wall pokes through it
    let eaves = floor.elevation
        + floor
            .walls
            .iter()
            .map(|w| floor.wall_height(w))
            .fold(floor.height, f32::max);
    match roof.kind {
        RoofKind::Flat { thickness } => {
            for ring in outlines {
                flat(&mut out, &grow(ring, roof.overhang), eaves, thickness);
            }
        }
        RoofKind::Gable {
            ridge_deg,
            pitch_deg,
        } => gable(
            [&mut out, &mut back],
            outlines,
            &roof,
            ridge_deg,
            pitch_deg,
            eaves,
        ),
        RoofKind::Hip { pitch_deg } => {
            hip([&mut out, &mut back], outlines, &roof, pitch_deg, eaves)
        }
        RoofKind::Shed { dir_deg, pitch_deg } => shed(
            [&mut out, &mut back],
            outlines,
            &roof,
            dir_deg,
            pitch_deg,
            eaves,
        ),
    }
    let edges = feature_edges(&out, edge_angle_deg);
    out.append(&back);
    RoofGeometry { mesh: out, edges }
}

/// A slab between `z` and `z + thickness` over a counter-clockwise ring.
fn flat(out: &mut Mesh, ring: &[Vec2], z: f32, thickness: f32) {
    let top = z + thickness;
    out.polygon(ring, top, true, ROOF_TAG);
    out.polygon(ring, z, false, ROOF_TAG);
    let n = ring.len();
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let d = (b - a).normalize_or_zero();
        // counter-clockwise: the outside is on the right
        let normal = Vec3::new(d.y, -d.x, 0.0);
        out.quad_facing(
            [a.extend(z), b.extend(z), b.extend(top), a.extend(top)],
            normal,
            ROOF_TAG,
        );
    }
}

/// Two slopes over the bounding rectangle of every outline (in the ridge's frame) and a
/// gable triangle at each end, on the end walls' outer faces. The slopes reach `overhang`
/// past the rectangle on all four sides and keep falling past the eaves line. Outside
/// faces go to `out`, their backs (seen from below and inside) to `back`.
fn gable(
    [out, back]: [&mut Mesh; 2],
    outlines: &[Vec<Vec2>],
    roof: &Roof,
    ridge_deg: f32,
    pitch_deg: f32,
    z: f32,
) {
    let (sin, cos) = ridge_deg.to_radians().sin_cos();
    // u along the ridge, v across it
    let (u, v) = (Vec2::new(cos, sin), Vec2::new(-sin, cos));
    let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
    for p in outlines.iter().flatten() {
        let q = Vec2::new(p.dot(u), p.dot(v));
        lo = lo.min(q);
        hi = hi.max(q);
    }
    let tan = pitch_deg.to_radians().tan();
    let mid = (lo.y + hi.y) / 2.0;
    let ridge = z + (hi.y - lo.y) / 2.0 * tan;
    let ov = roof.overhang;
    let low = z - ov * tan;
    let world = |x: f32, y: f32, h: f32| (u * x + v * y).extend(h);
    let (x0, x1) = (lo.x - ov, hi.x + ov);
    let up = Vec3::Z * pitch_deg.to_radians().cos();
    let side = pitch_deg.to_radians().sin();
    for (edge, dir) in [(lo.y - ov, -1.0f32), (hi.y + ov, 1.0)] {
        let quad = [
            world(x0, edge, low),
            world(x1, edge, low),
            world(x1, mid, ridge),
            world(x0, mid, ridge),
        ];
        let n = (v * dir * side).extend(0.0) + up;
        out.quad_facing(quad, n, ROOF_TAG);
        back.quad_facing(quad, -n, ROOF_TAG);
    }
    for (x, dir) in [(lo.x, -1.0f32), (hi.x, 1.0)] {
        let tri = [world(x, lo.y, z), world(x, hi.y, z), world(x, mid, ridge)];
        let n = (u * dir).extend(0.0);
        out.triangle_facing(tri, n, ROOF_TAG);
        back.triangle_facing(tri, -n, ROOF_TAG);
    }
}

/// The bounding rectangle of every outline in the frame `(u, v)`: (lo, hi) in (u, v).
fn frame_bounds(outlines: &[Vec<Vec2>], u: Vec2, v: Vec2) -> (Vec2, Vec2) {
    let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
    for p in outlines.iter().flatten() {
        let q = Vec2::new(p.dot(u), p.dot(v));
        lo = lo.min(q);
        hi = hi.max(q);
    }
    (lo, hi)
}

/// The outward, upward normal of a sloped face: from its winding, flipped up.
fn up_normal(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let n = (b - a).cross(c - a).normalize_or_zero();
    if n.z < 0.0 { -n } else { n }
}

/// Four slopes over the bounding rectangle of every outline, each at `pitch_deg`, meeting
/// at a ridge along the rectangle's long side (a pyramid over a square). Like the gable,
/// the slopes reach `overhang` past the rectangle and keep falling past the eaves line.
fn hip([out, back]: [&mut Mesh; 2], outlines: &[Vec<Vec2>], roof: &Roof, pitch_deg: f32, z: f32) {
    let (lo, hi) = frame_bounds(outlines, Vec2::X, Vec2::Y);
    // x along the long side
    let (u, v) = if hi.x - lo.x >= hi.y - lo.y {
        (Vec2::X, Vec2::Y)
    } else {
        (Vec2::Y, Vec2::NEG_X)
    };
    let (lo, hi) = frame_bounds(outlines, u, v);
    let ov = roof.overhang;
    let tan = pitch_deg.to_radians().tan();
    let (x0, x1, y0, y1) = (lo.x - ov, hi.x + ov, lo.y - ov, hi.y + ov);
    let half = (y1 - y0) / 2.0;
    let low = z - ov * tan;
    let ridge = low + half * tan;
    let mid = (y0 + y1) / 2.0;
    let world = |x: f32, y: f32, h: f32| (u * x + v * y).extend(h);
    let (r0, r1) = (world(x0 + half, mid, ridge), world(x1 - half, mid, ridge));
    let corners = [
        world(x0, y0, low),
        world(x1, y0, low),
        world(x1, y1, low),
        world(x0, y1, low),
    ];
    let mut face = |pts: &[Vec3]| {
        let n = up_normal(pts[0], pts[1], pts[2]);
        match pts {
            [a, b, c] => {
                out.triangle_facing([*a, *b, *c], n, ROOF_TAG);
                back.triangle_facing([*a, *b, *c], -n, ROOF_TAG);
            }
            [a, b, c, d] => {
                out.quad_facing([*a, *b, *c, *d], n, ROOF_TAG);
                back.quad_facing([*a, *b, *c, *d], -n, ROOF_TAG);
            }
            _ => {}
        }
    };
    let [c0, c1, c2, c3] = corners;
    // the long slopes (trapezoids; triangles when the footprint is square)
    if r0.distance(r1) > 1e-4 {
        face(&[c0, c1, r1, r0]);
        face(&[c2, c3, r0, r1]);
    } else {
        face(&[c0, c1, r0]);
        face(&[c2, c3, r0]);
    }
    // the hips at the ends
    face(&[c3, c0, r0]);
    face(&[c1, c2, r1]);
}

/// One slope rising towards `dir_deg` (counter-clockwise from +X) over the bounding
/// rectangle of every outline, with the walls closed up to it: a triangle on each side
/// and a rectangle along the high end, on the outer wall faces.
fn shed(
    [out, back]: [&mut Mesh; 2],
    outlines: &[Vec<Vec2>],
    roof: &Roof,
    dir_deg: f32,
    pitch_deg: f32,
    z: f32,
) {
    let (sin, cos) = dir_deg.to_radians().sin_cos();
    // u rises, v across
    let (u, v) = (Vec2::new(cos, sin), Vec2::new(-sin, cos));
    let (lo, hi) = frame_bounds(outlines, u, v);
    let ov = roof.overhang;
    let tan = pitch_deg.to_radians().tan();
    let world = |x: f32, y: f32, h: f32| (u * x + v * y).extend(h);
    let height = |x: f32| z + (x - lo.x) * tan;
    let (x0, x1, y0, y1) = (lo.x - ov, hi.x + ov, lo.y - ov, hi.y + ov);
    let top = [
        world(x0, y0, height(x0)),
        world(x1, y0, height(x1)),
        world(x1, y1, height(x1)),
        world(x0, y1, height(x0)),
    ];
    let n = up_normal(top[0], top[1], top[2]);
    out.quad_facing(top, n, ROOF_TAG);
    back.quad_facing(top, -n, ROOF_TAG);
    // the side walls up to the slope, and the high end
    for (y, dir) in [(lo.y, -1.0f32), (hi.y, 1.0)] {
        let tri = [
            world(lo.x, y, z),
            world(hi.x, y, z),
            world(hi.x, y, height(hi.x)),
        ];
        let n = (v * dir).extend(0.0);
        out.triangle_facing(tri, n, ROOF_TAG);
        back.triangle_facing(tri, -n, ROOF_TAG);
    }
    let end = [
        world(hi.x, lo.y, z),
        world(hi.x, hi.y, z),
        world(hi.x, hi.y, height(hi.x)),
        world(hi.x, lo.y, height(hi.x)),
    ];
    let n = u.extend(0.0);
    out.quad_facing(end, n, ROOF_TAG);
    back.quad_facing(end, -n, ROOF_TAG);
}

/// A counter-clockwise ring moved outward by `by` (mitred corners). Falls back to the ring
/// itself when the grown ring would cross itself (tight notches with a large overhang).
fn grow(ring: &[Vec2], by: f32) -> Vec<Vec2> {
    let n = ring.len();
    if by <= 0.0 || n < 3 {
        return ring.to_vec();
    }
    let right = |a: Vec2, b: Vec2| {
        let d = (b - a).normalize_or_zero();
        Vec2::new(d.y, -d.x)
    };
    let grown: Vec<Vec2> = (0..n)
        .map(|i| {
            let (p, a, b) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
            let (n0, n1) = (right(p, a), right(a, b));
            // the mitre: |offset| = by / cos(half the turn), capped for spikes
            a + (n0 + n1) * by / (1.0 + n0.dot(n1)).max(0.25)
        })
        .collect();
    if is_simple(&grown) {
        grown
    } else {
        ring.to_vec()
    }
}

/// No two non-adjacent edges of the ring cross or touch.
pub(crate) fn is_simple(ring: &[Vec2]) -> bool {
    let n = ring.len();
    let cross = |o: Vec2, a: Vec2, b: Vec2| (a - o).perp_dot(b - o);
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        for j in i + 1..n {
            if j == i + 1 || (i == 0 && j == n - 1) {
                continue;
            }
            let (c, d) = (ring[j], ring[(j + 1) % n]);
            let (d1, d2) = (cross(a, b, c), cross(a, b, d));
            let (d3, d4) = (cross(c, d, a), cross(c, d, b));
            let touch = if [d1, d2, d3, d4].iter().all(|x| x.abs() < 1e-9) {
                // collinear: they meet only if their spans along the line overlap
                let dir = b - a;
                let (t0, t1) = ((c - a).dot(dir), (d - a).dot(dir));
                t0.max(t1) >= 0.0 && t0.min(t1) <= dir.length_squared()
            } else {
                d1 * d2 <= 0.0 && d3 * d4 <= 0.0
            };
            if touch {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grow_moves_a_square_outward() {
        let sq = [
            Vec2::ZERO,
            Vec2::new(2.0, 0.0),
            Vec2::new(2.0, 2.0),
            Vec2::new(0.0, 2.0),
        ];
        let g = grow(&sq, 0.5);
        assert!(g[0].distance(Vec2::splat(-0.5)) < 1e-5, "{g:?}");
        assert!(g[2].distance(Vec2::splat(2.5)) < 1e-5, "{g:?}");
    }

    #[test]
    fn grow_falls_back_when_the_ring_would_cross_itself() {
        // a U with a 0.2 m slot: 0.5 m of overhang closes the slot
        let u = [
            Vec2::ZERO,
            Vec2::new(3.0, 0.0),
            Vec2::new(3.0, 3.0),
            Vec2::new(1.6, 3.0),
            Vec2::new(1.6, 1.0),
            Vec2::new(1.4, 1.0),
            Vec2::new(1.4, 3.0),
            Vec2::new(0.0, 3.0),
        ];
        assert_eq!(grow(&u, 0.5), u.to_vec());
        assert_ne!(grow(&u, 0.05), u.to_vec());
    }
}
