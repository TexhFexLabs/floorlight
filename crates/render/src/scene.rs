//! GPU-facing scene data: instance and vertex layouts, palette, camera uniform, and the
//! conversion from house geometry.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use floorlight_house::{
    Entity, HouseGeometry, Mesh, ObjectId, OpeningId, OpeningPivot, PartRole, PartSpace, Shape,
    leaf_parts, object_parts, opening_pivots, sash_model,
};
use glam::{Mat4, Quat, Vec3};

/// One box: unit cube (−0.5…0.5) → world, colour, and emissive (rgb × a).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct BlockInstance {
    pub model: [[f32; 4]; 4],
    pub color: [f32; 4],
    pub emissive: [f32; 4],
    /// `[slot, cap, room, 0]`: the object follows the slot's state (its floor's; a door
    /// leaf uses its wall's slot with `cap = 1` so it drops with the cutaway); `room` is the
    /// room key whose lamps light it (L2, [`crate::lamps::room_key`]).
    pub slot: [u32; 4],
}

/// Placeholder colours, all in one place until themes land (P5.3.1). Linear RGB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub background: [f32; 4],
    pub wall: [f32; 4],
    pub floor: [f32; 4],
    pub block: [f32; 4],
    pub edge: [f32; 4],
    pub emissive_off: [f32; 4],
    /// Theme lamp glow colour (linear RGBA, ADR 0041 / P8.2.3).
    pub glow: [f32; 4],
    /// The floor slab of outdoor rooms (P9.2, ADR 0051).
    pub outdoor_floor: [f32; 4],
    /// The neon plan look, 0–1: the edge halo, dark bodies and brighter pools at every
    /// level (ADR 0077), the wide edge glow at Ultra (ADR 0056).
    pub edge_glow: f32,
}

impl Palette {
    pub fn blueprint_dark_placeholder() -> Self {
        Self {
            background: [0.008, 0.016, 0.035, 1.0],
            wall: [0.30, 0.42, 0.60, 1.0],
            floor: [0.05, 0.08, 0.14, 1.0],
            block: [0.20, 0.30, 0.45, 1.0],
            edge: [0.70, 0.85, 1.00, 1.0],
            emissive_off: [0.0; 4],
            glow: [1.0, 0.665, 0.323, 1.0],
            outdoor_floor: [0.07, 0.10, 0.11, 1.0],
            edge_glow: 0.0,
        }
    }
}

/// The render colours of a theme (P5.3.1); the UI colours stay with egui.
impl From<&floorlight_protocol::theme::ThemePalette> for Palette {
    fn from(p: &floorlight_protocol::theme::ThemePalette) -> Self {
        Self {
            background: p.background,
            wall: p.wall,
            floor: p.floor,
            block: p.block,
            edge: p.edge,
            emissive_off: [0.0; 4],
            glow: p.glow,
            outdoor_floor: p.outdoor_floor,
            edge_glow: p.edge_glow,
        }
    }
}

/// Per-frame globals (one uniform buffer, 128 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct CameraUniform {
    pub view_proj: [[f32; 4]; 4],
    pub eye: [f32; 4],
    /// width, height (scene px), edge core width (scene px; the renderer sets it from the
    /// display scale, ADR 0064), x-ray strength (0 = off).
    pub viewport: [f32; 4],
}

/// Edge line core width in CSS pixels (logical points), about one visible pixel at any
/// display scale; the renderer multiplies it by the display scale and the scene's render
/// scale (ADR 0064). A one-pixel feather on each side smooths it at every quality level.
pub const EDGE_CSS_PX: f32 = 1.0;

impl CameraUniform {
    pub fn new(view_proj: Mat4, eye: Vec3, size: (u32, u32)) -> Self {
        Self {
            view_proj: view_proj.to_cols_array_2d(),
            eye: eye.extend(1.0).to_array(),
            viewport: [size.0 as f32, size.1 as f32, EDGE_CSS_PX, 0.0],
        }
    }
}

