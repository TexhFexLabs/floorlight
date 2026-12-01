//! The mesh atlas (P8.10.1, plan decision D34): every part shape (the unit cube, the unit
//! cylinder and each shape of the kit at both levels of detail) in one vertex buffer and
//! one index buffer, built once at startup. A shape's indices start at 0 (u16), and a draw
//! binds the vertex buffer at the shape's byte offset: WebGL2 has no base vertex, so this
//! is how one buffer serves every shape there too.

use std::ops::Range;

use floorlight_house::Shape;
use floorlight_house::shapes::{Lod, MeshData, ShapeDef, build};

use crate::gpu::GpuContext;
use crate::mem::TrackedBuffer;

/// Where a shape lies in the atlas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtlasRange {
    /// Index range (indices are local to the shape).
    pub first_index: u32,
    pub index_count: u32,
    /// Byte offset of the shape's first vertex.
    pub vertex_offset: u64,
    pub vertex_count: u32,
}

impl AtlasRange {
    pub fn indices(&self) -> Range<u32> {
        self.first_index..self.first_index + self.index_count
    }
}

/// Bytes per atlas vertex (position, normal).
pub const VERTEX_BYTES: u64 = 24;

/// The atlas on the CPU (built and tested without a GPU).
#[derive(Clone, Debug, Default)]
pub struct AtlasData {
    pub vertices: Vec<[f32; 6]>,
    pub indices: Vec<u16>,
    entries: Vec<(Shape, Lod, AtlasRange)>,
}

impl AtlasData {
    /// The cube, the cylinder and every `kit` shape at both levels of detail.
    pub fn build(kit: &[&'static ShapeDef]) -> Self {
        let mut a = Self::default();
        let cube = crate::renderer::unit_cube();
        let cylinder = crate::renderer::unit_cylinder(crate::renderer::CYLINDER_SEGMENTS);
        for lod in [Lod::High, Lod::Low] {
            a.push(Shape::Cube, lod, &cube.0, &cube.1);
            a.push(Shape::Cylinder, lod, &cylinder.0, &cylinder.1);
        }
        let mut m = MeshData::default();
        for &def in kit {
            for lod in [Lod::High, Lod::Low] {
                m.clear();
                build(def, lod, &mut m);
                a.push(Shape::Kit(def), lod, &m.vertices, &m.indices);
            }
        }
        a
    }

    fn push(&mut self, shape: Shape, lod: Lod, vertices: &[[f32; 6]], indices: &[u16]) {
        // the same mesh at both levels: share it
        if let Some(&(_, _, r)) = self
            .entries
            .iter()
            .find(|(s, _, r)| *s == shape && r.vertex_count as usize == vertices.len())
            .filter(|(_, _, r)| {
                let at = (r.vertex_offset / VERTEX_BYTES) as usize;
                self.vertices[at..at + vertices.len()] == *vertices
                    && self.indices[r.indices().start as usize..r.indices().end as usize]
                        == *indices
            })
        {
            self.entries.push((shape, lod, r));
            return;
        }
        let r = AtlasRange {
            first_index: self.indices.len() as u32,
            index_count: indices.len() as u32,
            vertex_offset: self.vertices.len() as u64 * VERTEX_BYTES,
            vertex_count: vertices.len() as u32,
        };
        self.vertices.extend_from_slice(vertices);
        self.indices.extend_from_slice(indices);
        self.entries.push((shape, lod, r));
    }

    /// Where `shape` at `lod` lies; `None` for a kit shape the atlas was not built with.
    pub fn range(&self, shape: Shape, lod: Lod) -> Option<AtlasRange> {
        self.entries
            .iter()
            .find(|(s, l, _)| *l == lod && same(*s, shape))
            .map(|(_, _, r)| *r)
    }

    /// Every range (tests).
    pub fn ranges(&self) -> impl Iterator<Item = (Shape, Lod, AtlasRange)> + '_ {
        self.entries.iter().copied()
    }
}

