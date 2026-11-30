//! Glass surfaces (spec §4.6, ADR 0042, plan decisions D13/D14): a tinted panel over the
//! blurred 3D backdrop at quality High, an 88–90 % opaque panel without blur otherwise.

use egui::{Color32, Mesh, Pos2, Rect, Stroke, StrokeKind, TextureId, Ui};

/// The blurred backdrop texture the renderer registered with egui (`None`: no blur, quality
/// below High or no 3D scene).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BackdropTex(pub Option<TextureId>);

fn backdrop_id() -> egui::Id {
    egui::Id::unique("ds-backdrop-tex")
}

/// Sets (or clears) the backdrop for the glass surfaces.
pub fn set_backdrop(ctx: &egui::Context, tex: BackdropTex) {
    ctx.data_mut(|d| d.insert_temp(backdrop_id(), tex));
}

fn backdrop(ctx: &egui::Context) -> BackdropTex {
    ctx.data(|d| d.get_temp(backdrop_id())).unwrap_or_default()
}

/// A rounded-rect fan mesh over `rect` sampling `tex` at the screen position (D14).
fn backdrop_mesh(rect: Rect, radius: f32, tex: TextureId, screen: Rect) -> Mesh {
    let mut mesh = Mesh::with_texture(tex);
    let uv = |p: Pos2| {
        Pos2::new(
            (p.x - screen.min.x) / screen.width(),
            (p.y - screen.min.y) / screen.height(),
        )
    };
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let corners = [
        (Pos2::new(rect.max.x - r, rect.min.y + r), -90.0_f32),
        (Pos2::new(rect.max.x - r, rect.max.y - r), 0.0),
        (Pos2::new(rect.min.x + r, rect.max.y - r), 90.0),
        (Pos2::new(rect.min.x + r, rect.min.y + r), 180.0),
    ];
    let c = rect.center();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: c,
        uv: uv(c),
        color: Color32::WHITE, // style-ok: texture tint
    });
    for (center, start) in corners {
        for k in 0..=6 {
            let a = (start + 15.0 * k as f32).to_radians();
            let p = center + egui::vec2(a.cos(), a.sin()) * r;
            mesh.vertices.push(egui::epaint::Vertex {
                pos: p,
                uv: uv(p),
                color: Color32::WHITE, // style-ok: texture tint
            });
        }
    }
    let n = mesh.vertices.len() as u32 - 1;
    for i in 1..=n {
        mesh.add_triangle(0, i, if i == n { 1 } else { i + 1 });
    }
    mesh
}

/// Paints a glass surface into `rect`: blurred backdrop + light tint at High, otherwise the
/// opaque glass colour; then the `line2` border and, with `shadow`, the drop shadow.
pub fn paint_glass(ui: &Ui, rect: Rect, radius: f32, shadow: bool) {
    let t = crate::ds::tokens(ui.ctx());
    let p = ui.painter();
    if shadow {
        let s = egui::Shadow {
            offset: [0, 30],
            blur: 80,
            spread: 0,
            color: t.shade,
        };
        p.add(s.as_shape(rect, radius));
    }
    match backdrop(ui.ctx()).0 {
        Some(tex) => {
            p.add(backdrop_mesh(rect, radius, tex, ui.ctx().content_rect()));
            p.rect_filled(rect, radius, t.glass_blur);
        }
        None => {
            p.rect_filled(rect, radius, t.glass);
        }
    }
    p.rect_stroke(rect, radius, Stroke::new(1.0, t.line2), StrokeKind::Inside);
}

/// A floating glass panel at a fixed screen rect (the 3D view's detail panel, cards).
pub struct GlassPanel {
    id: egui::Id,
    rect: Option<Rect>,
}

impl GlassPanel {
    pub fn new(id: impl std::hash::Hash + std::fmt::Debug) -> Self {
        Self {
            id: egui::Id::unique("ds-glass").with(id),
            rect: None,
        }
    }

    pub fn rect(mut self, rect: Rect) -> Self {
        self.rect = Some(rect);
        self
    }

    pub fn show<R>(
        self,
        ctx: &egui::Context,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> egui::InnerResponse<R> {
        let t = crate::ds::tokens(ctx);
        let rect = self
            .rect
            .unwrap_or_else(|| ctx.content_rect().shrink(t.space[5]));
        egui::Area::new(self.id)
            .fixed_pos(rect.min)
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                ui.set_min_size(rect.size());
                ui.set_max_size(rect.size());
                paint_glass(ui, rect, t.radius.panel, true);
                let inner = rect.shrink(t.space[4]);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                add(&mut child)
            })
    }
}

/// A glass bar sized to its content (the bottom segmented bar, toolbars).
pub struct FloatingBar;

impl FloatingBar {
    pub fn show<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
        let t = crate::ds::tokens(ui.ctx());
        let where_ = ui.painter().add(egui::Shape::Noop);
        let r = egui::Frame::new()
            .inner_margin(t.space[0])
            .show(ui, |ui| ui.horizontal(add).inner);
        let rect = r.response.rect;
        let mut glass = Vec::new();
        {
            let tex = backdrop(ui.ctx()).0;
            if let Some(tex) = tex {
                glass.push(egui::Shape::mesh(backdrop_mesh(
                    rect,
                    12.0,
                    tex,
                    ui.ctx().content_rect(),
                )));
                glass.push(egui::Shape::rect_filled(rect, 12.0, t.glass_blur));
            } else {
                glass.push(egui::Shape::rect_filled(rect, 12.0, t.glass));
            }
            glass.push(egui::Shape::rect_stroke(
                rect,
                12.0,
                Stroke::new(1.0, t.line2),
                StrokeKind::Inside,
            ));
        }
        ui.painter().set(where_, egui::Shape::Vec(glass));
        r.inner
    }
}