/// Wall and floor vertex: position, normal, material (0 = wall, 1 = floor, 2 = outdoor
/// floor).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct MeshVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub material: u32,
    /// The slot of its wall or floor (slot texture, P2.3.1).
    pub slot: u32,
    /// The room key it faces (L2, [`crate::lamps::room_key`]): lamp light stays in it.
    pub room: u32,
}

pub const MATERIAL_WALL: u32 = 0;
pub const MATERIAL_FLOOR: u32 = 1;
/// The floor slab of an outdoor room (P9.2): the theme's `outdoor_floor` colour.
pub const MATERIAL_OUTDOOR: u32 = 2;

/// One edge segment.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct EdgeInstance {
    pub a: [f32; 3],
    pub b: [f32; 3],
    /// The slot of the wall (or floor) the edge belongs to.
    pub slot: u32,
    /// A second slot for edges two walls share (a corner): the edge follows the higher of
    /// the two caps and shows while either is visible (ADR 0063). Equal to `slot` otherwise.
    pub slot2: u32,
    /// The edge kind ([`floorlight_house::outline::kind`]): its alpha and whether the x-ray
    /// pass draws it (ADR 0064).
    pub kind: u32,
}

impl EdgeInstance {
    /// An edge of one slot.
    pub fn new(a: Vec3, b: Vec3, slot: u32, kind: u8) -> Self {
        Self {
            a: a.to_array(),
            b: b.to_array(),
            slot,
            slot2: slot,
            kind: u32::from(kind),
        }
    }
}

/// Every object's parts as block instances, grouped by shape: cubes (with the opening
/// leaves), then cylinders, then each kit shape (P8.10.1), so each group is one instanced
/// draw from the mesh atlas.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneObjects {
    /// Slot = index.
    pub instances: Vec<BlockInstance>,
    /// The instance range of each shape, in draw order.
    pub groups: Vec<(Shape, std::ops::Range<u32>)>,
    /// Per object, in file order: the slot and role of each of its parts.
    pub objects: Vec<(ObjectId, Vec<(u32, PartRole)>)>,
    /// Pick boxes (unit cube → world): the whole object box for objects in unit space, one
    /// box per floor-space part (LED strip segments).
    pub picks: Vec<(ObjectId, Mat4)>,
    /// The floor index of each pick box.
    pub pick_floors: Vec<usize>,
    /// The leaves of openings with a contact entity (cube slots, drawn closed).
    pub leaves: Vec<SceneLeaf>,
    /// The glow of every lamp emitter (P5.1.1).
    pub glows: Vec<crate::glow::GlowSource>,
    /// The light of every lamp emitter and its door spills (L2, ADR 0052).
    pub lamps: Vec<crate::lamps::LampSource>,
    /// Every `PartRole::Moving` part (blind slabs, fan blades; P7.1.1, P7.1.2).
    pub movers: Vec<SceneMover>,
    /// Lamp plan symbols, drop lines, cords, lamp outlines and object footprints
    /// ([`crate::symbols`], ADR 0064), drawn with the house's edges.
    pub edges: Vec<EdgeInstance>,
}

/// A part that its device moves. The instance model is `pre * motion * local`, where
/// `motion` acts in object unit space (x, y −0.5…0.5, z 0…1).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneMover {
    pub object: ObjectId,
    pub slot: u32,
    /// Object unit space → world.
    pub pre: Mat4,
    /// Unit cube → object unit space.
    pub local: Mat4,
}

/// A door leaf or window sash that one (or, for a double window, two; F14) contact
/// sensor animates.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneLeaf {
    pub id: OpeningId,
    /// Primary / left sash contact (`None` only when solely `contact_right` is bound).
    pub contact: Option<Entity>,
    /// Optional right sash contact for `OpeningKind::DoubleWindow` (F14).
    pub contact_right: Option<Entity>,
    pub pivot: OpeningPivot,
    /// Each slot with its sash and its part transform in leaf space: the instance model
    /// is `sash_model(pivot, open, sash) * part`.
    pub slots: Vec<(u32, u8, Mat4)>,
}

