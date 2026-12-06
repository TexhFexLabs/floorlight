//! Cards (card fill, hairline, radius 14), sections (eyebrow title over hairline-separated
//! rows) and the key/value info grid.

use egui::{Stroke, Ui};

use crate::ds::text;

/// A card around its content.
#[derive(Default)]
pub struct Card {
    large: bool,
}

impl Card {
    pub fn new() -> Self {
        Self::default()
    }

    /// Radius 18 and more padding (dashboard cards).
    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }

    pub fn show<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
        let t = crate::ds::tokens(ui.ctx());
        let (r, pad) = if self.large {
            (t.radius.large, t.space[4])
        } else {
            (t.radius.section, t.space[3])
        };
        egui::Frame::new()
            .fill(t.card)
            .stroke(Stroke::new(1.0, t.line))
            .corner_radius(r)
            .inner_margin(pad)
            .show(ui, add)
            .inner
    }
}

/// An eyebrow title over a full-width card whose rows are separated by hairlines (call
/// [`Section::separator`] between rows).
pub struct Section<'a> {
    eyebrow: &'a str,
}

impl<'a> Section<'a> {
    pub fn new(eyebrow: &'a str) -> Self {
        Self { eyebrow }
    }

    pub fn show<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
        let t = crate::ds::tokens(ui.ctx());
        ui.label(text::eyebrow(self.eyebrow, &t));
        ui.add_space(t.space[1]);
        Card::new().show(ui, |ui| {
            // every section spans the form, however narrow its rows (1.2.1)
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = t.space[2];
            add(ui)
        })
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
