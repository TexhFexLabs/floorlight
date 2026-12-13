//! The value bubble of a drag on a lamp or blind (1.3 direct manipulation): a glass pill
//! above the finger with the value and a level bar. Drawn only while a drag runs.

use crate::I18n;
use crate::ds::text;
use crate::features::adjust::AdjustKind;

/// The bubble floats this far above the press, clear of the finger.
const LIFT_PX: f32 = 72.0;
const SIZE: egui::Vec2 = egui::vec2(132.0, 54.0);

/// The bubble's label: "Brightness" or "Position".
pub fn bubble_label(kind: AdjustKind, i18n: &I18n) -> String {
    i18n.t(match kind {
        AdjustKind::Brightness => "adjust-brightness",
        AdjustKind::CoverPosition => "adjust-position",
    })
    .into_owned()
}

/// Draws the bubble for a press at `at` (logical px) showing `value` (0–100).
pub fn value_bubble(
    ctx: &egui::Context,
    at: glam::Vec2,
    value: f32,
    kind: AdjustKind,
    i18n: &I18n,
) {
    let screen = ctx.content_rect();
    let min = egui::pos2(at.x - SIZE.x / 2.0, at.y - LIFT_PX - SIZE.y);
    let rect = egui::Rect::from_min_size(min, SIZE).translate(egui::vec2(
        (screen.min.x + 8.0 - min.x).max(0.0) - (min.x + SIZE.x - screen.max.x + 8.0).max(0.0),
        (screen.min.y + 8.0 - min.y).max(0.0),
    ));
    egui::Area::new(egui::Id::unique("adjust-bubble"))
        .fixed_pos(rect.min)
        .order(egui::Order::Tooltip)
        .interactable(false)
        .show(ctx, |ui| {
            let t = crate::ds::tokens(ui.ctx());
            crate::ds::surfaces::paint_glass(ui, rect, t.radius.panel, true);
            let inner = rect.shrink2(egui::vec2(14.0, 9.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            child.label(text::small(bubble_label(kind, i18n), &t).color(t.dim));
            child.label(text::title(format!("{} %", value.round() as i32), &t));
            // the level bar along the bottom edge
            let bar = egui::Rect::from_min_max(
                egui::pos2(inner.min.x, inner.max.y - 3.0),
                egui::pos2(inner.max.x, inner.max.y),
            );
            ui.painter().rect_filled(bar, 1.5, t.line2);
            let filled = egui::Rect::from_min_max(
                bar.min,
                egui::pos2(
                    bar.min.x + bar.width() * (value / 100.0).clamp(0.0, 1.0),
                    bar.max.y,
                ),
            );
            ui.painter().rect_filled(filled, 1.5, t.accent);
        });
}
