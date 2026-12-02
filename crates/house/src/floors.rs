//! Room floors, the shadow-only ceiling slab and the roof per floor, and the whole-house
//! build.

use std::collections::BTreeMap;

use glam::{Vec2, Vec3};

use crate::edges::feature_edges_tagged;
use crate::mesh::{Mesh, WallMesh};
use crate::model::{Floor, FloorId, House};
use crate::openings::{OpeningPivot, opening_pivots};
use crate::roof::{ROOF_TAG, build_roof};
use crate::walls::{EdgeKind, GeometryError, build_wall_mesh, footprints};

/// Feature-edge angle for the outline pass.
pub const EDGE_ANGLE_DEG: f32 = 30.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FloorMeshes {
    /// One polygon per room at the floor's elevation, facing up.
    pub floor: Mesh,
    /// The outer outline of the walls at ceiling height, facing down. Drawn only into the
    /// shadow map (sunlight enters only through windows; ADR 0013), never visible.
    pub ceiling_shadow_only: Mesh,
    /// The roof (P7.6.1), tagged [`crate::roof::ROOF_TAG`]; empty without one.
    pub roof: Mesh,
    /// The roof's feature edges.
    pub roof_edges: Vec<[Vec3; 2]>,
}

/// Everything the renderer needs for one floor.
#[derive(Clone, Debug, PartialEq)]
pub struct FloorGeometry {
    pub id: FloorId,
    pub walls: WallMesh,
    pub meshes: FloorMeshes,
    /// Line segments for the outline pass (walls and floors).
    pub edges: Vec<[Vec3; 2]>,
    /// The wall index of each edge (`u32::MAX` for floor outlines, `ROOF_TAG` for the
    /// roof).
    pub edge_tags: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HouseGeometry {
    pub floors: Vec<FloorGeometry>,
    pub pivots: Vec<OpeningPivot>,
}

fn key(p: Vec2) -> (i64, i64) {
    ((p.x * 1e4).round() as i64, (p.y * 1e4).round() as i64)
}

fn signed_area(p: &[Vec2]) -> f32 {
    let n = p.len();
    (0..n).map(|i| p[i].perp_dot(p[(i + 1) % n])).sum::<f32>() / 2.0
}

/// The boundary loops of the union of all wall footprints. Footprints tile without
/// overlap and share their junction corners, so the union boundary is exactly the set of
/// non-joint edges. Outer outlines run counter-clockwise, room-side loops clockwise.
fn outline_loops(floor: &Floor) -> Result<Vec<Vec<Vec2>>, GeometryError> {
    // ordered keys: the same house always yields the same loops (and mesh bytes)
    let mut next: BTreeMap<(i64, i64), Vec<(Vec2, Vec2)>> = BTreeMap::new();
    for fp in footprints(floor)? {
        let n = fp.pts.len();
        for k in 0..n {
            if fp.kinds[k] != EdgeKind::Joint {
                let (p, q) = (fp.pts[k], fp.pts[(k + 1) % n]);
                next.entry(key(p)).or_default().push((p, q));
            }
        }
    }
    let mut loops = Vec::new();
    while let Some(start) = next.keys().next().copied() {
        let mut ring = Vec::new();
        let mut at = start;
        while let Some(list) = next.get_mut(&at) {
            let Some((p, q)) = list.pop() else { break };
            if list.is_empty() {
                next.remove(&at);
            }
            ring.push(p);
            at = key(q);
            if at == start {
                loops.push(std::mem::take(&mut ring));
                break;
            }
        }
    }
    Ok(loops)
}

pub fn build_floor_meshes(floor: &Floor) -> Result<FloorMeshes, GeometryError> {
    let mut out = FloorMeshes::default();
    for room in &floor.rooms {
        let pts: Vec<Vec2> = room
            .boundary
            .iter()
            .filter_map(|n| floor.nodes.get(n))
            .map(|&p| Vec2::from(p))
            .collect();
        out.floor.polygon(&pts, floor.elevation, true, u32::MAX);
    }
    let mut outer = outline_loops(floor)?;
    outer.retain(|ring| signed_area(ring) > 0.0);
    for ring in &outer {
        out.ceiling_shadow_only
            .polygon(ring, floor.elevation + floor.height, false, u32::MAX);
    }
    let roof = build_roof(floor, &outer, EDGE_ANGLE_DEG);
    out.roof = roof.mesh;
    out.roof_edges = roof.edges;
    Ok(out)
}

/// Builds walls, floors, ceilings, feature edges and opening pivots of one floor.
pub fn build_floor_geometry(
    f: &Floor,
) -> Result<(FloorGeometry, Vec<OpeningPivot>), GeometryError> {
    let walls = build_wall_mesh(f)?;
    let meshes = build_floor_meshes(f)?;
    // outlines without the joint end caps (P8.9.1): no line across a high corner's mitre
    let outline = crate::walls::build_wall_mesh_for_edges(f)?;
    let (mut edges, mut edge_tags): (Vec<_>, Vec<_>) =
        feature_edges_tagged(&outline.mesh, EDGE_ANGLE_DEG)
            .into_iter()
            .unzip();
    for (e, _) in feature_edges_tagged(&meshes.floor, EDGE_ANGLE_DEG) {
        edges.push(e);
        edge_tags.push(u32::MAX);
    }
    for &e in &meshes.roof_edges {
        edges.push(e);
        edge_tags.push(ROOF_TAG);
    }
    let pivots = opening_pivots(f)?;
    Ok((
        FloorGeometry {
            id: f.id.clone(),
            walls,
            meshes,
            edges,
            edge_tags,
        },
        pivots,
    ))
}

/// Builds walls, floors, ceilings, feature edges and opening pivots for a whole house.
pub fn build_geometry(house: &House) -> Result<HouseGeometry, GeometryError> {
    let mut floors = Vec::with_capacity(house.floors.len());
    let mut pivots = Vec::new();
    for f in &house.floors {
        let (geo, p) = build_floor_geometry(f)?;
        floors.push(geo);
        pivots.extend(p);
    }
    Ok(HouseGeometry { floors, pivots })
}