impl SceneObjects {
    /// The slots of an object's parts.
    pub fn slots_of(&self, id: &ObjectId) -> Option<&[(u32, PartRole)]> {
        self.objects
            .iter()
            .find(|(o, _)| o == id)
            .map(|(_, p)| p.as_slice())
    }

    /// Number of objects.
    pub fn len(&self) -> usize {
        self.objects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }
}

/// The unit-cube → world transform of an object.
pub fn object_model(
    pos: (f32, f32, f32),
    yaw_deg: f32,
    size: (f32, f32, f32),
    elevation: f32,
) -> Mat4 {
    let size = Vec3::new(size.0, size.1, size.2);
    let centre = Vec3::new(pos.0, pos.1, elevation + pos.2 + size.z / 2.0);
    Mat4::from_scale_rotation_translation(size, Quat::from_rotation_z(yaw_deg.to_radians()), centre)
}

/// Instances for every part of every object of every floor, in file order (cubes, then
/// cylinders).
pub fn object_instances(house: &floorlight_house::House, palette: &Palette) -> SceneObjects {
    // (object index, role, shape, instance), in file order
    let mut all = Vec::new();
    let mut ids = Vec::new();
    let mut parts = Vec::new();
    let mut picks = Vec::new();
    let mut pick_floors = Vec::new();
    // object unit space has its base at z 0; the object model centres the cube
    let base = Mat4::from_translation(Vec3::new(0.0, 0.0, -0.5));
    let layout = crate::slots::SlotLayout::of_house(house);
    let offsets = crate::lamps::room_offsets(house);
    for (fi, f) in house.floors.iter().enumerate() {
        let floor = Mat4::from_translation(Vec3::new(0.0, 0.0, f.elevation));
        let floor_slot = layout.floor_slot(fi);
        let room_at = |m: &Mat4| {
            let c = m.w_axis.truncate().truncate();
            crate::lamps::room_key(offsets[fi], crate::lamps::room_index_at(f, c))
        };
        for o in &f.objects {
            parts.clear();
            object_parts(o, &mut parts);
            let model = object_model(o.pos, o.yaw, o.size, f.elevation);
            // a spot never shrinks below its minimum screen size (ADR 0064)
            let min_size =
                if o.kind == floorlight_house::ObjectKind::Lamp(floorlight_house::LampKind::Spot) {
                    min_size_flag(o.size.0.max(o.size.1) / 2.0)
                } else {
                    0
                };
            if parts.iter().any(|p| p.space == PartSpace::Unit) {
                picks.push((o.id.clone(), model));
                pick_floors.push(fi);
            }
            for p in &parts {
                let m = match p.space {
                    PartSpace::Unit => model * base * p.local,
                    PartSpace::Floor => floor * p.local,
                };
                // an object in unit space is in the room of its centre, a strip segment
                // in the room of its own
                let room = room_at(if p.space == PartSpace::Unit {
                    &model
                } else {
                    &m
                });
                let inst = BlockInstance {
                    model: m.to_cols_array_2d(),
                    color: palette.block,
                    emissive: palette.emissive_off,
                    slot: [floor_slot, 0, room, min_size],
                };
                if p.space == PartSpace::Floor {
                    picks.push((o.id.clone(), m));
                    pick_floors.push(fi);
                }
                let mover = (p.role == PartRole::Moving && p.space == PartSpace::Unit)
                    .then_some((model * base, p.local));
                all.push((ids.len(), p.role, p.shape, inst, mover));
            }
            ids.push(o.id.clone());
        }
    }
    let mut out = SceneObjects {
        objects: ids.into_iter().map(|id| (id, Vec::new())).collect(),
        picks,
        pick_floors,
        ..SceneObjects::default()
    };
    for shape in group_order(all.iter().map(|p| p.2)) {
        let start = out.instances.len() as u32;
        for (obj, role, _, inst, mover) in all.iter().filter(|p| p.2 == shape) {
            let slot = out.instances.len() as u32;
            out.instances.push(*inst);
            out.objects[*obj].1.push((slot, *role));
            if let Some((pre, local)) = mover {
                out.movers.push(SceneMover {
                    object: out.objects[*obj].0.clone(),
                    slot,
                    pre: *pre,
                    local: *local,
                });
            }
        }
        if shape == Shape::Cube {
            // leaves are cubes: they close the cube group
            push_leaves(house, palette, &mut out);
        }
        out.groups.push((shape, start..out.instances.len() as u32));
    }
    let mut glows = Vec::new();
    crate::glow::glow_sources(house, &out, &mut glows);
    out.glows = glows;
    let mut lamps = Vec::new();
    crate::lamps::lamp_sources(house, &out, &mut lamps);
    out.lamps = lamps;
    crate::symbols::object_edges(house, |fi| layout.floor_slot(fi), &mut out.edges);
    out
}

