//! The shape kit (P8.10.1, ADR 0046, plan decision D34): rounded boxes, lathe solids and
//! extrusions, built in code into small meshes. Every shape fills the unit cube
//! (x, y, z −0.5…0.5) like the plain cube and cylinder, so a part's transform places and
//! scales it the same way and the object's pick box still bounds it. Two levels of detail:
//! `High` for the normal levels, `Low` (fewer segments, no rounding) for quality Low.
//!
//! Deviation from D34: the sizes (`size`, `h`) are not part of the definition; the part's
//! transform scales the unit shape, as for the cube and cylinder.

use glam::{Vec2, Vec3};

/// A shape of the kit, in unit space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShapeDef {
    /// The unit cube with its edges rounded by `r` (0…0.5), `seg` segments per quarter
    /// round.
    RoundedBox { r: f32, seg: u8 },
    /// A profile `(radius 0…0.5, z −0.5…0.5)`, bottom to top, revolved around +Z in `seg`
    /// segments. Caps close a profile that starts or ends off the axis.
    Lathe {
        profile: &'static [[f32; 2]],
        seg: u8,
    },
    /// A closed counter-clockwise outline in x, y (−0.5…0.5) extruded over z −0.5…0.5,
    /// with flat caps.
    Extrude { outline: &'static [[f32; 2]] },
}

/// Level of detail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lod {
    High,
    Low,
}

/// Interleaved vertices (position, normal) and u16 indices, as the renderer uses them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshData {
    pub vertices: Vec<[f32; 6]>,
    pub indices: Vec<u16>,
}

impl MeshData {
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
    }

    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }

    fn vertex(&mut self, p: Vec3, n: Vec3) -> u16 {
        let i = self.vertices.len() as u16;
        self.vertices.push([p.x, p.y, p.z, n.x, n.y, n.z]);
        i
    }

    fn tri(&mut self, a: u16, b: u16, c: u16) {
        self.indices.extend_from_slice(&[a, b, c]);
    }

    /// The bounds of every vertex.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.vertices.iter().fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(lo, hi), v| {
                let p = Vec3::new(v[0], v[1], v[2]);
                (lo.min(p), hi.max(p))
            },
        )
    }
}

/// Appends `def` at `lod` to `out` (indices start at 0 for this shape: `out` should be
/// empty, or the caller offsets them with a base vertex).
pub fn build(def: &ShapeDef, lod: Lod, out: &mut MeshData) {
    match *def {
        ShapeDef::RoundedBox { r, seg } => {
            let seg = if lod == Lod::Low { 0 } else { seg };
            rounded_box(r.clamp(0.0, 0.5), seg, out)
        }
        ShapeDef::Lathe { profile, seg } => {
            let seg = if lod == Lod::Low {
                (seg / 2).max(6)
            } else {
                seg.max(3)
            };
            lathe(profile, seg, out)
        }
        ShapeDef::Extrude { outline } => extrude(outline, out),
    }
}

/// A box whose 12 edges and 8 corners are rounded by `r`: a sphere-swept inner box of
/// half-size `0.5 − r`. Each face is a grid whose directions follow the cube-sphere map
/// `normalize(n + u·tan a_u + v·tan a_v)` with |a| ≤ 45°, so neighbouring faces meet on
/// the diagonals with the same positions and normals. `seg` 0 = the plain cube.
fn rounded_box(r: f32, seg: u8, out: &mut MeshData) {
    let r = if seg == 0 { 0.0 } else { r };
    let inner = 0.5 - r;
    let quarter = std::f32::consts::FRAC_PI_4;
    // samples along one face axis: (side, angle): the round toward −, then toward +
    let s = seg.max(1) as f32;
    let mut axis: Vec<(f32, f32)> = (0..=seg)
        .map(|i| (-1.0, quarter * (1.0 - i as f32 / s)))
        .collect();
    axis.extend((0..=seg).map(|i| (1.0, quarter * i as f32 / s)));
    if seg == 0 {
        axis = vec![(-1.0, 0.0), (1.0, 0.0)];
    }
    let m = axis.len();
    let faces = [
        (Vec3::X, Vec3::Y, Vec3::Z),
        (Vec3::NEG_X, Vec3::NEG_Y, Vec3::Z),
        (Vec3::Y, Vec3::NEG_X, Vec3::Z),
        (Vec3::NEG_Y, Vec3::X, Vec3::Z),
        (Vec3::Z, Vec3::X, Vec3::Y),
        (Vec3::NEG_Z, Vec3::X, Vec3::NEG_Y),
    ];
    for (nrm, u, v) in faces {
        let base = out.vertices.len() as u16;
        for &(sv, av) in &axis {
            for &(su, au) in &axis {
                let dir = (nrm + u * (su * au.tan()) + v * (sv * av.tan())).normalize();
                let centre = nrm * inner + u * (su * inner) + v * (sv * inner);
                let (p, n) = if seg == 0 {
                    (nrm * 0.5 + u * (su * 0.5) + v * (sv * 0.5), nrm)
                } else {
                    (centre + dir * r, dir)
                };
                out.vertex(p, n);
            }
        }
        for j in 0..m - 1 {
            for i in 0..m - 1 {
                let a = base + (j * m + i) as u16;
                let b = a + 1;
                let c = a + m as u16;
                let d = c + 1;
                out.tri(a, b, d);
                out.tri(a, d, c);
            }
        }
    }
}

