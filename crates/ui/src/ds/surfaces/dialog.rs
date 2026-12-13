//! Dialogs (design system v2 §4, ADR 0061). A modal dialog sits centred over a scrim
//! that takes every pointer event below it; Esc, the close button and a click on the scrim
//! close it when it has an `open` flag. Its body scrolls when it is taller than the
//! screen, and an optional footer (top hairline, `card` fill) holds the actions on the
//! right. Tool dialogs (floors, triggers, the wall view) float at an anchor without a
//! scrim and leave the stage usable.

use egui::{Align2, InnerResponse, Rect, Sense, Ui, Vec2};

use crate::ds::icon::Icon;
use crate::ds::text;
use crate::ds::widgets::IconButton;

/// Leaves this much screen around a modal.
const SCREEN_GAP: f32 = 16.0;

pub struct Dialog<'a> {
    id: egui::Id,
    title: &'a str,
    description: Option<&'a str>,
    width: f32,
    modal: bool,
    anchor: (Align2, Vec2),
    open: Option<&'a mut bool>,
    scroll: bool,
}

impl<'a> Dialog<'a> {
    pub fn new(id: impl std::hash::Hash + std::fmt::Debug, title: &'a str) -> Self {
        Self {
            id: egui::Id::unique("ds-dialog").with(id),
            title,
            description: None,
            width: 400.0,
            modal: true,
            anchor: (Align2::CENTER_CENTER, Vec2::ZERO),
            open: None,
            scroll: true,
        }
    }

    /// The body manages its own scrolling (a list with its own scroll area): no outer one.
    pub fn no_scroll(mut self) -> Self {
        self.scroll = false;
        self
    }