/// `BlockInstance::slot[3]` of a part that keeps a minimum screen size (ADR 0064): bit 0
/// set, the object's half width in millimetres above it. The block shader widens such a
/// part about its own axis until the object is [`SPOT_MIN_CSS_PX`] across.
pub fn min_size_flag(half_width_m: f32) -> u32 {
    let mm = (half_width_m.max(0.0) * 1000.0)
        .round()
        .min((u32::MAX >> 1) as f32) as u32;
    1 | (mm << 1)
}

/// A spot is drawn at least this many CSS pixels across (ADR 0064).
pub const SPOT_MIN_CSS_PX: f32 = 10.0;

/// The draw order of the part shapes: the cube and the cylinder always (the leaves are
/// cubes), then each kit shape in the order of its first use.
fn group_order(shapes: impl Iterator<Item = Shape>) -> Vec<Shape> {
    let mut out = vec![Shape::Cube, Shape::Cylinder];
    for s in shapes {
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

/// Appends a closed leaf for every opening with a contact entity.
fn push_leaves(house: &floorlight_house::House, palette: &Palette, out: &mut SceneObjects) {
    let layout = crate::slots::SlotLayout::of_house(house);
    for (fi, f) in house.floors.iter().enumerate() {
        let pivots = match opening_pivots(f) {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(floor = %f.id, error = %e, "no door leaves for this floor");
                continue;
            }
        };
        for (wi, o) in f
            .walls
            .iter()
            .enumerate()
            .flat_map(|(wi, w)| w.openings.iter().map(move |o| (wi, o)))
        {
            let Some(pivot) = pivots.iter().find(|p| p.id == o.id) else {
                continue;
            };
            if o.contact.is_none() && o.contact_right.is_none() {
                continue;
            }
            // the wall's slot with the cap flag: the leaf drops with the cutaway (review M5)
            let leaf_slot = [layout.wall_slot(fi, wi as u32), 1, 0, 0];
            let slots = leaf_parts(o.kind)
                .into_iter()
                .map(|(sash, part)| {
                    let slot = out.instances.len() as u32;
                    let closed = sash_model(pivot, 0.0, sash);
                    out.instances.push(BlockInstance {
                        model: (closed * part).to_cols_array_2d(),
                        color: palette.block,
                        emissive: palette.emissive_off,
                        slot: leaf_slot,
                    });
                    (slot, sash, part)
                })
                .collect();
            out.leaves.push(SceneLeaf {
                id: o.id.clone(),
                contact: o.contact.clone(),
                contact_right: o.contact_right.clone(),
                pivot: pivot.clone(),
                slots,
            });
        }
    }
}

/// Walls and floors of all floors as one tagged mesh.
pub struct SceneMesh {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
}

/// Appends `m`; `material` and `slot_of` map each vertex's tag, `room_of` its index.
fn push(
    out: &mut SceneMesh,
    m: &Mesh,
    material: impl Fn(u32) -> u32,
    slot_of: impl Fn(u32) -> u32,
    room_of: impl Fn(usize) -> u32,
) {
    let base = u32::try_from(out.vertices.len()).expect("scene exceeds u32 vertices");
    out.vertices.extend(
        m.positions
            .iter()
            .zip(&m.normals)
            .enumerate()
            .map(|(i, (p, n))| {
                let tag = m.wall_index.get(i).copied().unwrap_or(u32::MAX);
                MeshVertex {
                    pos: *p,
                    normal: *n,
                    material: material(tag),
                    slot: slot_of(tag),
                    room: room_of(i),
                }
            }),
    );
    out.indices.extend(m.indices.iter().map(|i| i + base));
}

pub fn scene_mesh(geo: &HouseGeometry) -> SceneMesh {
    let mut out = SceneMesh {
        vertices: Vec::new(),
        indices: Vec::new(),
    };
    let layout = crate::slots::SlotLayout::of(geo);
    let mut offset = 0;
    for (fi, f) in geo.floors.iter().enumerate() {
        let key = |rooms: &[u32], i: usize| {
            crate::lamps::room_key(offset, rooms.get(i).copied().unwrap_or(u32::MAX))
        };
        push(
            &mut out,
            &f.walls.mesh,
            |_| MATERIAL_WALL,
            |tag| layout.slot_of_tag(fi, tag),
            |i| key(&f.wall_rooms, i),
        );
        push(
            &mut out,
            &f.meshes.floor,
            |tag| {
                if tag == floorlight_house::OUTDOOR_TAG {
                    MATERIAL_OUTDOOR
                } else {
                    MATERIAL_FLOOR
                }
            },
            |_| layout.floor_slot(fi),
            |i| key(&f.floor_rooms, i),
        );
        // roofs look like walls, in their own slot (P7.6.1); no lamp lights them
        push(
            &mut out,
            &f.meshes.roof,
            |_| MATERIAL_WALL,
            |_| layout.roof_slot(fi),
            |_| crate::lamps::ROOM_UNLIT,
        );
        offset += f.room_count;
    }
    out
}

/// The shadow-only ceiling slabs of every floor (P5.2.2): drawn only into the shadow map.
pub fn shadow_only_mesh(geo: &HouseGeometry) -> SceneMesh {
    let mut out = SceneMesh {
        vertices: Vec::new(),
        indices: Vec::new(),
    };
    for f in &geo.floors {
        push(
            &mut out,
            &f.meshes.ceiling_shadow_only,
            |_| MATERIAL_FLOOR,
            |_| 0,
            |_| crate::lamps::ROOM_UNLIT,
        );
    }
    out
}

/// The bounds of everything that casts a shadow: walls, ceiling slabs and roofs.
pub fn shadow_bounds(geo: &HouseGeometry) -> (Vec3, Vec3) {
    let pts = geo.floors.iter().flat_map(|f| {
        f.walls
            .mesh
            .positions
            .iter()
            .chain(&f.meshes.floor.positions)
            .chain(&f.meshes.ceiling_shadow_only.positions)
            .chain(&f.meshes.roof.positions)
    });
    let (lo, hi) = pts.fold(
        (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
        |(lo, hi), p| (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p))),
    );
    if lo.x > hi.x {
        (Vec3::ZERO, Vec3::ONE)
    } else {
        (lo, hi)
    }
}

