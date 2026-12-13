//! Room floors, the shadow-only ceiling slab and the roof per floor, and the whole-house
//! build.

use std::borrow::Cow;
use std::collections::BTreeMap;

use glam::{Vec2, Vec3};

use crate::mesh::{Mesh, WallMesh};
use crate::model::{Floor, FloorId, House};
use crate::openings::{OpeningPivot, opening_pivots};
use crate::outline::{OUTDOOR_DROP_M, Seg, door_swings, floor_outline, kind, wall_outline};
use crate::roof::{ROOF_TAG, build_roof};
use crate::walls::{EdgeKind, GeometryError, build_wall_mesh, footprints};

/// Feature-edge angle for the outline pass.
pub const EDGE_ANGLE_DEG: f32 = 30.0;

/// `Mesh::wall_index` of the floor slab vertices of an outdoor room (P9.2): the renderer
/// draws them in the theme's `outdoor_floor` colour.
pub const OUTDOOR_TAG: u32 = u32::MAX - 2;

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
    /// A second wall for edges two walls share (a corner's vertical, ADR 0063): the edge
    /// stays while either wall is high. Equal to `edge_tags` otherwise.
    pub edge_tags2: Vec<u32>,
    /// The kind of each edge ([`crate::outline::kind`]).
    pub edge_kinds: Vec<u8>,
    /// The room (index in `Floor::rooms`) each wall vertex faces, `u32::MAX` for none
    /// (an outside face, a wall top). Lamp light stays in its room (L2, ADR 0052).
    pub wall_rooms: Vec<u32>,
    /// The room of each floor slab vertex.
    pub floor_rooms: Vec<u32>,
    /// Number of rooms on the floor.
    pub room_count: u32,
}

/// How far in front of a wall face its room is probed (metres).
const ROOM_PROBE_M: f32 = 0.05;

/// The room each vertex of `mesh` faces: per triangle, the room just in front of its
/// centre (`u32::MAX` for none); a vertex takes the first triangle that uses it.
fn facing_rooms(floor: &Floor, mesh: &Mesh) -> Vec<u32> {
    let polys: Vec<(f32, Vec<Vec2>)> = floor
        .rooms
        .iter()
        .map(|r| {
            let pts = room_points(floor, r);
            (crate::rooms::signed_area(&pts).abs(), pts)
        })
        .collect();
    // the smallest room containing `p` (rooms may nest), as `room_at`
    let room_at = |p: Vec2| {
        polys
            .iter()
            .enumerate()
            .filter(|(_, (_, poly))| crate::rooms::contains(poly, p))
            .min_by(|a, b| a.1.0.total_cmp(&b.1.0))
            .map_or(u32::MAX, |(i, _)| i as u32)
    };
    let mut out = vec![u32::MAX; mesh.positions.len()];
    let mut done = vec![false; mesh.positions.len()];
    for tri in mesh.indices.as_chunks::<3>().0 {
        if tri.iter().all(|&i| done[i as usize]) {
            continue;
        }
        let c = tri
            .iter()
            .map(|&i| Vec3::from(mesh.positions[i as usize]))
            .sum::<Vec3>()
            / 3.0;
        let n = Vec3::from(mesh.normals[tri[0] as usize]);
        let room = room_at(c.truncate() + n.truncate() * ROOM_PROBE_M);
        for &i in tri {
            if !done[i as usize] {
                done[i as usize] = true;
                out[i as usize] = room;
            }
        }
    }
    out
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

/// The corners of a room's outline.
/// The room a floor void lies in: the smallest room that contains every corner of it
/// (1.3). `None` when it crosses a room's outline or lies outside every room.
pub fn void_room(floor: &Floor, void: &[Vec2]) -> Option<usize> {
    floor
        .rooms
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let poly = room_points(floor, r);
            void.iter()
                .all(|&p| crate::rooms::contains(&poly, p))
                .then(|| (crate::rooms::signed_area(&poly).abs(), i))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, i)| i)
}

fn room_points(floor: &Floor, room: &crate::model::Room) -> Vec<Vec2> {
    room.boundary
        .iter()
        .filter_map(|n| floor.nodes.get(n))
        .map(|&p| Vec2::from(p))
        .collect()
}

