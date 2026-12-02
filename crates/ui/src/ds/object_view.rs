//! A small software view of a furniture preset for the gallery's Objects tab (P8.10.2).
//!
//! Deviation from the plan's "one offscreen orbit per draft": the offscreen renderer reads
//! back synchronously and is test-only (it cannot run in the browser), so the gallery
//! paints each object itself as flat-shaded egui triangles from the same kit meshes the
//! renderer's atlas uses. The real look (lighting, edges, Ultra) is judged in the demo
//! house at preview 5b; the gallery shows the shapes side by side and can be turned.

use egui::{Color32, Mesh, Painter, Pos2, Rect, epaint::Vertex};
use floorlight_house::Shape;
use floorlight_house::presets::Preset;
use floorlight_house::shapes::{Lod, MeshData, ShapeDef, build};
use glam::{Mat4, Vec3};

static CUBE: ShapeDef = ShapeDef::RoundedBox { r: 0.0, seg: 0 };
static CYLINDER: ShapeDef = ShapeDef::Lathe {
    profile: &[[0.5, -0.5], [0.5, 0.5]],
    seg: 20,
};

/// One triangle in object space (metres, z up, front −y).
#[derive(Clone, Copy, Debug)]
struct Tri {
    p: [Vec3; 3],
    n: Vec3,
    emit: bool,
}

/// A preset's triangles at its default size, centred on its bounds.
#[derive(Clone, Debug, Default)]
pub struct PresetMesh {
    tris: Vec<Tri>,
    radius: f32,
}

impl PresetMesh {
    pub fn build(p: &Preset) -> Self {
        let (w, d, h) = p.default_size;
        let size = Mat4::from_scale(Vec3::new(w, d, h));
        let mut tris = Vec::new();
        let mut m = MeshData::default();
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for b in p.parts {
            let def = match b.shape {
                Shape::Cube => &CUBE,
                Shape::Cylinder => &CYLINDER,
                Shape::Kit(def) => def,
            };
            m.clear();
            build(def, Lod::High, &mut m);
            let to = size * b.local();
            for t in m.indices.as_chunks::<3>().0 {
                let p = [0, 1, 2].map(|i| {
                    let v = m.vertices[t[i] as usize];
                    to.transform_point3(Vec3::new(v[0], v[1], v[2]))
                });
                let n = (p[1] - p[0]).cross(p[2] - p[0]);
                if n.length_squared() < 1e-14 {
                    continue;
                }
                for q in p {
                    lo = lo.min(q);
                    hi = hi.max(q);
                }
                tris.push(Tri {
                    p,
                    n: n.normalize(),
                    emit: b.role == floorlight_house::PartRole::Emitter,
                });
            }
        }
        let centre = (lo + hi) / 2.0;
        for t in &mut tris {
            for q in &mut t.p {
                *q -= centre;
            }
        }
        Self {
            radius: ((hi - lo).length() / 2.0).max(1e-3),
            tris,
        }
    }

    pub fn triangles(&self) -> usize {
        self.tris.len()
    }
}

/// Colours of the view.
#[derive(Clone, Copy, Debug)]
pub struct ViewColors {
    pub body: Color32,
    pub glow: Color32,
    pub shade: Color32,
}

/// Paints `mesh` into `rect`, turned by `yaw` (radians around +z) and seen from `pitch`
/// (radians above the horizon), filling about 95 % of the shorter side.
pub fn paint(
    painter: &Painter,
    rect: Rect,
    mesh: &PresetMesh,
    yaw: f32,
    pitch: f32,
    c: ViewColors,
) {
    let rot = Mat4::from_rotation_z(yaw);
    let right = Vec3::X;
    let toward = Vec3::new(0.0, -pitch.cos(), pitch.sin());
    let up = toward.cross(right);
    let light = (-0.45 * right + 0.7 * up + 0.55 * toward).normalize();
    let scale = rect.width().min(rect.height()) * 0.48 / mesh.radius;
    let centre = rect.center();
    let mut visible: Vec<(f32, [Pos2; 3], Color32)> = Vec::with_capacity(mesh.tris.len() / 2);
    for t in &mesh.tris {
        let n = rot.transform_vector3(t.n);
        if n.dot(toward) <= 0.0 {
            continue;
        }
        let mut depth = 0.0;
        let pts = t.p.map(|p| {
            let q = rot.transform_point3(p);
            depth += q.dot(toward);
            Pos2::new(
                centre.x + q.dot(right) * scale,
                centre.y - q.dot(up) * scale,
            )
        });
        let col = if t.emit {
            c.glow
        } else {
            let k = 0.38 + 0.62 * n.dot(light).max(0.0);
            lerp(c.shade, c.body, k)
        };
        visible.push((depth, pts, col));
    }
    // far first (painter's order)
    visible.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Mesh::default();
    for (_, pts, col) in visible {
        let i = out.vertices.len() as u32;
        for pos in pts {
            out.vertices.push(Vertex {
                pos,
                uv: egui::epaint::WHITE_UV,
                color: col,
            });
        }
        out.indices.extend_from_slice(&[i, i + 1, i + 2]);
    }
    painter.add(out);
}

fn lerp(a: Color32, b: Color32, k: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalogue_object_has_a_view_mesh() {
        for p in floorlight_house::presets::catalogue() {
            let m = PresetMesh::build(p);
            assert!(m.triangles() > 0, "{}", p.id);
            let (w, d, h) = p.default_size;
            assert!(m.radius <= Vec3::new(w, d, h).length() / 2.0 + 1e-3);
        }
    }

    #[test]
    fn paint_turns_and_culls() {
        let ctx = egui::Context::default();
        let p = floorlight_house::presets::preset("sofa_3").unwrap();
        let mesh = PresetMesh::build(p);
        let mut counts = Vec::new();
        for yaw in [0.0, std::f32::consts::PI] {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let c = ViewColors {
                    body: Color32::WHITE,
                    glow: Color32::YELLOW,
                    shade: Color32::BLACK,
                };
                paint(
                    ui.painter(),
                    Rect::from_min_size(Pos2::ZERO, egui::vec2(200.0, 160.0)),
                    &mesh,
                    yaw,
                    0.5,
                    c,
                );
            });
            out.textures_delta.clear();
            let n: usize = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Mesh(m) => Some(m.indices.len() / 3),
                    _ => None,
                })
                .sum();
            counts.push(n);
        }
        assert!(
            counts.iter().all(|&n| n > 0 && n < mesh.triangles()),
            "{counts:?}"
        );
    }
}
