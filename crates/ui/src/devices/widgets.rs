//! The building blocks of the device panels in the design's look (P8.4.2): the on/off
//! card, a label row with a mono value, sliders over `f64` values and action buttons.

use crate::ds::text;
use crate::ds::widgets::{Button, ButtonKind, ButtonSize, Slider, SliderStyle, Switch};

/// A number with the locale's thousands separator ("2.700" in German, "2,700" in English).
pub fn grouped(lang: &str, v: f64) -> String {
    let n = v.round() as i64;
    let digits = n.unsigned_abs().to_string();
    let sep = if lang == "de" { '.' } else { ',' };
    let mut out = String::with_capacity(digits.len() + 4);
    if n < 0 {
        out.push('-');
    }
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

/// The mockup's on/off card: the action as title, a hint, and a switch. Returns `true`
/// when the user flipped it.
pub fn toggle_card(ui: &mut egui::Ui, title: &str, hint: Option<&str>, on: bool) -> bool {
    let t = crate::ds::tokens(ui.ctx());
    let mut flipped = false;
    egui::Frame::new()
        .fill(t.card)
        .stroke(egui::Stroke::new(1.0, t.line))
        .corner_radius(t.radius.section)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(text::title(title, &t));
                    if let Some(h) = hint {
                        ui.label(text::small(h, &t).color(t.dim));
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut v = on;
                    if Switch::new(&mut v).show(ui).changed() {
                        flipped = true;
                    }
                });
            });
        });
    flipped
}

/// A label on the left and a mono value on the right.
pub fn label_value(ui: &mut egui::Ui, label: &str, value: Option<&str>) {
    let t = crate::ds::tokens(ui.ctx());
    ui.horizontal(|ui| {
        ui.label(text::body(label, &t).color(t.dim));
        if let Some(v) = value {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(text::mono(v, &t));
            });
        }
    });
}

/// A design slider over an `f64` (the device kinds keep `f64` values).
pub fn slider(
    ui: &mut egui::Ui,
    v: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    style: SliderStyle<'_>,
) -> egui::Response {
    let mut f = *v as f32;
    let r = Slider::new(&mut f, *range.start() as f32..=*range.end() as f32)
        .style(style)
        .show(ui);
    if r.changed() {
        *v = f64::from(f);
    }
    r
}

/// A secondary action button of the panels (touch-sized on touch density).
pub fn action(ui: &mut egui::Ui, label: &str) -> egui::Response {
    Button::new(label)
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::M)
        .min_width(88.0)
        .show(ui)
}

/// The space between the panel's control groups.
pub fn gap(ui: &mut egui::Ui) {
    let t = crate::ds::tokens(ui.ctx());
    ui.add_space(t.space[3]);
}