/// The world bounds of every block instance (the unit cube's corners), `None` without
/// instances.
pub fn instance_bounds(instances: &[BlockInstance]) -> Option<(Vec3, Vec3)> {
    let mut out: Option<(Vec3, Vec3)> = None;
    for inst in instances {
        let m = Mat4::from_cols_array_2d(&inst.model);
        for i in 0..8 {
            let c = Vec3::new(
                if i & 1 == 0 { -0.5 } else { 0.5 },
                if i & 2 == 0 { -0.5 } else { 0.5 },
                if i & 4 == 0 { -0.5 } else { 0.5 },
            );
            let p = m.transform_point3(c);
            out = Some(out.map_or((p, p), |(lo, hi)| (lo.min(p), hi.max(p))));
        }
    }
    out
}

/// A draw-call sized piece of a mesh with its own vertices.
pub struct IndexChunk {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
}

const U16_VERTICES: usize = 1 << 16;

/// Splits a mesh so every chunk's indices fit into u16 when `u32_indices` is false.
/// Triangles stay in order; vertices shared across a chunk boundary are duplicated.
pub fn index_chunks(mesh: &SceneMesh, u32_indices: bool) -> Vec<IndexChunk> {
    if u32_indices || mesh.vertices.len() <= U16_VERTICES {
        if mesh.indices.is_empty() {
            return Vec::new();
        }
        return vec![IndexChunk {
            vertices: mesh.vertices.clone(),
            indices: mesh.indices.clone(),
        }];
    }
    let mut out = Vec::new();
    let mut remap: HashMap<u32, u32> = HashMap::new();
    let mut cur = IndexChunk {
        vertices: Vec::new(),
        indices: Vec::new(),
    };
    for tri in mesh.indices.as_chunks::<3>().0 {
        let new = tri.iter().filter(|i| !remap.contains_key(i)).count();
        if cur.vertices.len() + new > U16_VERTICES {
            out.push(std::mem::replace(
                &mut cur,
                IndexChunk {
                    vertices: Vec::new(),
                    indices: Vec::new(),
                },
            ));
            remap.clear();
        }
        for &i in tri {
            let local = *remap.entry(i).or_insert_with(|| {
                cur.vertices.push(mesh.vertices[i as usize]);
                (cur.vertices.len() - 1) as u32
            });
            cur.indices.push(local);
        }
    }
    if !cur.indices.is_empty() {
        out.push(cur);
    }
    out
}

