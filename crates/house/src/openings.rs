//! Door and window openings: validation, hole cutting and hinge pivots.

use glam::{Vec2, Vec3};

use crate::mesh::Mesh;
use crate::model::{Floor, Hinge, Opening, OpeningId, OpeningKind, Swing, Wall};
use crate::walls::{Footprint, GeometryError, extrude_edge, footprints};

const EPS: f32 = 1e-4;

/// Where and how an opening's leaf rotates (for the swing animation, P2.1.3).
#[derive(Clone, Debug, PartialEq)]
pub struct OpeningPivot {
    pub id: OpeningId,
    /// On the wall's centre line at the hinge edge, at sill height (world coordinates).
    pub hinge_pos: Vec3,
    /// Rotation axis (vertical).
    pub axis: Vec3,
    /// Direction from the hinge along the closed leaf.
    pub closed_dir: Vec3,
    /// The side the opening swings to when `swing == Inward`: the wall's left side,
    /// looking from `from` to `to`.
    pub inward: Vec3,
    pub width: f32,
    pub height: f32,
    pub sill: f32,
    pub kind: OpeningKind,
    pub swing: Swing,
}

/// An opening in axis coordinates.
pub(crate) struct Hole<'a> {
    pub s: f32,
    pub e: f32,
    pub opening: &'a Opening,
}

fn bad(o: &Opening) -> GeometryError {
    GeometryError::InvalidOpening {
        id: o.id.as_str().into(),
    }
}

/// Validates a wall's openings and returns them sorted along the axis.
pub(crate) fn wall_holes<'a>(
    fp: &Footprint,
    w: &'a Wall,
    height: f32,
) -> Result<Vec<Hole<'a>>, GeometryError> {
    let (lo, hi) = fp.clear_span();
    let mut holes: Vec<Hole<'a>> = w
        .openings
        .iter()
        .map(|o| Hole {
            s: o.offset,
            e: o.offset + o.width,
            opening: o,
        })
        .collect();
    holes.sort_by(|a, b| a.s.total_cmp(&b.s));
    for (k, h) in holes.iter().enumerate() {
        let o = h.opening;
        if !(h.s.is_finite() && h.e.is_finite())
            || h.s < lo - EPS
            || h.e > hi + EPS
            || o.width <= 0.0
            || o.sill < 0.0
            || o.height <= 0.0
            || o.sill + o.height > height + EPS
        {
            return Err(bad(o));
        }
        if k > 0 && h.s < holes[k - 1].e - EPS {
            return Err(bad(o));
        }
    }
    Ok(holes)
}

/// Extrudes one long face, leaving the holes open (only sill and lintel parts remain there).
/// Every piece is split at all sill and lintel heights of the wall, so neighbouring faces
/// share their edges exactly (feature-edge extraction sees no T-junctions).
#[allow(clippy::too_many_arguments)]
pub(crate) fn extrude_side(
    mesh: &mut Mesh,
    fp: &Footprint,
    p: Vec2,
    q: Vec2,
    holes: &[Hole<'_>],
    z0: f32,
    z1: f32,
    tag: u32,
) {
    let (tp, tq) = (fp.t(p), fp.t(q));
    if (tq - tp).abs() < 1e-9 {
        return;
    }
    let at = |t: f32| p + (q - p) * ((t - tp) / (tq - tp));
    let (lo, hi) = (tp.min(tq), tp.max(tq));
    let mut cuts: Vec<f32> = vec![lo, hi];
    let mut levels: Vec<f32> = vec![z0, z1];
    for h in holes {
        cuts.extend([h.s.clamp(lo, hi), h.e.clamp(lo, hi)]);
        let sill = z0 + h.opening.sill;
        levels.extend([sill, (sill + h.opening.height).min(z1)]);
    }
    cuts.sort_by(f32::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    levels.sort_by(f32::total_cmp);
    levels.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    for pair in cuts.windows(2) {
        let (u, v) = (pair[0], pair[1]);
        let (from, to) = if tp < tq {
            (at(u), at(v))
        } else {
            (at(v), at(u))
        };
        let mid = (u + v) / 2.0;
        let hole = holes.iter().find(|h| mid > h.s && mid < h.e);
        for band in levels.windows(2) {
            let (zl, zh) = (band[0], band[1]);
            let open = hole.is_some_and(|h| {
                let sill = z0 + h.opening.sill;
                let zm = (zl + zh) / 2.0;
                zm > sill && zm < sill + h.opening.height
            });
            if !open {
                extrude_edge(mesh, from, to, zl, zh, tag);
            }
        }
    }
}

/// The faces inside the hole: two jambs, the sill (if raised) and the lintel underside.
pub(crate) fn reveals(mesh: &mut Mesh, fp: &Footprint, h: &Hole<'_>, z0: f32, z1: f32, tag: u32) {
    let n = fp.dir.perp() * fp.half;
    let minus = |t: f32| fp.a + fp.dir * t - n;
    let plus = |t: f32| fp.a + fp.dir * t + n;
    let sill = z0 + h.opening.sill;
    let top = (sill + h.opening.height).min(z1);
    let d = fp.dir.extend(0.0);
    for (t, normal) in [(h.s, d), (h.e, -d)] {
        let (a, b) = (minus(t), plus(t));
        mesh.quad_facing(
            [a.extend(sill), b.extend(sill), b.extend(top), a.extend(top)],
            normal,
            tag,
        );
    }
    let ring = |z: f32| {
        [
            minus(h.s).extend(z),
            minus(h.e).extend(z),
            plus(h.e).extend(z),
            plus(h.s).extend(z),
        ]
    };
    if h.opening.sill > EPS {
        mesh.quad_facing(ring(sill), Vec3::Z, tag);
    }
    if top < z1 - EPS {
        mesh.quad_facing(ring(top), Vec3::NEG_Z, tag);
    }
}

/// Hinge pivots of all openings on a floor.
pub fn opening_pivots(floor: &Floor) -> Result<Vec<OpeningPivot>, GeometryError> {
    let fps = footprints(floor)?;
    let mut out = Vec::new();
    for (fp, w) in fps.iter().zip(&floor.walls) {
        for h in wall_holes(fp, w, floor.wall_height(w))? {
            let o = h.opening;
            // double casement windows always hinge at both outer edges: sash 0 at `h.s`
            // (left along `from -> to`), sash 1 at `h.e` (right), regardless of `hinge` (F14)
            let (t, closed) = if o.kind == OpeningKind::DoubleWindow {
                (h.s, fp.dir)
            } else {
                match o.hinge {
                    Hinge::Left => (h.s, fp.dir),
                    Hinge::Right => (h.e, -fp.dir),
                }
            };
            out.push(OpeningPivot {
                id: o.id.clone(),
                hinge_pos: (fp.a + fp.dir * t).extend(floor.elevation + o.sill),
                axis: Vec3::Z,
                closed_dir: closed.extend(0.0),
                inward: fp.dir.perp().extend(0.0),
                width: o.width,
                height: o.height,
                sill: o.sill,
                kind: o.kind,
                swing: o.swing,
            });
        }
    }
    Ok(out)
}
