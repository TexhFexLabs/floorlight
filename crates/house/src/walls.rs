//! Wall footprints with mitered joins, and their extrusion.
//!
//! Per node, the incident walls are sorted by angle. Between two angularly adjacent walls
//! the left offset line of one meets the right offset line of the next; that point is the
//! corner both footprints share. So every wall keeps its own, non-overlapping footprint,
//! which cutaway and picking need.
//!
//! Special cases:
//! - one wall at a node: a square end cap;
//! - two nearly collinear walls (< 1°): the corner is on the perpendicular through the node;
//! - a reflex corner whose miter would be longer than 3 × the thickness: a bevel;
//! - nodes with three or more walls (and bevels): the node centre joins the footprints, so
//!   no hole remains.

use std::collections::HashMap;
use std::fmt;

use glam::Vec2;

use crate::mesh::{Mesh, WallMesh};
use crate::model::{Floor, NodeId, WallId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GeometryError {
    /// The opening overlaps another one or does not fit into its wall.
    InvalidOpening { id: Box<str> },
    /// The wall is too short for its joins, overlaps another wall, or references bad nodes.
    DegenerateWall { id: Box<str> },
}

impl fmt::Display for GeometryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidOpening { id } => write!(f, "opening `{id}` does not fit into its wall"),
            Self::DegenerateWall { id } => {
                write!(f, "wall `{id}` is too short or overlaps another wall")
            }
        }
    }
}

impl std::error::Error for GeometryError {}

/// What the polygon edge starting at a point is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EdgeKind {
    /// One of the two long faces (`-n` side from A to B, `+n` side from B to A).
    Side,
    /// The square end of a free wall end.
    Cap,
    /// A bevel face at a sharp reflex corner.
    Bevel,
    /// Shared with another wall at a junction: never visible, not extruded.
    Joint,
}

/// A wall footprint: CCW polygon, the kind of each edge (edge `i` runs from `pts[i]` to
/// `pts[i + 1]`), and the wall axis.
#[derive(Clone, Debug)]
pub(crate) struct Footprint {
    pub pts: Vec<Vec2>,
    pub kinds: Vec<EdgeKind>,
    /// The `from` node.
    pub a: Vec2,
    /// Unit direction `from → to`.
    pub dir: Vec2,
    /// Half the thickness.
    pub half: f32,
}

impl Footprint {
    /// Position along the axis, measured from `a`.
    pub fn t(&self, p: Vec2) -> f32 {
        (p - self.a).dot(self.dir)
    }

    /// The axis interval in which both long faces exist (outside the junctions).
    pub fn clear_span(&self) -> (f32, f32) {
        let n = self.pts.len();
        let mut lo = f32::MIN;
        let mut hi = f32::MAX;
        for k in 0..n {
            if self.kinds[k] == EdgeKind::Side {
                let (tp, tq) = (self.t(self.pts[k]), self.t(self.pts[(k + 1) % n]));
                lo = lo.max(tp.min(tq));
                hi = hi.min(tp.max(tq));
            }
        }
        (lo, hi)
    }
}

const COLLINEAR_SIN: f32 = 0.017_452_4; // sin(1°)
const MAX_MITER_FACTOR: f32 = 3.0;

/// Corner points of one wall end on its left / right side (relative to the direction
/// leaving the node), ordered body → junction for `left` and junction → body for `right`.
#[derive(Clone, Debug, Default)]
struct End {
    left: Vec<Vec2>,
    right: Vec<Vec2>,
    with_node: bool,
    free: bool,
}

fn left(u: Vec2) -> Vec2 {
    u.perp()
}

fn degenerate(id: &WallId) -> GeometryError {
    GeometryError::DegenerateWall {
        id: id.as_str().into(),
    }
}