/// All feature edges of the house.
pub fn edge_instances(geo: &HouseGeometry) -> Vec<EdgeInstance> {
    let layout = crate::slots::SlotLayout::of(geo);
    geo.floors
        .iter()
        .enumerate()
        .flat_map(|(fi, f)| {
            let layout = &layout;
            f.edges.iter().enumerate().map(move |(i, [a, b])| {
                let tag = f.edge_tags.get(i).copied().unwrap_or(u32::MAX);
                let tag2 = f.edge_tags2.get(i).copied().unwrap_or(tag);
                EdgeInstance {
                    a: a.to_array(),
                    b: b.to_array(),
                    slot: layout.slot_of_tag(fi, tag),
                    slot2: layout.slot_of_tag(fi, tag2),
                    kind: u32::from(f.edge_kinds.get(i).copied().unwrap_or(0)),
                }
            })
        })
        .collect()
}

/// A right-handed, Z-up perspective view-projection with wgpu's NDC (depth 0…1, Y up).
pub fn look_at_view_proj(
    eye: Vec3,
    target: Vec3,
    fov_y_rad: f32,
    aspect: f32,
    near: f32,
    far: f32,
) -> Mat4 {
    glam::camera::rh::proj::directx::perspective(fov_y_rad, aspect, near, far)
        * glam::camera::rh::view::look_at_mat4(eye, target, Vec3::Z)
}

#[cfg(test)]
mod tests {
    use floorlight_house::{LampKind, ObjectKind, from_ron_str};

    use super::*;

