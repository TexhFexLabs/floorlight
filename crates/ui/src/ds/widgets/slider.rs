//! Sliders: thin (accent fill), a thick brightness bar, or a gradient track with a ring knob
//! (colour temperature). Dragging consumes the pointer, so the 3D view under it does not
//! orbit (P5.F.4 guarantee).

use std::ops::RangeInclusive;

use egui::{Color32, Mesh, Pos2, Rect, Response, Sense, Stroke, Ui, pos2, vec2};

use super::{fade, focus_ring, galley};
use crate::ds::text::{Weight, font};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SliderStyle<'a> {
    /// A 4 px track with an accent fill and a round knob.
    Thin,
    /// A 28 px bar filled with the accent up to the value (brightness).
    BrightnessBar,
    /// A 10 px track in these colours (left to right) with a ring knob.
    Gradient(&'a [Color32]),
}

pub struct Slider<'a> {
    value: &'a mut f32,
    range: RangeInclusive<f32>,
    style: SliderStyle<'a>,
    suffix: Option<&'a str>,
    decimals: usize,
    width: Option<f32>,
}

impl<'a> Slider<'a> {
    pub fn new(value: &'a mut f32, range: RangeInclusive<f32>) -> Self {
        Self {
            value,
            range,
            style: SliderStyle::Thin,
            suffix: None,
            decimals: 0,
            width: None,
        }
    }

    pub fn style(mut self, style: SliderStyle<'a>) -> Self {
        self.style = style;
        self
    }

    /// Shows the value right of the track with this unit.
    pub fn suffix(mut self, suffix: &'a str) -> Self {
        self.suffix = Some(suffix);
        self
    }

    pub fn decimals(mut self, d: usize) -> Self {
        self.decimals = d;
        self
    }

    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let enabled = ui.is_enabled();
        let (lo, hi) = (*self.range.start(), *self.range.end());
        let label = self
            .suffix
            .map(|s| format!("{:.*}{s}", self.decimals, *self.value));
        let lg = label
            .as_ref()
            .map(|l| galley(ui, l, font(Weight::Mono, t.size.small), t.dim));
        let label_w = lg.as_ref().map_or(0.0, |g| g.size().x.max(52.0) + 10.0);
        let w = self.width.unwrap_or_else(|| ui.available_width()).max(80.0);
        let h = t.touch(match self.style {
            SliderStyle::BrightnessBar => 28.0,
            _ => 24.0,
        });
        let (rect, mut resp) = ui.allocate_exact_size(vec2(w, h), Sense::click_and_drag());
        let track = Rect::from_min_max(rect.min, pos2(rect.max.x - label_w, rect.max.y));
        let knob_r = 8.0;
        let inner = track.shrink2(vec2(knob_r, 0.0));
        if let Some(p) = resp.interact_pointer_pos()
            && (resp.dragged() || resp.clicked() || resp.drag_started())
        {
            let f = ((p.x - inner.min.x) / inner.width()).clamp(0.0, 1.0);
            let v = lo + (hi - lo) * f;
            if (v - *self.value).abs() > f32::EPSILON {
                *self.value = v;
                resp.mark_changed();
            }
        }
        if resp.has_focus() {
            let step = (hi - lo) / 100.0;
            let d = ui.input(|i| {
                f32::from(u8::from(i.key_pressed(egui::Key::ArrowRight)))
                    - f32::from(u8::from(i.key_pressed(egui::Key::ArrowLeft)))
            });
            if d != 0.0 {
                *self.value = (*self.value + d * step).clamp(lo, hi);
                resp.mark_changed();
            }
        }
        let f = if hi > lo {
            ((*self.value - lo) / (hi - lo)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        resp.widget_info(|| egui::WidgetInfo::slider(enabled, f64::from(*self.value), ""));
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        let p = ui.painter();
        let cy = track.center().y;
        let x = inner.min.x + inner.width() * f;
        match self.style {
            SliderStyle::Thin => {
                let tr = Rect::from_x_y_ranges(inner.x_range(), cy - 2.0..=cy + 2.0);
                p.rect_filled(tr, 2.0, fade(t.line2, enabled));
                let fill = Rect::from_x_y_ranges(inner.min.x..=x, tr.y_range());
                p.rect_filled(fill, 2.0, fade(t.accent, enabled));
                p.circle_filled(pos2(x, cy), knob_r, fade(t.text, enabled));
            }
            SliderStyle::BrightnessBar => {
                let bar = track;
                p.rect_filled(bar, t.radius.button, fade(t.card, enabled));
                let fill =
                    Rect::from_x_y_ranges(bar.min.x..=bar.min.x + bar.width() * f, bar.y_range());
                p.rect_filled(fill, t.radius.button, fade(t.accent, enabled));
                p.line_segment(
                    [
                        pos2(fill.max.x - 6.0, cy - 7.0),
                        pos2(fill.max.x - 6.0, cy + 7.0),
                    ],
                    Stroke::new(2.0, fade(t.on_accent, enabled)),
                );
            }
            SliderStyle::Gradient(colors) => {
                let tr = Rect::from_x_y_ranges(inner.x_range(), cy - 5.0..=cy + 5.0);
                gradient(p, tr, colors, enabled);
                for (end, c) in [(tr.left(), colors.first()), (tr.right(), colors.last())] {
                    if let Some(&c) = c {
                        p.circle_filled(pos2(end, cy), 5.0, fade(c, enabled));
                    }
                }
                p.circle_filled(pos2(x, cy), 9.0, fade(Color32::WHITE, enabled)); // style-ok: ring knob
                p.circle_filled(pos2(x, cy), 6.0, fade(sample(colors, f), enabled));
            }
        }
        if let Some(g) = lg {
            p.galley(
                pos2(rect.max.x - g.size().x, cy - g.size().y / 2.0),
                g,
                fade(t.dim, enabled),
            );
        }
        focus_ring(ui, &resp, track, t.radius.button, &t);
        resp
    }
}

/// The colour at `f` (0–1) along evenly spaced stops.
fn sample(colors: &[Color32], f: f32) -> Color32 {
    match colors.len() {
        0 => Color32::TRANSPARENT,
        1 => colors[0],
        n => {
            let x = f * (n - 1) as f32;
            let i = (x.floor() as usize).min(n - 2);
            crate::ds::color::mix_oklab(colors[i], colors[i + 1], x - i as f32)
        }
    }
}

fn gradient(p: &egui::Painter, r: Rect, colors: &[Color32], enabled: bool) {
    if colors.len() < 2 {
        p.rect_filled(r, 0.0, fade(sample(colors, 0.0), enabled));
        return;
    }
    let mut mesh = Mesh::default();
    let n = 24;
    for i in 0..=n {
        let f = i as f32 / n as f32;
        let x = r.min.x + r.width() * f;
        let c = fade(sample(colors, f), enabled);
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(Pos2::new(x, r.min.y), c);
        mesh.colored_vertex(Pos2::new(x, r.max.y), c);
        if i > 0 {
            mesh.add_triangle(base - 2, base - 1, base);
            mesh.add_triangle(base - 1, base, base + 1);
        }
    }
    p.add(mesh);
}
