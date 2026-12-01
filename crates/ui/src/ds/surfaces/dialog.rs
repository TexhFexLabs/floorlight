//! A dialog (design spec §5.6, §5.8): a glass card with a title, sized to its content.
//! Modal dialogs sit centred over a scrim that takes the pointer; tool dialogs (floors,
//! triggers, the wall view) float at an anchor and leave the stage usable.

use egui::{Align2, InnerResponse, Rect, Sense, Ui, Vec2};

use super::glass::glass_shapes;
use crate::ds::icon::Icon;
use crate::ds::text;
use crate::ds::widgets::IconButton;

pub struct Dialog<'a> {
    id: egui::Id,
    title: &'a str,
    width: f32,
    modal: bool,
    anchor: (Align2, Vec2),
    open: Option<&'a mut bool>,
}

impl<'a> Dialog<'a> {
    pub fn new(id: impl std::hash::Hash + std::fmt::Debug, title: &'a str) -> Self {
        Self {
            id: egui::Id::unique("ds-dialog").with(id),
            title,
            width: 340.0,
            modal: true,
            anchor: (Align2::CENTER_CENTER, Vec2::ZERO),
            open: None,
        }
    }

    /// The content width (logical px, without the padding).
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }

    /// A tool dialog: no scrim, placed at `align` + `offset` of the screen.
    pub fn floating(mut self, align: Align2, offset: Vec2) -> Self {
        self.modal = false;
        self.anchor = (align, offset);
        self
    }

    /// A close button (X) in the title row; a click sets `open` to false.
    pub fn open(mut self, open: &'a mut bool) -> Self {
        self.open = Some(open);
        self
    }

    /// The area id (tests read its rect from egui's memory).
    pub fn area_id(&self) -> egui::Id {
        self.id
    }

    pub fn show<R>(self, ctx: &egui::Context, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let t = crate::ds::tokens(ctx);
        let screen = ctx.content_rect();
        if self.modal {
            egui::Area::new(self.id.with("scrim"))
                .order(egui::Order::Foreground)
                .fixed_pos(screen.min)
                .fade_in(false)
                .show(ctx, |ui| {
                    let (r, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
                    ui.painter()
                        .rect_filled(r, 0.0, crate::ds::color::alpha(t.bg, 0.55));
                });
        }
        let pad = t.space[4];
        // never wider than the screen (phones, the kiosk)
        let width = self
            .width
            .min(screen.width() - 2.0 * (pad + 12.0))
            .max(120.0);
        let (align, offset) = self.anchor;
        let modal = self.modal;
        egui::Area::new(self.id)
            .order(egui::Order::Foreground)
            .anchor(align, offset)
            .fade_in(false)
            .show(ctx, |ui| {
                let glass = ui.painter().add(egui::Shape::Noop);
                let inner = egui::Frame::new().inner_margin(pad).show(ui, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = t.space[2];
                    let open = self.open;
                    if !self.title.is_empty() || open.is_some() {
                        ui.horizontal(|ui| {
                            ui.label(text::title(self.title, &t));
                            if let Some(open) = open {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if IconButton::new(Icon::X).show(ui).clicked() {
                                            *open = false;
                                        }
                                    },
                                );
                            }
                        });
                        ui.add_space(t.space[0]);
                    }
                    add(ui)
                });
                let rect: Rect = inner.response.rect;
                // modal: an opaque panel card (glass over the scrim looked muddy,
                // preview 4); floating: glass
                let shapes = if modal {
                    let shadow = egui::Shadow {
                        offset: [0, 30],
                        blur: 80,
                        spread: 0,
                        color: t.shade,
                    };
                    vec![
                        shadow.as_shape(rect, t.radius.panel).into(),
                        egui::Shape::rect_filled(rect, t.radius.panel, t.panel),
                        egui::Shape::rect_stroke(
                            rect,
                            t.radius.panel,
                            egui::Stroke::new(1.0, t.line2),
                            egui::StrokeKind::Inside,
                        ),
                    ]
                } else {
                    glass_shapes(ui.ctx(), rect, t.radius.panel, true)
                };
                ui.painter().set(glass, egui::Shape::Vec(shapes));
                inner.inner
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fills of rect shapes painted by `show`.
    fn fills(modal: bool) -> Vec<egui::Color32> {
        let ctx = egui::Context::default();
        let raw = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            ..Default::default()
        };
        let frame = |ctx: &egui::Context| {
            let mut out = ctx.run_ui(raw(), |ui| {
                let mut d = Dialog::new("t", "Title");
                if !modal {
                    d = d.floating(Align2::LEFT_TOP, Vec2::ZERO);
                }
                d.show(ui.ctx(), |ui| ui.label("x"));
            });
            out.textures_delta.clear();
            out
        };
        // a new area is measured in its first frame and painted from the second
        frame(&ctx);
        let out = frame(&ctx);
        fn walk(s: &egui::Shape, v: &mut Vec<egui::Color32>) {
            match s {
                egui::Shape::Rect(r) => v.push(r.fill),
                egui::Shape::Vec(x) => x.iter().for_each(|s| walk(s, v)),
                _ => {}
            }
        }
        let mut v = Vec::new();
        out.shapes.iter().for_each(|c| walk(&c.shape, &mut v));
        v
    }

    /// Preview 4: modal dialogs are an opaque panel card, floating ones glass.
    #[test]
    fn modal_dialogs_are_opaque_floating_ones_glass() {
        let t = crate::ds::Tokens::fallback();
        let modal = fills(true);
        assert!(modal.contains(&t.panel), "{modal:?}");
        assert!(!modal.contains(&t.glass), "{modal:?}");
        let floating = fills(false);
        assert!(floating.contains(&t.glass), "{floating:?}");
    }
}