    #[test]
    fn cylinders_follow_all_cubes() {
        let mut house = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
        let objs = &mut house.floors[0].objects;
        // P8.10.4: the pendant's look is canopy, cord (cylinders), bell (kit), lit disc
        objs[0].kind = ObjectKind::Lamp(LampKind::Pendant);
        objs[1].kind = ObjectKind::Box;
        let scene = object_instances(&house, &Palette::blueprint_dark_placeholder());
        assert_eq!(scene.instances.len(), 5);
        let bell = match scene.groups[2].0 {
            Shape::Kit(def) => def,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            scene.groups,
            vec![
                (Shape::Cube, 0..1),
                (Shape::Cylinder, 1..4),
                (Shape::Kit(bell), 4..5)
            ],
            "cubes first, then cylinders, then kit shapes"
        );
        let lamp = scene.slots_of(&ObjectId::from("lamp1")).unwrap();
        assert_eq!(lamp.len(), 4);
        assert!(
            lamp.iter()
                .any(|&(slot, role)| (1..4).contains(&slot) && role == PartRole::Emitter)
        );
        assert!(
            lamp.iter()
                .any(|&(slot, role)| slot == 4 && role == PartRole::Body)
        );
    }

    /// P8.10.1: kit parts form one group per shape after the cylinders, in first-use order.
    #[test]
    fn kit_parts_group_after_cylinders() {
        use floorlight_house::shapes::ShapeDef;
        static ROUND: ShapeDef = ShapeDef::RoundedBox { r: 0.1, seg: 3 };
        static FLAT: ShapeDef = ShapeDef::RoundedBox { r: 0.05, seg: 2 };
        let used = [
            Shape::Kit(&FLAT),
            Shape::Cylinder,
            Shape::Kit(&ROUND),
            Shape::Cube,
            Shape::Kit(&FLAT),
        ];
        assert_eq!(
            group_order(used.into_iter()),
            vec![
                Shape::Cube,
                Shape::Cylinder,
                Shape::Kit(&FLAT),
                Shape::Kit(&ROUND)
            ]
        );
    }

    /// Review N2: objects outside the walls (garden lamps, terrace furniture) widen the
    /// shadow bounds.
    #[test]
    fn instance_bounds_cover_every_object() {
        let mut house = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
        house.floors[0].objects[1].pos = (12.0, -3.0, 0.0);
        let scene = object_instances(&house, &Palette::blueprint_dark_placeholder());
        let (lo, hi) = instance_bounds(&scene.instances).unwrap();
        assert!(hi.x > 12.5 && lo.y < -3.0, "{lo} {hi}");
        assert_eq!(instance_bounds(&[]), None);
    }

    /// Phase 2 review M5: a leaf uses its wall's slot (so it drops with the cutaway), with
    /// the cap flag set.
    #[test]
    fn moving_parts_are_listed_with_their_transforms() {
        let mut house =
            floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
                .unwrap();
        let mut o = house.floors[0].objects[0].clone();
        o.id = "blind".into();
        o.kind = floorlight_house::ObjectKind::Preset("blind".into());
        house.floors[0].objects.push(o);
        let scene = object_instances(&house, &Palette::blueprint_dark_placeholder());
        let movers: Vec<_> = scene
            .movers
            .iter()
            .filter(|m| m.object.as_str() == "blind")
            .collect();
        assert_eq!(movers.len(), 1);
        let m = movers[0];
        let inst = Mat4::from_cols_array_2d(&scene.instances[m.slot as usize].model);
        assert!(
            (m.pre * m.local).abs_diff_eq(inst, 1e-5),
            "pre * local is the uploaded model"
        );
    }

