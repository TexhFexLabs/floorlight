//! An on/off switch: 44 × 24, accent when on, the knob slides (150 ms).

use egui::{Response, Sense, Ui, pos2, vec2};

use super::{fade, focus_ring};
use crate::ds::color::mix_oklab;
use crate::ds::motion::{Anim, anim_bool};

pub struct Switch<'a> {
    on: &'a mut bool,
}

impl<'a> Switch<'a> {
    pub fn new(on: &'a mut bool) -> Self {
        Self { on }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let enabled = ui.is_enabled();
        let hit = vec2(44.0, t.touch(24.0));
        let (rect, mut resp) = ui.allocate_exact_size(hit, Sense::click());
        if resp.clicked() {
            *self.on = !*self.on;
            resp.mark_changed();
        }
        let on = *self.on;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, on, ""));
        if ui.is_rect_visible(rect) {
            let k = anim_bool(ui.ctx(), resp.id.with("knob"), on, Anim::Std);
            let track = egui::Rect::from_center_size(rect.center(), vec2(44.0, 24.0));
            let bg = mix_oklab(t.line2, t.accent, k);
            let knob = mix_oklab(t.dim, t.on_accent, k);
            let p = ui.painter();
            p.rect_filled(track, 12.0, fade(bg, enabled));
            let x = track.min.x + 12.0 + 20.0 * k;
            p.circle_filled(pos2(x, track.center().y), 10.0, fade(knob, enabled));
            focus_ring(ui, &resp, track, 12.0, &t);
        }
        resp
    }
}