/// Revolves `profile` around +Z.
fn lathe(profile: &[[f32; 2]], seg: u8, out: &mut MeshData) {
    let seg = seg as usize;
    let pts: Vec<Vec2> = profile.iter().map(|&p| Vec2::from(p)).collect();
    if pts.len() < 2 {
        return;
    }
    let ring = |a: f32| Vec2::new(a.cos(), a.sin());
    // side: one vertex column per segment edge (+1 to close the seam with its own normal)
    for k in 0..pts.len() - 1 {
        let (p0, p1) = (pts[k], pts[k + 1]);
        let d = p1 - p0;
        if d.length_squared() < 1e-12 {
            continue;
        }
        // outward profile normal (radius, z): perpendicular to the segment
        let pn = Vec2::new(d.y, -d.x).normalize();
        let base = out.vertices.len() as u16;
        for s in 0..=seg {
            let c = ring(s as f32 / seg as f32 * std::f32::consts::TAU);
            for p in [p0, p1] {
                out.vertex(
                    Vec3::new(c.x * p.x, c.y * p.x, p.y),
                    Vec3::new(c.x * pn.x, c.y * pn.x, pn.y).normalize_or(Vec3::Z),
                );
            }
        }
        for s in 0..seg as u16 {
            let a = base + 2 * s;
            out.tri(a, a + 2, a + 3);
            out.tri(a, a + 3, a + 1);
        }
    }
    // caps where the profile ends off the axis
    for (p, up) in [(pts[0], false), (pts[pts.len() - 1], true)] {
        if p.x <= 1e-5 {
            continue;
        }
        let n = if up { Vec3::Z } else { Vec3::NEG_Z };
        let centre = out.vertex(Vec3::new(0.0, 0.0, p.y), n);
        let base = out.vertices.len() as u16;
        for s in 0..seg {
            let c = ring(s as f32 / seg as f32 * std::f32::consts::TAU);
            out.vertex(Vec3::new(c.x * p.x, c.y * p.x, p.y), n);
        }
        for s in 0..seg as u16 {
            let (a, b) = (base + s, base + (s + 1) % seg as u16);
            if up {
                out.tri(centre, a, b);
            } else {
                out.tri(centre, b, a);
            }
        }
    }
}

