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

    /// The mockup's tile (preview 6): an icon in a small outlined box beside the label,
    /// the big value, then the sub line with the sparkline at its right end.
    fn body(&self, ui: &mut Ui, t: &crate::ds::Tokens) {
        ui.spacing_mut().item_spacing.y = 12.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 9.0;
            let (rect, _) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
            let border = self.status.map_or(t.line2, |c| t.pill(c).stroke);
            ui.painter().rect_stroke(
                rect,
                t.radius.button,
                Stroke::new(1.0, border),
                egui::StrokeKind::Inside,
            );
            icon::paint(
                ui.painter(),
                self.icon,
                egui::Rect::from_center_size(rect.center(), egui::vec2(12.0, 12.0)),
                self.status.unwrap_or(t.dim),
                1.5,
            );
            ui.label(text::small(self.label, t));
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let shown = counted(
                ui.ctx(),
                ui.scope_id().with(("kpi-count", self.label)),
                self.value,
            );
            ui.label(
                egui::RichText::new(shown.as_deref().unwrap_or(self.value))
                    .font(font(Weight::SemiBold, t.size.display_s))
                    .extra_letter_spacing(-0.02 * t.size.display_s)
                    .color(self.status.unwrap_or(t.text)),
            );
            ui.label(text::small(self.unit, t));
        });
        if self.sub.is_none() && self.spark.is_none() {
            return;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 9.0;
            let spark_w = if self.spark.is_some() { 60.0 } else { 0.0 };
            let sub_w = (ui.available_width() - spark_w - 9.0).max(0.0);
            if let Some(s) = self.sub {
                ui.allocate_ui_with_layout(
                    egui::vec2(sub_w, 17.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(sub_w);
                        ui.add(egui::Label::new(text::small(s, t).color(t.faint)).truncate());
                    },
                );
            } else {
                ui.add_space(sub_w);
            }
            if let Some(v) = self.spark {
                Sparkline::new(v)
                    .color(self.status.unwrap_or(t.dim))
                    .size(spark_w, 17.0)
                    .show(ui);
            }
        });
    }
}

/// A number as shown (`"21.5"`, `"1,2"`, `"-3"`): its value, decimals and decimal mark.
fn parse_shown(s: &str) -> Option<(f32, usize, char)> {
    let mark = if s.contains(',') { ',' } else { '.' };
    let decimals = s.split_once(mark).map_or(0, |(_, d)| d.len());
    let v: f32 = s.replace(',', ".").parse().ok()?;
    v.is_finite().then_some((v, decimals, mark))
}

/// `value` counted up from 0 while the tile first shows (P8.8.3); text that is not a plain
/// number stays as it is.
fn counted(ctx: &egui::Context, id: egui::Id, value: &str) -> Option<String> {
    let (v, decimals, mark) = parse_shown(value)?;
    let now = crate::ds::motion::count_up(ctx, id, v);
    if now == v {
        return None;
    }
    let s = format!("{now:.decimals$}");
    Some(if mark == ',' { s.replace('.', ",") } else { s })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shown_numbers_keep_their_format() {
        assert_eq!(parse_shown("21.5"), Some((21.5, 1, '.')));
        assert_eq!(parse_shown("1,25"), Some((1.25, 2, ',')));
        assert_eq!(parse_shown("-3"), Some((-3.0, 0, '.')));
        assert_eq!(parse_shown("–"), None);
        assert_eq!(parse_shown("on"), None);
    }

    #[test]
    fn count_up_formats_like_the_value() {
        let ctx = egui::Context::default();
        let mut t = crate::ds::Tokens::fallback();
        t.motion = crate::ds::MotionMode::Subtle;
        crate::ds::apply(&ctx, &t, egui::Visuals::dark());
        let mut seen = Vec::new();
        for i in 0..30 {
            let input = egui::RawInput {
                time: Some(f64::from(i) / 60.0),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                seen.push(counted(ui.ctx(), egui::Id::unique("k"), "21,5"));
            });
            out.textures_delta.clear();
        }
        assert_eq!(seen[0].as_deref(), Some("0,0"));
        let mid = seen[8].clone().unwrap();
        assert!(mid.contains(',') && mid != "21,5", "{mid}");
        assert_eq!(seen[29], None, "settled: the value itself");
    }
}
