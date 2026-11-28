//! GPU-facing scene data: instance and vertex layouts, palette, camera uniform, and the
//! conversion from house geometry.

use std::collections::HashMap;
use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use floorlight_house::{HouseGeometry, Mesh, ObjectId, PartRole, object_parts};
use glam::{Mat4, Quat, Vec3};

/// One box: unit cube (−0.5…0.5) → world, colour, and emissive (rgb × a).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct BlockInstance {
    pub model: [[f32; 4]; 4],
    pub color: [f32; 4],
    pub emissive: [f32; 4],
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
        }
    }
}

/// Per-frame globals (one uniform buffer, 128 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct CameraUniform {
    pub view_proj: [[f32; 4]; 4],
    pub eye: [f32; 4],
    /// width, height (physical px), edge width (px), unused.
    pub viewport: [f32; 4],
}

/// Edge line width in physical pixels.
pub const EDGE_WIDTH_PX: f32 = 1.5;

impl CameraUniform {
    pub fn new(view_proj: Mat4, eye: Vec3, size: (u32, u32)) -> Self {
        Self {
            view_proj: view_proj.to_cols_array_2d(),
            eye: eye.extend(1.0).to_array(),
            viewport: [size.0 as f32, size.1 as f32, EDGE_WIDTH_PX, 0.0],
        }
    }
}

/// Wall and floor vertex: position, normal, material (0 = wall, 1 = floor).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct MeshVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub material: u32,
}

pub const MATERIAL_WALL: u32 = 0;
pub const MATERIAL_FLOOR: u32 = 1;

/// One edge segment.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct EdgeInstance {
    pub a: [f32; 3],
    pub b: [f32; 3],
}

/// Every object's parts as block instances, with each object's slot range.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneObjects {
    /// Slot = index.
    pub instances: Vec<BlockInstance>,
    /// Per object, in file order: its contiguous slots and the role of each part.
    pub ranges: Vec<(ObjectId, Range<u32>, Vec<PartRole>)>,
}

impl SceneObjects {
    /// The slots of an object.
    pub fn range_of(&self, id: &ObjectId) -> Option<Range<u32>> {
        self.ranges
            .iter()
            .find(|(o, ..)| o == id)
            .map(|(_, r, _)| r.clone())
    }

    /// Number of objects.
    pub fn len(&self) -> usize {
        self.ranges.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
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

/// Instances for every part of every object of every floor, in file order.
pub fn object_instances(house: &floorlight_house::House, palette: &Palette) -> SceneObjects {
    let mut out = SceneObjects::default();
    let mut parts = Vec::new();
    for f in &house.floors {
        for o in &f.objects {
            parts.clear();
            object_parts(o, &mut parts);
            let model = object_model(o.pos, o.yaw, o.size, f.elevation);
            // object unit space has its base at z 0; the object model centres the cube
            let base = Mat4::from_translation(Vec3::new(0.0, 0.0, -0.5));
            let start = out.instances.len() as u32;
            out.instances.extend(parts.iter().map(|p| BlockInstance {
                model: (model * base * p.local).to_cols_array_2d(),
                color: palette.block,
                emissive: palette.emissive_off,
            }));
            out.ranges.push((
                o.id.clone(),
                start..out.instances.len() as u32,
                parts.iter().map(|p| p.role).collect(),
            ));
        }
    }
    out
}

/// Walls and floors of all floors as one tagged mesh.
pub struct SceneMesh {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
}

fn push(out: &mut SceneMesh, m: &Mesh, material: u32) {
    let base = u32::try_from(out.vertices.len()).expect("scene exceeds u32 vertices");
    out.vertices
        .extend(m.positions.iter().zip(&m.normals).map(|(p, n)| MeshVertex {
            pos: *p,
            normal: *n,
            material,
        }));
    out.indices.extend(m.indices.iter().map(|i| i + base));
}

pub fn scene_mesh(geo: &HouseGeometry) -> SceneMesh {
    let mut out = SceneMesh {
        vertices: Vec::new(),
        indices: Vec::new(),
    };
    for f in &geo.floors {
        push(&mut out, &f.walls.mesh, MATERIAL_WALL);
        push(&mut out, &f.meshes.floor, MATERIAL_FLOOR);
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
    geo.floors
        .iter()
        .flat_map(|f| &f.edges)
        .map(|[a, b]| EdgeInstance {
            a: a.to_array(),
            b: b.to_array(),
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
