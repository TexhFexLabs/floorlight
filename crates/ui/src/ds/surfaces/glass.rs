//! Floating surfaces (design system v2, ADR 0060): a solid `panel` with a `line2` border
//! and a soft shadow over the 3D stage. The backdrop blur of ADR 0042 is no longer drawn:
//! v2 has no glass (cleaner, and the blur passes cost too much on phones). The backdrop
//! API stays so hosts keep compiling; with no glass recorded the renderer skips the blur.

use egui::{Rect, Stroke, StrokeKind, TextureId, Ui};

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

/// The rects (points) under which the renderer should blur the backdrop: always empty in
/// design system v2 (no glass, ADR 0060), so the blur passes never run.
pub fn glass_rects(_ctx: &egui::Context, out: &mut Vec<Rect>) {
    out.clear();
}

/// Paints a floating surface into `rect` (the old glass): solid panel, border and, with
/// `shadow`, the drop shadow.
pub fn paint_glass(ui: &Ui, rect: Rect, radius: f32, shadow: bool) {
    ui.painter().add(egui::Shape::Vec(glass_shapes(
        ui.ctx(),
        rect,
        radius,
        shadow,
    )));
}

/// A solid floating surface (fill, border, small shadow) for buttons and bars over the
/// 3D stage.
pub fn paint_floating(p: &egui::Painter, rect: Rect, radius: f32, t: &crate::ds::Tokens) {
    p.add(floating_shapes(rect, radius, t, false));
}

fn floating_shapes(rect: Rect, radius: f32, t: &crate::ds::Tokens, big: bool) -> egui::Shape {
    let s = if big {
        egui::Shadow {
            offset: [0, 8],
            blur: 30,
            spread: 0,
            color: t.shade,
        }
    } else {
        egui::Shadow {
            offset: [0, 2],
            blur: 8,
            spread: 0,
            color: crate::ds::color::alpha(t.shade, 0.6),
        }
    };
    egui::Shape::Vec(vec![
        s.as_shape(rect, radius).into(),
        egui::Shape::rect_filled(rect, radius, t.panel),
        egui::Shape::rect_stroke(rect, radius, Stroke::new(1.0, t.line2), StrokeKind::Inside),
    ])
}

/// The shapes of [`paint_glass`], for a painter slot reserved before the content.
pub fn glass_shapes(
    ctx: &egui::Context,
    rect: Rect,
    radius: f32,
    shadow: bool,
) -> Vec<egui::Shape> {
    let t = crate::ds::tokens(ctx);
    let _ = backdrop(ctx);
    let mut v = Vec::with_capacity(3);
    if shadow {
        let s = egui::Shadow {
            offset: [0, 8],
            blur: 30,
            spread: 0,
            color: t.shade,
        };
        v.push(s.as_shape(rect, radius).into());
    }
    v.push(egui::Shape::rect_filled(rect, radius, t.panel));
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
        let glass = vec![floating_shapes(rect, t.radius.panel, &t, true)];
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

    /// Design system v2 (ADR 0060): nothing is reported for the blur, even with a
    /// backdrop texture, so the renderer never runs the blur passes.
    #[test]
    fn no_rects_are_reported_for_the_blur() {
        let ctx = egui::Context::default();
        crate::ds::apply(&ctx, &crate::ds::Tokens::fallback(), egui::Visuals::dark());
        set_backdrop(&ctx, BackdropTex(Some(TextureId::User(1))));
        let a = Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(100.0, 50.0));
        let mut o = ctx.run_ui(egui::RawInput::default(), |ui| {
            paint_glass(ui, a, 8.0, false)
        });
        o.textures_delta.clear();
        let mut got = vec![a];
        glass_rects(&ctx, &mut got);
        assert!(got.is_empty());
    }

    /// Floating panels are a solid `panel` with no textured backdrop mesh.
    #[test]
    fn floating_panels_are_solid() {
        let ctx = egui::Context::default();
        let tokens = crate::ds::Tokens::fallback();
        crate::ds::apply(&ctx, &tokens, egui::Visuals::dark());
        set_backdrop(&ctx, BackdropTex(Some(TextureId::User(42))));
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            ..Default::default()
        };
        let mut last = None;
        for _ in 0..2 {
            let mut o = ctx.run_ui(raw.clone(), |ui| {
                GlassPanel::new("test")
                    .rect(Rect::from_min_size(
                        egui::pos2(20.0, 20.0),
                        egui::vec2(200.0, 200.0),
                    ))
                    .show(ui.ctx(), |ui| {
                        ui.label("hello");
                    });
            });
            o.textures_delta.clear();
            last = Some(o);
        }
        let out = last.expect("two passes ran");
        let mut flat = Vec::new();
        collect_shapes(&out.shapes, &mut flat);
        assert!(!flat.iter().any(
            |s| matches!(s, egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default())
        ));
        assert!(
            flat.iter()
                .any(|s| matches!(s, egui::Shape::Rect(r) if r.fill == tokens.panel))
        );
    }
}
