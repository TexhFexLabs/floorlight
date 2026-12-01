//! A KPI tile: icon and label, a big light value with its unit, a sub line and an optional
//! sparkline; tinted when the status is warn or alert.

use egui::{Color32, Stroke, Ui};

use super::Sparkline;
use crate::ds::icon::{self, Icon};
use crate::ds::text::{self, Weight, font};

pub struct KpiTile<'a> {
    label: &'a str,
    icon: Icon,
    value: &'a str,
    unit: &'a str,
    sub: Option<&'a str>,
    spark: Option<&'a [f32]>,
    status: Option<Color32>,
    min_height: f32,
    bare: bool,
}

impl<'a> KpiTile<'a> {
    pub fn new(label: &'a str, icon: Icon, value: &'a str, unit: &'a str) -> Self {
        Self {
            label,
            icon,
            value,
            unit,
            sub: None,
            spark: None,
            status: None,
            min_height: 0.0,
            bare: false,
        }
    }

    pub fn sub_line(mut self, s: &'a str) -> Self {
        self.sub = Some(s);
        self
    }

    pub fn spark(mut self, v: &'a [f32]) -> Self {
        self.spark = Some(v);
        self
    }

    /// At least this tall (a row of tiles lines up).
    pub fn min_height(mut self, h: f32) -> Self {
        self.min_height = h;
        self
    }

    /// Without its own card: a cell of a joined KPI strip (the caller draws the strip and
    /// the warn/alert tint).
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// Warn or alert colour (tints the tile); `None` for normal.
    pub fn status(mut self, c: Option<Color32>) -> Self {
        self.status = c;
        self
    }

    pub fn show(self, ui: &mut Ui) -> egui::Response {
        let t = crate::ds::tokens(ui.ctx());
        if self.bare {
            return egui::Frame::new()
                .inner_margin(t.space[4])
                .show(ui, |ui| {
                    ui.set_min_height((self.min_height - 2.0 * t.space[4]).max(0.0));
                    ui.set_width(ui.available_width());
                    ui.vertical(|ui| self.body(ui, &t));
                })
                .response;
        }
        let (fill, border) = match self.status {
            Some(c) => (
                crate::ds::color::mix_oklab(t.card, c, 0.10),
                t.pill(c).stroke,
            ),
            None => (t.card, t.line),
        };
        egui::Frame::new()
            .fill(fill)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(t.radius.section)
            .inner_margin(t.space[3])
            .show(ui, |ui| {
                ui.set_min_height((self.min_height - 2.0 * t.space[3]).max(0.0));
                ui.set_width(ui.available_width());
                // a tile stacks its rows even inside a horizontal parent
                ui.vertical(|ui| self.body(ui, &t));
            })
            .response
    }

    fn body(&self, ui: &mut Ui, t: &crate::ds::Tokens) {
        ui.horizontal(|ui| {
            icon::show(ui, self.icon, 14.0, self.status.unwrap_or(t.dim));
            ui.label(text::eyebrow(self.label, t));
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(
                egui::RichText::new(self.value)
                    .font(font(Weight::Light, 26.0))
                    .color(self.status.unwrap_or(t.text)),
            );
            ui.label(text::small(self.unit, t));
        });
        if let Some(s) = self.sub {
            ui.label(text::small(s, t));
        }
        if let Some(v) = self.spark {
            Sparkline::new(v)
                .color(self.status.unwrap_or(t.dim))
                .size(ui.available_width(), 24.0)
                .show(ui);
        }
    }
}