    /// The content width (logical px, without the padding).
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }

    /// A secondary line under the title.
    pub fn description(mut self, d: &'a str) -> Self {
        self.description = Some(d);
        self
    }

    /// A tool dialog: no scrim, placed at `align` + `offset` of the screen.
    pub fn floating(mut self, align: Align2, offset: Vec2) -> Self {
        self.modal = false;
        self.anchor = (align, offset);
        self
    }

    /// A close button (X) in the title row; it, Esc and (modal) a click on the scrim set
    /// `open` to false.
    pub fn open(mut self, open: &'a mut bool) -> Self {
        self.open = Some(open);
        self
    }

    /// The area id (tests read its rect from egui's memory).
    pub fn area_id(&self) -> egui::Id {
        self.id
    }

    pub fn show<R>(self, ctx: &egui::Context, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        self.show_parts(ctx, add, None::<fn(&mut Ui)>)
    }

    /// A dialog with a footer strip: `footer` lays out the actions (right to left, so the
    /// first one added is the rightmost: the primary action).
    pub fn show_with_footer<R>(
        self,
        ctx: &egui::Context,
        add: impl FnOnce(&mut Ui) -> R,
        footer: impl FnOnce(&mut Ui),
    ) -> InnerResponse<R> {
        self.show_parts(ctx, add, Some(footer))
    }

    fn show_parts<R>(
        self,
        ctx: &egui::Context,
        add: impl FnOnce(&mut Ui) -> R,
        footer: Option<impl FnOnce(&mut Ui)>,
    ) -> InnerResponse<R> {
        let t = crate::ds::tokens(ctx);
        let screen = crate::ds::layout::safe_rect(ctx);
        let mut close = false;
        if self.modal {
            // the scrim covers the whole screen, the safe areas too
            let full = ctx.content_rect();
            let scrim = egui::Area::new(self.id.with("scrim"))
                .order(egui::Order::Foreground)
                .fixed_pos(full.min)
                .fade_in(false)
                .show(ctx, |ui| {
                    let (r, resp) = ui.allocate_exact_size(full.size(), Sense::click_and_drag());
                    let a = if t.dark { 0.6 } else { 0.35 };
                    ui.painter().rect_filled(
                        r,
                        0.0,
                        egui::Color32::from_black_alpha((a * 255.0) as u8),
                    ); // style-ok: the scrim is black in every theme
                    resp
                });
            close |= scrim.inner.clicked();
        }
        if self.open.is_some() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        let pad = t.space[4];
        // never wider or taller than the screen (phones, the kiosk)
        let width = self
            .width
            .min(screen.width() - 2.0 * (pad + SCREEN_GAP))
            .max(120.0);
        let max_body_h = (screen.height() - 2.0 * SCREEN_GAP - 160.0).max(120.0);
        let (align, offset) = self.anchor;
        let modal = self.modal;
        let title = self.title;
        let description = self.description;
        let open = self.open;
        let show_x = open.is_some();
        let scroll = self.scroll;
        let r = egui::Area::new(self.id)
            .order(egui::Order::Foreground)
            .anchor(align, offset)
            .fade_in(false)
            .show(ctx, |ui| {
                let bg = ui.painter().add(egui::Shape::Noop);
                let mut x_clicked = false;
                let inner = ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let body = egui::Frame::new().inner_margin(pad).show(ui, |ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing.y = t.space[2];
                        if !title.is_empty() || show_x {
                            ui.horizontal(|ui| {
                                ui.label(text::title(title, &t));
                                if show_x {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            x_clicked = IconButton::new(Icon::X).show(ui).clicked();
                                        },
                                    );
                                }
                            });
                        }
                        if let Some(d) = description {
                            text::wrapped_small(ui, d, &t);
                        }
                        if !title.is_empty() || description.is_some() {
                            ui.add_space(t.space[1]);
                        }
                        if scroll {
                            egui::ScrollArea::vertical()
                                .max_height(max_body_h)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = t.space[2];
                                    add(ui)
                                })
                                .inner
                        } else {
                            add(ui)
                        }
                    });
                    if let Some(footer) = footer {
                        let w = body.response.rect.width();
                        let r8 = t.radius.panel as u8;
                        let top = ui.cursor().min.y;
                        ui.painter().hline(
                            body.response.rect.x_range(),
                            top,
                            egui::Stroke::new(1.0, t.line),
                        );
                        egui::Frame::new()
                            .fill(t.card)
                            .corner_radius(egui::CornerRadius {
                                nw: 0,
                                ne: 0,
                                sw: r8,
                                se: r8,
                            })
                            .inner_margin(egui::Margin::symmetric(pad as i8, t.space[3] as i8))
                            .show(ui, |ui| {
                                ui.set_width(w - 2.0 * pad);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = t.space[1];
                                        footer(ui);
                                    },
                                );
                            });
                    }
                    body.inner
                });
                let rect: Rect = inner.response.rect;
                let radius = t.radius.panel;
                let mut shapes = Vec::with_capacity(5);
                if modal {
                    shapes.push(
                        egui::Shadow {
                            offset: [0, 16],
                            blur: 48,
                            spread: 0,
                            color: t.shade,
                        }
                        .as_shape(rect, radius)
                        .into(),
                    );
                } else {
                    shapes.push(
                        egui::Shadow {
                            offset: [0, 8],
                            blur: 30,
                            spread: 0,
                            color: t.shade,
                        }
                        .as_shape(rect, radius)
                        .into(),
                    );
                }
                shapes.push(egui::Shape::rect_filled(rect, radius, t.panel));
                ui.painter().set(bg, egui::Shape::Vec(shapes));
                // the footer's fill keeps the rounded bottom corners
                ui.painter().rect_stroke(
                    rect,
                    radius,
                    egui::Stroke::new(1.0, t.line2),
                    egui::StrokeKind::Inside,
                );
                (inner.inner, x_clicked)
            });
        // the dialog above its scrim, also after a tap on the scrim raised the scrim's
        // area (egui moves a clicked area to the top; phase 11 review C1)
        ctx.move_to_top(r.response.layer_id);
        crate::ds::layers::mark(ctx);
        let (inner, x_clicked) = r.inner;
        if (close || x_clicked)
            && let Some(o) = open
        {
            *o = false;
        }
        InnerResponse::new(inner, r.response)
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

    /// Design system v2 (ADR 0060): modal and floating dialogs are both solid panels.
    #[test]
    fn dialogs_are_solid_panels() {
        let t = crate::ds::Tokens::fallback();
        assert!(fills(true).contains(&t.panel), "modal");
        assert!(fills(false).contains(&t.panel), "floating");
    }
}