/// The floor the roof and the ceiling cover (P9.2, ADR 0051): without the walls that
/// only fence outdoor rooms. Each side of a wall is probed just off its face: a side is
/// indoor when it lies in an indoor room, or in a closed wall face that is not an outdoor
/// room (an unroomed space still counts as house). A wall goes only when neither side is
/// indoor and one side is in an outdoor room, so the house wall to a terrace stays and a
/// parapet goes, wherever the terrace outline runs along it (review I1, I2).
fn roofed(floor: &Floor) -> Cow<'_, Floor> {
    if !floor.rooms.iter().any(|r| r.outdoor) {
        return Cow::Borrowed(floor);
    }
    let (outdoor, indoor): (Vec<_>, Vec<_>) = floor
        .rooms
        .iter()
        .map(|r| (r.outdoor, room_points(floor, r)))
        .partition(|(o, _)| *o);
    let faces = crate::rooms::closed_faces(floor);
    let in_any = |polys: &[(bool, Vec<Vec2>)], p: Vec2| {
        polys
            .iter()
            .any(|(_, poly)| crate::rooms::contains(poly, p))
    };
    let is_outdoor = |p: Vec2| in_any(&outdoor, p);
    let is_indoor = |p: Vec2| {
        in_any(&indoor, p)
            || (!is_outdoor(p)
                && faces
                    .iter()
                    .any(|(_, poly)| crate::rooms::contains(poly, p)))
    };
    let walls = floor
        .walls
        .iter()
        .filter(|w| {
            let (Some(&a), Some(&b)) = (floor.nodes.get(&w.from), floor.nodes.get(&w.to)) else {
                return true;
            };
            let (a, b) = (Vec2::from(a), Vec2::from(b));
            let mid = (a + b) / 2.0;
            let off = (b - a).normalize_or_zero().perp() * (w.thickness / 2.0 + 0.05);
            let sides = [mid + off, mid - off];
            sides.iter().any(|&p| is_indoor(p)) || !sides.iter().any(|&p| is_outdoor(p))
        })
        .cloned()
        .collect();
    // only what the outlines and the roof read: no rooms, objects or measurements
    Cow::Owned(Floor {
        underlay: None,
        voids: Vec::new(),
        id: floor.id.clone(),
        name: String::new(),
        elevation: floor.elevation,
        height: floor.height,
        nodes: floor.nodes.clone(),
        walls,
        rooms: Vec::new(),
        objects: Vec::new(),
        measurements: Vec::new(),
        roof: floor.roof,
    })
}

pub fn build_floor_meshes(floor: &Floor) -> Result<FloorMeshes, GeometryError> {
    build_floor_meshes_with_rooms(floor).map(|(m, _)| m)
}

/// [`build_floor_meshes`] and the room index of each floor slab vertex.
fn build_floor_meshes_with_rooms(floor: &Floor) -> Result<(FloorMeshes, Vec<u32>), GeometryError> {
    let mut out = FloorMeshes::default();
    let mut rooms = Vec::new();
    let voids: Vec<Vec<Vec2>> = floor
        .voids
        .iter()
        .map(|v| v.points.iter().map(|&p| Vec2::from(p)).collect())
        .collect();
    for (i, room) in floor.rooms.iter().enumerate() {
        // an outdoor slab sits a little lower: where a terrace polygon overlaps a room the
        // room's slab wins instead of fighting with it (ADR 0063)
        let (tag, z) = if room.outdoor {
            (OUTDOOR_TAG, floor.elevation - OUTDOOR_DROP_M)
        } else {
            (u32::MAX, floor.elevation)
        };
        let pts = room_points(floor, room);
        // the floor's voids that lie in this room become holes in its slab (1.3)
        let holes: Vec<&[Vec2]> = voids
            .iter()
            .filter(|v| void_room(floor, v) == Some(i))
            .map(Vec::as_slice)
            .collect();
        out.floor.polygon_with_holes(&pts, &holes, z, true, tag);
        rooms.resize(out.floor.positions.len(), i as u32);
    }
    let covered = roofed(floor);
    let mut outer = outline_loops(&covered)?;
    outer.retain(|ring| signed_area(ring) > 0.0);
    for ring in &outer {
        out.ceiling_shadow_only
            .polygon(ring, floor.elevation + floor.height, false, u32::MAX);
    }
    let roof = build_roof(&covered, &outer, EDGE_ANGLE_DEG);
    out.roof = roof.mesh;
    out.roof_edges = roof.edges;
    Ok((out, rooms))
}

/// Builds walls, floors, ceilings, feature edges and opening pivots of one floor.
pub fn build_floor_geometry(
    f: &Floor,
) -> Result<(FloorGeometry, Vec<OpeningPivot>), GeometryError> {
    let walls = build_wall_mesh(f)?;
    let (meshes, floor_rooms) = build_floor_meshes_with_rooms(f)?;
    let wall_rooms = facing_rooms(f, &walls.mesh);
    // clean outlines from the footprint union (ADR 0063), not from the mesh creases
    let fps = footprints(f)?;
    let chains = crate::walls::wall_chains(f);
    let mut edges = Vec::new();
    let mut edge_tags = Vec::new();
    let mut edge_tags2 = Vec::new();
    let mut edge_kinds = Vec::new();
    let mut push = |s: &Seg, kind: u8| {
        edges.push([s.a, s.b]);
        edge_tags.push(s.tag);
        edge_tags2.push(s.tag2);
        edge_kinds.push(kind);
    };
    for s in wall_outline(f, &fps, &chains)? {
        push(&s, kind::WALL);
    }
    for s in floor_outline(f, &fps) {
        push(&s, kind::FLOOR);
    }
    let pivots = opening_pivots(f)?;
    for s in door_swings(f, &pivots) {
        push(&s, kind::DOOR_SWING);
    }
    for &[a, b] in &meshes.roof_edges {
        push(&Seg::new(a, b, ROOF_TAG, 0), kind::ROOF);
    }
    Ok((
        FloorGeometry {
            id: f.id.clone(),
            walls,
            meshes,
            edges,
            edge_tags,
            edge_tags2,
            edge_kinds,
            wall_rooms,
            floor_rooms,
            room_count: f.rooms.len() as u32,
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
