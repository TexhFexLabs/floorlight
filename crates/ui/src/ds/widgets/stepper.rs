//! A number with − and + buttons (setpoints, thresholds).

use std::ops::RangeInclusive;

use egui::{Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::{fade, galley};
use crate::ds::icon::{self, Icon};
use crate::ds::text::{Weight, font};

pub struct Stepper<'a> {
    value: &'a mut f32,
    step: f32,
    range: RangeInclusive<f32>,
    fmt: &'a dyn Fn(f32) -> String,
}

impl<'a> Stepper<'a> {
    pub fn new(
        value: &'a mut f32,
        step: f32,
        range: RangeInclusive<f32>,
        fmt: &'a dyn Fn(f32) -> String,
    ) -> Self {
        Self {
            value,
            step,
            range,
            fmt,
        }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let enabled = ui.is_enabled();
        let h = t.touch(34.0);
        let bw = t.touch(36.0);
        let text = (self.fmt)(*self.value);
        let g = galley(ui, &text, font(Weight::Mono, t.size.body), t.text);
        let mid = g.size().x.max(48.0) + 16.0;
        let (rect, mut resp) = ui.allocate_exact_size(vec2(bw * 2.0 + mid, h), Sense::hover());
        let minus = egui::Rect::from_min_size(rect.min, vec2(bw, h));
        let plus = egui::Rect::from_min_size(pos2(rect.max.x - bw, rect.min.y), vec2(bw, h));
        let (lo, hi) = (*self.range.start(), *self.range.end());
        for (r, dir, icon_kind, salt) in [
            (minus, -1.0, Icon::Minus, "m"),
            (plus, 1.0, Icon::Plus, "p"),
        ] {
            let b = ui.interact(r, resp.id.with(salt), Sense::click());
            let at_end = if dir < 0.0 {
                *self.value <= lo
            } else {
                *self.value >= hi
            };
            if b.clicked() && !at_end {
                *self.value = (*self.value + dir * self.step).clamp(lo, hi);
                resp.mark_changed();
            }
            let p = ui.painter();
            let fill = if b.hovered() {
                crate::ds::color::mix_oklab(t.card, t.text, 0.06)
            } else {
                t.card
            };
            let rr = t.radius.input as u8;
            let corners = if dir < 0.0 {
                egui::CornerRadius {
                    nw: rr,
                    sw: rr,
                    ne: 0,
                    se: 0,
                }
            } else {
                egui::CornerRadius {
                    nw: 0,
                    sw: 0,
                    ne: rr,
                    se: rr,
                }
            };
            p.rect_filled(r, corners, fade(fill, enabled));
            let ir = egui::Rect::from_center_size(r.center(), vec2(16.0, 16.0));
            icon::paint(
                p,
                icon_kind,
                ir,
                fade(if at_end { t.faint } else { t.text }, enabled),
                1.8,
            );
        }
        let p = ui.painter();
        let text = (self.fmt)(*self.value);
        let g = galley(ui, &text, font(Weight::Mono, t.size.body), t.text);
        p.galley(
            pos2(
                rect.center().x - g.size().x / 2.0,
                rect.center().y - g.size().y / 2.0,
            ),
            g,
            fade(t.text, enabled),
        );
        p.rect_stroke(
            rect,
            t.radius.input,
            Stroke::new(1.0, t.line2),
            StrokeKind::Inside,
        );
        resp
    }
}
