//! Plain triangle meshes produced by the geometry builders.

use std::ops::Range;

use glam::{Vec2, Vec3};

use crate::model::WallId;

/// Flat-shaded triangles: every face has its own vertices.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Index of the wall (in `Floor::walls`) each vertex belongs to; used by cutaway and
    /// picking. `u32::MAX` for non-wall geometry.
    pub wall_index: Vec<u32>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    fn vertex(&mut self, p: Vec3, n: Vec3, tag: u32) -> u32 {
        let i = u32::try_from(self.positions.len()).expect("mesh exceeds u32 vertices");
        self.positions.push(p.to_array());
        self.normals.push(n.to_array());
        self.wall_index.push(tag);
        i
    }

    /// A quad `a b c d` in counter-clockwise order seen from the side `n` points to.
    pub fn quad(&mut self, [a, b, c, d]: [Vec3; 4], n: Vec3, tag: u32) {
        let i = [a, b, c, d].map(|p| self.vertex(p, n, tag));
        self.indices
            .extend_from_slice(&[i[0], i[1], i[2], i[0], i[2], i[3]]);
    }

    /// A planar quad facing `n`; the winding is fixed up to match.
    pub fn quad_facing(&mut self, [a, b, c, d]: [Vec3; 4], n: Vec3, tag: u32) {
        if (b - a).cross(c - a).dot(n) >= 0.0 {
            self.quad([a, b, c, d], n, tag);
        } else {
            self.quad([a, d, c, b], n, tag);
        }
    }

    /// A triangle facing `n`; the winding is fixed up to match.
    pub fn triangle_facing(&mut self, [a, b, c]: [Vec3; 3], n: Vec3, tag: u32) {
        let i = [a, b, c].map(|p| self.vertex(p, n, tag));
        if (b - a).cross(c - a).dot(n) >= 0.0 {
            self.indices.extend_from_slice(&i);
        } else {
            self.indices.extend_from_slice(&[i[0], i[2], i[1]]);
        }
    }

    /// A horizontal polygon at height `z`, facing up (`up`) or down. Concave is fine.
    pub fn polygon(&mut self, pts: &[Vec2], z: f32, up: bool, tag: u32) {
        if pts.len() < 3 {
            return;
        }
        let mut tris: Vec<u32> = Vec::new();
        earcut::Earcut::new().earcut(pts.iter().map(|p| [p.x, p.y]), &[] as &[u32], &mut tris);
        let n = if up { Vec3::Z } else { Vec3::NEG_Z };
        let base = u32::try_from(self.positions.len()).expect("mesh exceeds u32 vertices");
        for p in pts {
            self.vertex(p.extend(z), n, tag);
        }
        for t in tris.as_chunks::<3>().0 {
            let (a, b, c) = (pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]);
            let ccw = (b - a).perp_dot(c - a) > 0.0;
            if ccw == up {
                self.indices
                    .extend_from_slice(&[base + t[0], base + t[1], base + t[2]]);
            } else {
                self.indices
                    .extend_from_slice(&[base + t[0], base + t[2], base + t[1]]);
            }
        }
    }

    /// A horizontal polygon with holes at height `z` (1.3 floor voids); like
    /// [`Mesh::polygon`], holes must lie inside `outer` and not touch each other.
    pub fn polygon_with_holes(
        &mut self,
        outer: &[Vec2],
        holes: &[&[Vec2]],
        z: f32,
        up: bool,
        tag: u32,
    ) {
        if holes.is_empty() {
            return self.polygon(outer, z, up, tag);
        }
        if outer.len() < 3 {
            return;
        }
        let mut pts: Vec<Vec2> = outer.to_vec();
        let mut starts: Vec<u32> = Vec::with_capacity(holes.len());
        for h in holes.iter().filter(|h| h.len() >= 3) {
            starts.push(u32::try_from(pts.len()).expect("polygon exceeds u32 points"));
            pts.extend_from_slice(h);
        }
        let mut tris: Vec<u32> = Vec::new();
        earcut::Earcut::new().earcut(pts.iter().map(|p| [p.x, p.y]), &starts, &mut tris);
        let n = if up { Vec3::Z } else { Vec3::NEG_Z };
        let base = u32::try_from(self.positions.len()).expect("mesh exceeds u32 vertices");
        for p in &pts {
            self.vertex(p.extend(z), n, tag);
        }
        for t in tris.as_chunks::<3>().0 {
            let (a, b, c) = (pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]);
            let ccw = (b - a).perp_dot(c - a) > 0.0;
            if ccw == up {
                self.indices
                    .extend_from_slice(&[base + t[0], base + t[1], base + t[2]]);
            } else {
                self.indices
                    .extend_from_slice(&[base + t[0], base + t[2], base + t[1]]);
            }
        }
    }

    /// Appends another mesh.
    pub fn append(&mut self, other: &Mesh) {
        let base = u32::try_from(self.positions.len()).expect("mesh exceeds u32 vertices");
        self.positions.extend_from_slice(&other.positions);
        self.normals.extend_from_slice(&other.normals);
        self.wall_index.extend_from_slice(&other.wall_index);
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }

    /// Sum of triangle areas.
    pub fn area(&self) -> f32 {
        self.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(self.positions[i as usize]));
                (b - a).cross(c - a).length() / 2.0
            })
            .sum()
    }
}

/// All walls of one floor, with the index range each wall occupies.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WallMesh {
    pub mesh: Mesh,
    pub walls: Vec<(WallId, Range<u32>)>,
}