/// Extrudes a counter-clockwise `outline` over z −0.5…0.5 with flat caps (ear clipping
/// for the caps, so concave outlines like an L work).
fn extrude(outline: &[[f32; 2]], out: &mut MeshData) {
    let pts: Vec<Vec2> = outline.iter().map(|&p| Vec2::from(p)).collect();
    let n = pts.len();
    if n < 3 {
        return;
    }
    // sides: flat-shaded quads
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let d = b - a;
        let nrm = Vec3::new(d.y, -d.x, 0.0).normalize_or(Vec3::X);
        let v0 = out.vertex(a.extend(-0.5), nrm);
        let v1 = out.vertex(b.extend(-0.5), nrm);
        let v2 = out.vertex(b.extend(0.5), nrm);
        let v3 = out.vertex(a.extend(0.5), nrm);
        out.tri(v0, v1, v2);
        out.tri(v0, v2, v3);
    }
    // caps (earcut, as the floor polygons)
    let mut tris: Vec<u32> = Vec::new();
    earcut::Earcut::new().earcut(pts.iter().map(|p| [p.x, p.y]), &[] as &[u32], &mut tris);
    for (z, nrm, up) in [(0.5, Vec3::Z, true), (-0.5, Vec3::NEG_Z, false)] {
        let base = out.vertices.len() as u16;
        for p in &pts {
            out.vertex(p.extend(z), nrm);
        }
        for t in tris.chunks(3) {
            let (a, b, c) = (pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]);
            let [i, j, k] = [t[0], t[1], t[2]].map(|i| base + i as u16);
            if ((b - a).perp_dot(c - a) > 0.0) == up {
                out.tri(i, j, k);
            } else {
                out.tri(i, k, j);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every edge is shared by exactly two triangles in opposite directions (a closed,
    /// consistently wound surface), allowing seams: positions are compared, not indices.
    fn is_closed(m: &MeshData) -> bool {
        use std::collections::HashMap;
        let key = |i: u16| {
            let v = m.vertices[i as usize];
            (
                (v[0] * 1e4).round() as i64,
                (v[1] * 1e4).round() as i64,
                (v[2] * 1e4).round() as i64,
            )
        };
        let mut edges: HashMap<_, i32> = HashMap::new();
        for t in m.indices.chunks(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (ka, kb) = (key(a), key(b));
                if ka == kb {
                    continue;
                }
                *edges.entry((ka, kb)).or_default() += 1;
                *edges.entry((kb, ka)).or_default() -= 1;
            }
        }
        edges.values().all(|&c| c == 0)
    }

    fn within_unit(m: &MeshData) -> bool {
        let (lo, hi) = m.bounds();
        lo.cmpge(Vec3::splat(-0.5 - 1e-4)).all() && hi.cmple(Vec3::splat(0.5 + 1e-4)).all()
    }

    /// Normals point away from the shape's centre (convex shapes).
    fn outward(m: &MeshData) -> bool {
        m.vertices.iter().all(|v| {
            let p = Vec3::new(v[0], v[1], v[2]);
            let n = Vec3::new(v[3], v[4], v[5]);
            p.length() < 1e-4 || n.dot(p) > -1e-4
        })
    }

    #[test]
    fn rounded_box_is_closed_and_bounded() {
        let mut m = MeshData::default();
        build(&ShapeDef::RoundedBox { r: 0.12, seg: 3 }, Lod::High, &mut m);
        assert!(is_closed(&m), "closed");
        assert!(within_unit(&m));
        assert!(outward(&m));
        let (lo, hi) = m.bounds();
        assert!(
            (hi - lo - Vec3::ONE).abs().max_element() < 1e-4,
            "fills the unit cube"
        );
        // the corner is cut: no vertex at (0.5, 0.5, 0.5)
        assert!(
            !m.vertices
                .iter()
                .any(|v| Vec3::new(v[0], v[1], v[2]).distance(Vec3::splat(0.5)) < 0.01)
        );
    }

    #[test]
    fn lathe_profile_revolves() {
        static VASE: [[f32; 2]; 4] = [[0.3, -0.5], [0.5, -0.1], [0.35, 0.3], [0.2, 0.5]];
        let mut m = MeshData::default();
        build(
            &ShapeDef::Lathe {
                profile: &VASE,
                seg: 16,
            },
            Lod::High,
            &mut m,
        );
        assert!(is_closed(&m), "caps close it");
        assert!(within_unit(&m));
        let (lo, hi) = m.bounds();
        assert!(
            (hi.x - 0.5).abs() < 1e-4 && (lo.x + 0.5).abs() < 1e-4,
            "widest ring"
        );
        // every side vertex sits at its profile radius
        for v in &m.vertices {
            let r = Vec2::new(v[0], v[1]).length();
            assert!(r <= 0.5 + 1e-4);
        }
    }

    #[test]
    fn extrude_l_outline() {
        static L: [[f32; 2]; 6] = [
            [-0.5, -0.5],
            [0.5, -0.5],
            [0.5, 0.0],
            [0.0, 0.0],
            [0.0, 0.5],
            [-0.5, 0.5],
        ];
        let mut m = MeshData::default();
        build(&ShapeDef::Extrude { outline: &L }, Lod::High, &mut m);
        assert!(is_closed(&m));
        assert!(within_unit(&m));
        // 6 side quads + 2 caps of 4 triangles
        assert_eq!(m.triangles(), 6 * 2 + 2 * 4);
        // the notch stays empty: no cap triangle covers (0.25, 0.25)
        let covers = m.indices.chunks(3).any(|t| {
            let p = |i: u16| {
                let v = m.vertices[i as usize];
                Vec2::new(v[0], v[1])
            };
            v_eq(m.vertices[t[0] as usize][2], 0.5)
                && crate::rooms::contains(&[p(t[0]), p(t[1]), p(t[2])], Vec2::new(0.25, 0.25))
        });
        assert!(!covers);
    }

    fn v_eq(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    #[test]
    fn low_lod_has_fewer_triangles() {
        static CUP: [[f32; 2]; 3] = [[0.4, -0.5], [0.5, 0.2], [0.45, 0.5]];
        for def in [
            ShapeDef::RoundedBox { r: 0.1, seg: 3 },
            ShapeDef::Lathe {
                profile: &CUP,
                seg: 24,
            },
        ] {
            let (mut hi, mut lo) = (MeshData::default(), MeshData::default());
            build(&def, Lod::High, &mut hi);
            build(&def, Lod::Low, &mut lo);
            assert!(lo.triangles() < hi.triangles(), "{def:?}");
            assert!(is_closed(&lo), "{def:?}");
        }
    }
}