/// Computes all ends at one node. `inc` holds (wall index, end 0/1, outgoing dir, half thickness).
fn node_ends(
    node: Vec2,
    inc: &mut [(usize, usize, Vec2, f32)],
    ends: &mut [[End; 2]],
    floor: &Floor,
) -> Result<(), GeometryError> {
    if let [(w, e, u, h)] = inc {
        let end = &mut ends[*w][*e];
        end.left = vec![node + left(*u) * *h];
        end.right = vec![node - left(*u) * *h];
        end.free = true;
        return Ok(());
    }
    inc.sort_by(|a, b| a.2.y.atan2(a.2.x).total_cmp(&b.2.y.atan2(b.2.x)));
    let many = inc.len() >= 3;
    let n = inc.len();
    for k in 0..n {
        let (wi, ei, ui, hi) = inc[k];
        let (wj, ej, uj, hj) = inc[(k + 1) % n];
        let cross = ui.perp_dot(uj);
        let dot = ui.dot(uj);
        // Counter-clockwise angle from ui to uj, in (0, 2π).
        let sector = cross.atan2(dot).rem_euclid(std::f32::consts::TAU);
        let pi = node + left(ui) * hi; // on wall i's left side line
        let pj = node - left(uj) * hj; // on wall j's right side line
        if cross.abs() < COLLINEAR_SIN {
            if dot > 0.0 {
                // Two walls leave the node in the same direction: they overlap.
                return Err(degenerate(&floor.walls[wi].id));
            }
            ends[wi][ei].left.push(pi);
            ends[wj][ej].right.insert(0, pj);
            continue;
        }
        let s = (pj - pi).perp_dot(uj) / cross;
        let corner = pi + ui * s;
        let limit = MAX_MITER_FACTOR * 2.0 * hi.max(hj);
        if sector > std::f32::consts::PI && corner.distance(node) > limit {
            let m = (pi + pj) * 0.5;
            ends[wi][ei].left.extend([pi, m]);
            ends[wj][ej].right.splice(0..0, [m, pj]);
            ends[wi][ei].with_node = true;
            ends[wj][ej].with_node = true;
        } else {
            ends[wi][ei].left.push(corner);
            ends[wj][ej].right.insert(0, corner);
        }
    }
    if many {
        for &(w, e, _, _) in inc.iter() {
            ends[w][e].with_node = true;
        }
    }
    Ok(())
}

/// Pushes a corner list; consecutive points inside a two-point list are a bevel edge.
fn push_corner(pts: &mut Vec<Vec2>, kinds: &mut Vec<EdgeKind>, list: &[Vec2], last: EdgeKind) {
    for (i, p) in list.iter().enumerate() {
        pts.push(*p);
        kinds.push(if i + 1 < list.len() {
            EdgeKind::Bevel
        } else {
            last
        });
    }
}

pub(crate) fn footprints(floor: &Floor) -> Result<Vec<Footprint>, GeometryError> {
    let mut ends: Vec<[End; 2]> = vec![Default::default(); floor.walls.len()];
    let mut at: HashMap<&NodeId, Vec<(usize, usize, Vec2, f32)>> = HashMap::new();
    for (i, w) in floor.walls.iter().enumerate() {
        let (Some(&a), Some(&b)) = (floor.nodes.get(&w.from), floor.nodes.get(&w.to)) else {
            return Err(degenerate(&w.id));
        };
        let (a, b) = (Vec2::from(a), Vec2::from(b));
        let d = (b - a).normalize_or_zero();
        if d == Vec2::ZERO || w.thickness <= 0.0 {
            return Err(degenerate(&w.id));
        }
        at.entry(&w.from)
            .or_default()
            .push((i, 0, d, w.thickness / 2.0));
        at.entry(&w.to)
            .or_default()
            .push((i, 1, -d, w.thickness / 2.0));
    }
    for (node, inc) in &mut at {
        let p = Vec2::from(floor.nodes[*node]);
        node_ends(p, inc, &mut ends, floor)?;
    }

    let mut out = Vec::with_capacity(floor.walls.len());
    for (i, w) in floor.walls.iter().enumerate() {
        let a = Vec2::from(floor.nodes[&w.from]);
        let b = Vec2::from(floor.nodes[&w.to]);
        let dir = (b - a).normalize();
        let [ea, eb] = &ends[i];
        // The joins at A must end before the joins at B begin.
        let proj = |p: &Vec2| (*p - a).dot(dir);
        let a_max = ea
            .left
            .iter()
            .chain(&ea.right)
            .map(proj)
            .fold(f32::MIN, f32::max);
        let b_min = eb
            .left
            .iter()
            .chain(&eb.right)
            .map(proj)
            .fold(f32::MAX, f32::min);
        if a_max > b_min - 1e-4 {
            return Err(degenerate(&w.id));
        }
        let joint = |e: &End| {
            if e.free {
                EdgeKind::Cap
            } else {
                EdgeKind::Joint
            }
        };
        let mut pts = Vec::new();
        let mut kinds = Vec::new();
        // -n side: A's right corner(s), then B's left corner(s)
        push_corner(&mut pts, &mut kinds, &ea.right, EdgeKind::Side);
        push_corner(&mut pts, &mut kinds, &eb.left, joint(eb));
        if eb.with_node {
            pts.push(b);
            kinds.push(EdgeKind::Joint);
        }
        // +n side: B's right corner(s), then A's left corner(s)
        push_corner(&mut pts, &mut kinds, &eb.right, EdgeKind::Side);
        push_corner(&mut pts, &mut kinds, &ea.left, joint(ea));
        if ea.with_node {
            pts.push(a);
            kinds.push(EdgeKind::Joint);
        }
        if pts.iter().any(|p| !p.is_finite()) {
            return Err(degenerate(&w.id));
        }
        out.push(Footprint {
            pts,
            kinds,
            a,
            dir,
            half: w.thickness / 2.0,
        });
    }
    Ok(out)
}

