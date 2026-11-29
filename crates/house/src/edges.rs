//! Feature edges for the outline pass: mesh boundaries and creases sharper than a threshold.

use std::collections::HashMap;

use glam::Vec3;

use crate::mesh::Mesh;

/// Vertices closer than this are welded.
const WELD_M: f32 = 1e-4;

type Key = (i64, i64, i64);

/// An edge's endpoints, the tag of its first face and the normals of all its faces.
type EdgeFaces = (Vec3, Vec3, u32, Vec<Vec3>);

fn key(p: Vec3) -> Key {
    let q = (p / WELD_M).round();
    (q.x as i64, q.y as i64, q.z as i64)
}

/// Edges where the adjacent faces meet at more than `angle_deg`, plus boundary edges (one
/// face) and non-manifold edges (three or more faces). Coplanar splits produce no edge.
pub fn feature_edges(mesh: &Mesh, angle_deg: f32) -> Vec<[Vec3; 2]> {
    feature_edges_tagged(mesh, angle_deg)
        .into_iter()
        .map(|(e, _)| e)
        .collect()
}

/// [`feature_edges`] with the tag (`Mesh::wall_index`) of the first face at each edge.
pub fn feature_edges_tagged(mesh: &Mesh, angle_deg: f32) -> Vec<([Vec3; 2], u32)> {
    let cos_limit = angle_deg.to_radians().cos();
    let mut faces: HashMap<(Key, Key), EdgeFaces> = HashMap::new();
    for t in mesh.indices.as_chunks::<3>().0 {
        let tag = mesh
            .wall_index
            .get(t[0] as usize)
            .copied()
            .unwrap_or(u32::MAX);
        let [a, b, c] = t.map(|i| Vec3::from(mesh.positions[i as usize]));
        let n = (b - a).cross(c - a);
        if n.length_squared() < 1e-18 {
            continue;
        }
        let n = n.normalize();
        for (p, q) in [(a, b), (b, c), (c, a)] {
            let (kp, kq) = (key(p), key(q));
            if kp == kq {
                continue;
            }
            let k = if kp < kq { (kp, kq) } else { (kq, kp) };
            faces
                .entry(k)
                .or_insert_with(|| (p, q, tag, Vec::new()))
                .3
                .push(n);
        }
    }
    let mut out: Vec<([Vec3; 2], u32)> = faces
        .into_values()
        .filter(|(_, _, _, normals)| match normals.as_slice() {
            [_] => true,
            [n1, n2] => n1.dot(*n2) < cos_limit,
            _ => true,
        })
        .map(|(p, q, tag, _)| ([p, q], tag))
        .collect();
    // deterministic order (HashMap iteration is not)
    out.sort_by(|(a, _), (b, _)| {
        let ka = (key(a[0]), key(a[1]));
        let kb = (key(b[0]), key(b[1]));
        ka.cmp(&kb)
    });
    out
}