/// Kit shapes compare by identity first (the registry's statics), then by value.
fn same(a: Shape, b: Shape) -> bool {
    match (a, b) {
        (Shape::Kit(x), Shape::Kit(y)) => std::ptr::eq(x, y) || x == y,
        _ => a == b,
    }
}

/// The atlas on the GPU.
pub struct Atlas {
    pub vertices: TrackedBuffer,
    pub indices: TrackedBuffer,
    data: AtlasData,
}

impl Atlas {
    pub fn new(gpu: &GpuContext, kit: &[&'static ShapeDef]) -> Self {
        let mut data = AtlasData::build(kit);
        // a buffer of 4-byte multiples (wgpu's copy alignment): pad the u16 indices
        let mut idx = data.indices.clone();
        if idx.len() % 2 == 1 {
            idx.push(0);
        }
        let vertices = TrackedBuffer::with_data(
            &gpu.device,
            "atlas vertices",
            wgpu::BufferUsages::VERTEX,
            bytemuck::cast_slice(&data.vertices),
            &gpu.mem,
        );
        let indices = TrackedBuffer::with_data(
            &gpu.device,
            "atlas indices",
            wgpu::BufferUsages::INDEX,
            bytemuck::cast_slice(&idx),
            &gpu.mem,
        );
        // the CPU copies are not needed after the upload
        data.vertices = Vec::new();
        data.indices = Vec::new();
        Self {
            vertices,
            indices,
            data,
        }
    }

    pub fn range(&self, shape: Shape, lod: Lod) -> Option<AtlasRange> {
        self.data.range(shape, lod)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static VASE: [[f32; 2]; 3] = [[0.3, -0.5], [0.5, 0.0], [0.2, 0.5]];
    static ROUND: ShapeDef = ShapeDef::RoundedBox { r: 0.1, seg: 4 };
    static TURNED: ShapeDef = ShapeDef::Lathe {
        profile: &VASE,
        seg: 32,
    };

    /// D34: every range indexes only its own vertices with u16 indices, and the cube and
    /// cylinder are there at both levels.
    #[test]
    fn atlas_ranges_fit_u16() {
        let a = AtlasData::build(&[&ROUND, &TURNED]);
        let mut n = 0;
        for (shape, lod, r) in a.ranges() {
            n += 1;
            assert!(r.vertex_count <= u32::from(u16::MAX) + 1, "{shape:?}");
            let at = (r.vertex_offset / VERTEX_BYTES) as usize;
            assert!(at + r.vertex_count as usize <= a.vertices.len());
            let idx = &a.indices[r.indices().start as usize..r.indices().end as usize];
            assert!(!idx.is_empty(), "{shape:?} {lod:?}");
            assert!(
                idx.iter().all(|&i| u32::from(i) < r.vertex_count),
                "{shape:?} {lod:?} indexes outside its vertices"
            );
        }
        assert_eq!(n, 8, "4 shapes × 2 levels");
        for shape in [
            Shape::Cube,
            Shape::Cylinder,
            Shape::Kit(&ROUND),
            Shape::Kit(&TURNED),
        ] {
            for lod in [Lod::High, Lod::Low] {
                assert!(a.range(shape, lod).is_some(), "{shape:?} {lod:?}");
            }
        }
        // the low level of the lathe is smaller; the cube shares one mesh
        let hi = a.range(Shape::Kit(&TURNED), Lod::High).unwrap();
        let lo = a.range(Shape::Kit(&TURNED), Lod::Low).unwrap();
        assert!(lo.index_count < hi.index_count);
        assert_eq!(
            a.range(Shape::Cube, Lod::High),
            a.range(Shape::Cube, Lod::Low)
        );
        // a kit shape the atlas does not know has no range
        static OTHER: ShapeDef = ShapeDef::RoundedBox { r: 0.3, seg: 2 };
        assert_eq!(a.range(Shape::Kit(&OTHER), Lod::High), None);
    }
}