/// The footprint polygon of every wall: counter-clockwise, simple, non-overlapping.
pub fn wall_footprints(floor: &Floor) -> Result<Vec<(WallId, Vec<Vec2>)>, GeometryError> {
    Ok(footprints(floor)?
        .into_iter()
        .zip(&floor.walls)
        .map(|(fp, w)| (w.id.clone(), fp.pts))
        .collect())
}

/// Extrudes the footprints: one quad per edge plus a top cap, with door and window holes
/// cut into the long faces (sill, lintel and reveal faces included). Bottoms are skipped.
///
/// Joint faces (where two walls meet) become **end caps** on the wall's own slot (ADR
/// 0044, D29): while both walls are high they lie inside the solid; when the cutaway
/// lowers one wall, the high wall's cap closes the cut instead of showing its inside.
pub fn build_wall_mesh(floor: &Floor) -> Result<WallMesh, GeometryError> {
    wall_mesh(floor, true)
}

/// [`build_wall_mesh`] without the end caps at joints: the feature edges are taken from
/// this one, so two high walls show no line across their mitre (P8.9.1).
pub(crate) fn build_wall_mesh_for_edges(floor: &Floor) -> Result<WallMesh, GeometryError> {
    wall_mesh(floor, false)
}

fn wall_mesh(floor: &Floor, joint_caps: bool) -> Result<WallMesh, GeometryError> {
    let fps = footprints(floor)?;
    let mut out = WallMesh::default();
    for (i, (fp, w)) in fps.iter().zip(&floor.walls).enumerate() {
        let start = u32::try_from(out.mesh.indices.len()).expect("too many indices");
        let tag = u32::try_from(i).expect("too many walls");
        let z0 = floor.elevation;
        let z1 = floor.elevation + floor.wall_height(w);
        let holes = crate::openings::wall_holes(fp, w, z1 - z0)?;
        let n = fp.pts.len();
        for k in 0..n {
            let (p, q) = (fp.pts[k], fp.pts[(k + 1) % n]);
            match fp.kinds[k] {
                EdgeKind::Joint if !joint_caps => {}
                EdgeKind::Side if !holes.is_empty() => {
                    crate::openings::extrude_side(&mut out.mesh, fp, p, q, &holes, z0, z1, tag);
                }
                _ => extrude_edge(&mut out.mesh, p, q, z0, z1, tag),
            }
        }
        for hole in &holes {
            crate::openings::reveals(&mut out.mesh, fp, hole, z0, z1, tag);
        }
        out.mesh.polygon(&fp.pts, z1, true, tag);
        let end = u32::try_from(out.mesh.indices.len()).expect("too many indices");
        out.walls.push((w.id.clone(), start..end));
    }
    Ok(out)
}

/// A vertical quad over the edge `p → q` from `z0` to `z1`, facing outward (right of the
/// edge for a CCW polygon).
pub(crate) fn extrude_edge(mesh: &mut Mesh, p: Vec2, q: Vec2, z0: f32, z1: f32, tag: u32) {
    let e = q - p;
    if e.length_squared() < 1e-12 || z1 <= z0 {
        return;
    }
    let normal = Vec2::new(e.y, -e.x).normalize().extend(0.0);
    mesh.quad(
        [p.extend(z0), q.extend(z0), q.extend(z1), p.extend(z1)],
        normal,
        tag,
    );
}
