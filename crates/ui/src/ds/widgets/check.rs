//! A checkbox with its label: 18 px box, accent with a check mark when on.

use egui::{Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::{fade, focus_ring, galley};
use crate::ds::text::{Weight, font};

pub struct Checkbox<'a> {
    on: &'a mut bool,
    label: &'a str,
}

impl<'a> Checkbox<'a> {
    pub fn new(on: &'a mut bool, label: &'a str) -> Self {
        Self { on, label }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let enabled = ui.is_enabled();
        let g = galley(ui, self.label, font(Weight::Regular, t.size.body), t.text);
        let h = t.touch(22.0).max(g.size().y);
        let w = 18.0
            + if self.label.is_empty() {
                0.0
            } else {
                10.0 + g.size().x
            };
        let (rect, mut resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
        if resp.clicked() {
            *self.on = !*self.on;
            resp.mark_changed();
        }
        let on = *self.on;
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, on, self.label)
        });
        if ui.is_rect_visible(rect) {
            let b = egui::Rect::from_min_size(
                pos2(rect.min.x, rect.center().y - 9.0),
                vec2(18.0, 18.0),
            );
            let p = ui.painter();
            if on {
                p.rect_filled(b, 5.0, fade(t.accent, enabled));
                let pts = [
                    pos2(b.min.x + 4.5, b.center().y),
                    pos2(b.min.x + 7.5, b.max.y - 5.0),
                    pos2(b.max.x - 4.0, b.min.y + 5.0),
                ];
                p.add(egui::Shape::line(
                    pts.to_vec(),
                    Stroke::new(2.0, fade(t.on_accent, enabled)),
                ));
            } else {
                let border = if resp.hovered() { t.dim } else { t.line2 };
                p.rect_stroke(
                    b,
                    5.0,
                    Stroke::new(1.5, fade(border, enabled)),
                    StrokeKind::Inside,
                );
            }
            if !self.label.is_empty() {
                p.galley(
                    pos2(b.max.x + 10.0, rect.center().y - g.size().y / 2.0),
                    g,
                    fade(t.text, enabled),
                );
            }
            focus_ring(ui, &resp, b, 5.0, &t);
        }
        resp
    }
}
