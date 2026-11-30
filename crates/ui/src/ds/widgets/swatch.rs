//! A row of colour swatches; the chosen one gets a ring.

use egui::{Color32, Response, Sense, Stroke, Ui, vec2};

use super::fade;

pub struct SwatchRow<'a> {
    value: &'a mut Option<Color32>,
    colors: &'a [Color32],
}

impl<'a> SwatchRow<'a> {
    pub fn new(value: &'a mut Option<Color32>, colors: &'a [Color32]) -> Self {
        Self { value, colors }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let enabled = ui.is_enabled();
        let side = t.touch(28.0);
        let gap = 8.0;
        let n = self.colors.len() as f32;
        let (rect, mut resp) = ui.allocate_exact_size(
            vec2(n * side + (n - 1.0).max(0.0) * gap, side),
            Sense::hover(),
        );
        for (i, &c) in self.colors.iter().enumerate() {
            let r = egui::Rect::from_min_size(
                rect.min + vec2(i as f32 * (side + gap), 0.0),
                vec2(side, side),
            );
            let hit = ui.interact(r, resp.id.with(i), Sense::click());
            if hit.clicked() && *self.value != Some(c) {
                *self.value = Some(c);
                resp.mark_changed();
            }
            let p = ui.painter();
            p.circle_filled(r.center(), side * 0.5 - 3.0, fade(c, enabled));
            if *self.value == Some(c) {
                p.circle_stroke(r.center(), side * 0.5 - 1.0, Stroke::new(2.0, t.text));
            } else if hit.hovered() {
                p.circle_stroke(r.center(), side * 0.5 - 1.0, Stroke::new(1.0, t.line2));
            }
        }
        resp
    }
}
