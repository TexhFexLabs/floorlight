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

/// The glass painted in the current pass (the blur runs only under it, preview 5).
#[derive(Clone, Default)]
struct GlassRects {
    pass: u64,
    rects: Vec<Rect>,
}

fn glass_rects_id() -> egui::Id {
    egui::Id::unique("ds-glass-rects")
}

fn record_glass(ctx: &egui::Context, rect: Rect) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let g = d.get_temp_mut_or_default::<GlassRects>(glass_rects_id());
        if g.pass != pass {
            g.pass = pass;
            g.rects.clear();
        }
        g.rects.push(rect);
    });
}

/// The glass rects (points) of the last pass into `out` (cleared first); empty when the
/// last pass painted no blurred glass.
pub fn glass_rects(ctx: &egui::Context, out: &mut Vec<Rect>) {
    out.clear();
    let last = ctx.cumulative_pass_nr().saturating_sub(1);
    ctx.data(|d| {
        if let Some(g) = d.get_temp::<GlassRects>(glass_rects_id())
            && g.pass == last
        {
            out.extend_from_slice(&g.rects);
        }
    });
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
    ui.painter().add(egui::Shape::Vec(glass_shapes(
        ui.ctx(),
        rect,
        radius,
        shadow,
    )));
}

/// The shapes of [`paint_glass`], for a painter slot reserved before the content.
pub fn glass_shapes(
    ctx: &egui::Context,
    rect: Rect,
    radius: f32,
    shadow: bool,
) -> Vec<egui::Shape> {
    let t = crate::ds::tokens(ctx);
    let mut v = Vec::with_capacity(4);
    if shadow {
        let s = egui::Shadow {
            offset: [0, 30],
            blur: 80,
            spread: 0,
            color: t.shade,
        };
        v.push(s.as_shape(rect, radius).into());
    }
    match backdrop(ctx).0 {
        Some(tex) => {
            record_glass(ctx, rect);
            v.push(egui::Shape::mesh(backdrop_mesh(
                rect,
                radius,
                tex,
                ctx.content_rect(),
            )));
            v.push(egui::Shape::rect_filled(rect, radius, t.glass_blur));
        }
        None => v.push(egui::Shape::rect_filled(rect, radius, t.glass)),
    }
    v.push(egui::Shape::rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, t.line2),
        StrokeKind::Inside,
    ));
    v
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
            .fade_in(false)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn collect_shapes<'a>(
        shapes: &'a [egui::epaint::ClippedShape],
        out: &mut Vec<&'a egui::Shape>,
    ) {
        fn walk<'a>(s: &'a egui::Shape, out: &mut Vec<&'a egui::Shape>) {
            match s {
                egui::Shape::Vec(v) => {
                    for child in v {
                        walk(child, out);
                    }
                }
                other => out.push(other),
            }
        }
        for cs in shapes {
            walk(&cs.shape, out);
        }
    }

    /// Preview 5: the glass painted in a pass is reported for the blur, only with a
    /// backdrop, and the list starts over with every pass.
    #[test]
    fn glass_rects_are_reported_per_pass() {
        let ctx = egui::Context::default();
        crate::ds::apply(&ctx, &crate::ds::Tokens::fallback(), egui::Visuals::dark());
        let a = Rect::from_min_size(Pos2::new(20.0, 20.0), egui::vec2(100.0, 50.0));
        let run = |n: usize| {
            let mut o = ctx.run_ui(egui::RawInput::default(), |ui| {
                for i in 0..n {
                    paint_glass(
                        ui,
                        a.translate(egui::vec2(0.0, 60.0 * i as f32)),
                        8.0,
                        false,
                    );
                }
            });
            o.textures_delta.clear();
        };
        let mut got = Vec::new();
        set_backdrop(&ctx, BackdropTex(None));
        run(2);
        glass_rects(&ctx, &mut got);
        assert!(got.is_empty(), "no backdrop: nothing to blur");
        set_backdrop(&ctx, BackdropTex(Some(TextureId::User(1))));
        run(2);
        glass_rects(&ctx, &mut got);
        assert_eq!(got, vec![a, a.translate(egui::vec2(0.0, 60.0))]);
        run(1);
        glass_rects(&ctx, &mut got);
        assert_eq!(got, vec![a], "a new pass starts a new list");
    }

    /// P8.2.2: without a backdrop texture `GlassPanel` paints the opaque `glass` tint and no
    /// textured mesh; with a backdrop texture it paints the rounded backdrop mesh + `glass_blur`.
    #[test]
    fn glass_falls_back_to_opaque_without_texture() {
        let ctx = egui::Context::default();
        let tokens = crate::ds::Tokens::fallback();
        crate::ds::apply(&ctx, &tokens, egui::Visuals::dark());
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))),
            ..Default::default()
        };

        set_backdrop(&ctx, BackdropTex(None));
        let mut out_opaque = None;
        for _ in 0..2 {
            let mut o = ctx.run_ui(raw.clone(), |ui| {
                GlassPanel::new("test")
                    .rect(Rect::from_min_size(
                        Pos2::new(20.0, 20.0),
                        egui::vec2(200.0, 200.0),
                    ))
                    .show(ui.ctx(), |ui| {
                        ui.label("hello");
                    });
            });
            o.textures_delta.clear();
            out_opaque = Some(o);
        }
        let out_opaque = out_opaque.unwrap();
        let mut flat = Vec::new();
        collect_shapes(&out_opaque.shapes, &mut flat);
        assert!(
            !flat.iter().any(|s| matches!(s, egui::Shape::Mesh(_))),
            "no backdrop mesh when BackdropTex is None"
        );
        let fills: Vec<_> = flat
            .iter()
            .filter_map(|s| match s {
                egui::Shape::Rect(r) => Some(r.fill),
                _ => None,
            })
            .collect();
        assert!(
            fills.contains(&tokens.glass),
            "opaque glass fill {:?} not in {fills:?} (shapes: {})",
            tokens.glass,
            flat.len()
        );

        let tex = TextureId::User(42);
        set_backdrop(&ctx, BackdropTex(Some(tex)));
        let mut out_blur = ctx.run_ui(raw, |ui| {
            GlassPanel::new("test")
                .rect(Rect::from_min_size(
                    Pos2::new(20.0, 20.0),
                    egui::vec2(200.0, 200.0),
                ))
                .show(ui.ctx(), |ui| {
                    ui.label("hello");
                });
        });
        out_blur.textures_delta.clear();
        flat.clear();
        collect_shapes(&out_blur.shapes, &mut flat);
        assert!(
            flat.iter().any(|s| match s {
                egui::Shape::Mesh(m) => m.texture_id == tex,
                _ => false,
            }),
            "backdrop mesh samples the registered blur texture"
        );
        assert!(
            flat.iter().any(|s| match s {
                egui::Shape::Rect(r) => r.fill == tokens.glass_blur,
                _ => false,
            }),
            "lighter glass_blur tint over blurred backdrop"
        );
    }
}
