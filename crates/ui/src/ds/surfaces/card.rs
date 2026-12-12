//! Cards (design system v2 §4): a solid `panel` with a hairline border and radius 12, an
//! optional header (title, description, trailing action) and an optional footer (top
//! border, `card` fill, right-aligned actions); sections (a titled card whose rows are
//! separated by hairlines) and the key/value info grid.

use egui::{Stroke, Ui};

use crate::ds::text;

/// A card around its content, optionally with a header and a footer.
#[derive(Default)]
pub struct Card<'a> {
    large: bool,
    title: Option<&'a str>,
    description: Option<&'a str>,
}

impl<'a> Card<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    /// More padding (dashboard and settings cards).
    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }

    /// A title in the card's header.
    pub fn title(mut self, title: &'a str) -> Self {
        self.title = Some(title);
        self
    }

    /// A secondary line under the title.
    pub fn description(mut self, description: &'a str) -> Self {
        self.description = Some(description);
        self
    }

    fn pad(&self, t: &crate::ds::Tokens) -> f32 {
        if self.large { t.space[4] } else { t.space[3] }
    }

    pub fn show<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
        self.show_parts(ui, |_| {}, add, None::<fn(&mut Ui)>)
    }

    /// A card with a trailing header action (a button or menu right of the title).
    pub fn show_with_action<R>(
        self,
        ui: &mut Ui,
        action: impl FnOnce(&mut Ui),
        add: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        self.show_parts(ui, action, add, None::<fn(&mut Ui)>)
    }

    /// A card with a footer strip (hint on the left, actions on the right).
    pub fn show_with_footer<R>(
        self,
        ui: &mut Ui,
        add: impl FnOnce(&mut Ui) -> R,
        footer: impl FnOnce(&mut Ui),
    ) -> R {
        self.show_parts(ui, |_| {}, add, Some(footer))
    }

    fn show_parts<R>(
        self,
        ui: &mut Ui,
        action: impl FnOnce(&mut Ui),
        add: impl FnOnce(&mut Ui) -> R,
        footer: Option<impl FnOnce(&mut Ui)>,
    ) -> R {
        let t = crate::ds::tokens(ui.ctx());
        let pad = self.pad(&t);
        let r = t.radius.section;
        egui::Frame::new()
            .fill(t.panel)
            .stroke(Stroke::new(1.0, t.line))
            .corner_radius(r)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = t.space[2];
                let inner = egui::Frame::new().inner_margin(pad).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    if self.title.is_some() || self.description.is_some() {
                        ui.horizontal_top(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = t.space[0];
                                if let Some(title) = self.title {
                                    ui.label(text::title(title, &t));
                                }
                                if let Some(d) = self.description {
                                    text::wrapped_small(ui, d, &t);
                                }
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), action);
                        });
                        ui.add_space(t.space[1]);
                    }
                    add(ui)
                });
                if let Some(footer) = footer {
                    let full = ui.min_rect();
                    let (sep, _) =
                        ui.allocate_exact_size(egui::vec2(full.width(), 1.0), egui::Sense::hover());
                    ui.painter()
                        .hline(full.x_range(), sep.center().y, Stroke::new(1.0, t.line));
                    egui::Frame::new()
                        .fill(t.card)
                        .corner_radius(egui::CornerRadius {
                            nw: 0,
                            ne: 0,
                            sw: r as u8,
                            se: r as u8,
                        })
                        .inner_margin(egui::Margin::symmetric(pad as i8, t.space[2] as i8))
                        .show(ui, |ui| {
                            ui.set_min_width(full.width() - 2.0 * pad);
                            ui.horizontal(|ui| {
                                ui.set_min_height(t.control.m);
                                footer(ui);
                            });
                        });
                }
                inner.inner
            })
            .inner
    }
}

/// A titled card whose rows are separated by hairlines (call [`Section::separator`]
/// between rows).
pub struct Section<'a> {
    eyebrow: &'a str,
    description: Option<&'a str>,
}

impl<'a> Section<'a> {
    pub fn new(title: &'a str) -> Self {
        Self {
            eyebrow: title,
            description: None,
        }
    }

    /// A secondary line under the title.
    pub fn description(mut self, description: &'a str) -> Self {
        self.description = Some(description);
        self
    }

    pub fn show<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
        let mut card = Card::new().large();
        if !self.eyebrow.is_empty() {
            card = card.title(self.eyebrow);
        }
        if let Some(d) = self.description {
            card = card.description(d);
        }
        card.show(ui, add)
    }

    /// The hairline between two rows.
    pub fn separator(ui: &mut Ui) {
        let t = crate::ds::tokens(ui.ctx());
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(egui::vec2(w, 1.0), egui::Sense::hover());
        ui.painter()
            .hline(r.x_range(), r.center().y, Stroke::new(1.0, t.line));
    }
}

/// Label/value pairs in columns (the settings info grid): dim eyebrow labels, values in
/// text colour (mono where they are codes or addresses).
pub struct KeyValueGrid<'a> {
    items: &'a [(&'a str, &'a str, bool)],
    columns: usize,
}

impl<'a> KeyValueGrid<'a> {
    /// `items`: (label, value, mono).
    pub fn new(items: &'a [(&'a str, &'a str, bool)]) -> Self {
        Self { items, columns: 2 }
    }

    pub fn columns(mut self, n: usize) -> Self {
        self.columns = n.max(1);
        self
    }

    pub fn show(self, ui: &mut Ui) {
        let t = crate::ds::tokens(ui.ctx());
        let (n, _) = crate::ds::layout::columns(ui.available_width(), 160.0, t.space[3]);
        let n = n.min(self.columns);
        let w = (ui.available_width() - t.space[3] * (n as f32 - 1.0)) / n as f32;
        for row in self.items.chunks(n) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = t.space[3];
                for &(label, value, mono) in row {
                    ui.allocate_ui(egui::vec2(w, 0.0), |ui| {
                        ui.set_width(w);
                        ui.vertical(|ui| {
                            ui.label(text::eyebrow(label, &t));
                            let v = if mono {
                                text::mono(value, &t)
                            } else {
                                text::body(value, &t)
                            };
                            ui.label(v);
                        });
                    });
                }
            });
            ui.add_space(t.space[2]);
        }
    }
}