    /// P7.6.1: roof vertices and edges use the roof slot of their floor.
    #[test]
    fn roof_uses_its_roof_slot() {
        let mut house = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
        let plain = scene_mesh(&floorlight_house::build_geometry(&house).unwrap());
        house.floors[0].roof = Some(floorlight_house::Roof {
            kind: floorlight_house::RoofKind::Gable {
                ridge_deg: 0.0,
                pitch_deg: 30.0,
            },
            overhang: 0.3,
        });
        let geo = floorlight_house::build_geometry(&house).unwrap();
        let mesh = scene_mesh(&geo);
        let layout = crate::slots::SlotLayout::of(&geo);
        let roof = layout.roof_slot(0);
        let added = &mesh.vertices[plain.vertices.len()..];
        assert!(!added.is_empty());
        assert!(
            added
                .iter()
                .all(|v| v.slot == roof && v.material == MATERIAL_WALL)
        );
        assert!(
            plain.vertices.iter().all(|v| v.slot != roof),
            "nothing else in the roof slot"
        );
        assert!(edge_instances(&geo).iter().any(|e| e.slot == roof));
        let (_, hi) = shadow_bounds(&geo);
        assert!(hi.z > 2.6 + 1.0, "the roof casts: {hi}");
    }

    /// P9.2 (ADR 0051): an outdoor room's slab uses the outdoor material in its floor's
    /// slot; indoor slabs keep the floor material.
    #[test]
    fn outdoor_slab_uses_the_outdoor_material() {
        let mut house = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
        let geo = floorlight_house::build_geometry(&house).unwrap();
        assert!(
            scene_mesh(&geo)
                .vertices
                .iter()
                .all(|v| v.material != MATERIAL_OUTDOOR)
        );
        house.floors[0].rooms[0].outdoor = true;
        let geo = floorlight_house::build_geometry(&house).unwrap();
        let mesh = scene_mesh(&geo);
        let floor_slot = crate::slots::SlotLayout::of(&geo).floor_slot(0);
        let outdoor: Vec<_> = mesh
            .vertices
            .iter()
            .filter(|v| v.material == MATERIAL_OUTDOOR)
            .collect();
        assert!(!outdoor.is_empty());
        assert!(outdoor.iter().all(|v| v.slot == floor_slot));
        assert!(mesh.vertices.iter().all(|v| v.material != MATERIAL_FLOOR));
    }

    /// ADR 0064: a spot's parts keep a minimum screen size (slot[3] bit 0 and its half
    /// width in mm); nothing else does.
    #[test]
    fn spot_parts_are_flagged_min_size() {
        let house = from_ron_str(include_str!("../../../examples/houses/devices.ron")).unwrap();
        let scene = object_instances(&house, &Palette::blueprint_dark_placeholder());
        let spot = scene.slots_of(&ObjectId::from("lamp_spot")).unwrap();
        assert!(!spot.is_empty());
        for (slot, _) in spot {
            assert_eq!(scene.instances[*slot as usize].slot[3], min_size_flag(0.07));
        }
        assert_eq!(min_size_flag(0.07), 1 | (70 << 1));
        let pendant = scene.slots_of(&ObjectId::from("lamp_pendant")).unwrap();
        assert!(
            pendant
                .iter()
                .all(|(s, _)| scene.instances[*s as usize].slot[3] == 0)
        );
        // the symbols come with the scene
        assert!(
            scene
                .edges
                .iter()
                .any(|e| e.kind == u32::from(floorlight_house::outline::kind::LAMP_SYMBOL))
        );
    }

    #[test]
    fn leaves_follow_their_wall_slot() {
        let house = from_ron_str(include_str!("../../../examples/houses/devices.ron")).unwrap();
        let scene = object_instances(&house, &Palette::blueprint_dark_placeholder());
        let layout = crate::slots::SlotLayout::of_house(&house);
        let d1 = scene.leaves.iter().find(|l| l.id.as_str() == "d1").unwrap();
        let wall = house.floors[0]
            .walls
            .iter()
            .position(|w| w.openings.iter().any(|o| o.id.as_str() == "d1"))
            .unwrap() as u32;
        for (slot, _, _) in &d1.slots {
            assert_eq!(
                scene.instances[*slot as usize].slot,
                [layout.wall_slot(0, wall), 1, 0, 0]
            );
        }
    }
}
