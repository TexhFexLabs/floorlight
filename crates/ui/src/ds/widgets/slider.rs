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
    /// A 28 px bar filled with a warm glow ramp up to the value (brightness).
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
                // the mockup's lamp bar: a warm glow ramp (25 → 70 % of `glow`) over the card,
                // a hairline border and a slim text-coloured grip at the value (preview 6)
                let bar = track;
                let r = t.radius.button;
                p.rect_filled(bar, r, fade(t.card, enabled));
                let end = bar.min.x + bar.width() * f;
                if end > bar.min.x + 1.0 {
                    let lo = fade(crate::ds::color::alpha(t.glow, 0.25), enabled);
                    let hi = fade(crate::ds::color::alpha(t.glow, 0.70), enabled);
                    let fill = Rect::from_x_y_ranges(bar.min.x..=end, bar.y_range());
                    p.add(ramp_rounded_left(fill, r, lo, hi));
                }
                p.rect_stroke(
                    bar,
                    r,
                    Stroke::new(1.0, fade(t.line, enabled)),
                    egui::StrokeKind::Inside,
                );
                let gx = (end - 6.0).max(bar.min.x + 4.0);
                let inset = bar.height() * 0.22;
                p.rect_filled(
                    Rect::from_x_y_ranges(
                        gx - 1.5..=gx + 1.5,
                        bar.min.y + inset..=bar.max.y - inset,
                    ),
                    1.5,
                    fade(t.text, enabled),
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

/// A horizontal `lo` → `hi` ramp over `r` whose left end follows the bar's corner radius.
fn ramp_rounded_left(r: Rect, radius: f32, lo: Color32, hi: Color32) -> Mesh {
    let radius = radius.min(r.height() / 2.0).min(r.width());
    let mut mesh = Mesh::default();
    // dense columns through the corner, then a few along the straight part
    let mut xs: Vec<f32> = (0..=8).map(|i| radius * i as f32 / 8.0).collect();
    xs.extend((1..=8).map(|i| radius + (r.width() - radius) * i as f32 / 8.0));
    for (i, dx) in xs.iter().enumerate() {
        let inset = if *dx < radius {
            let k = radius - dx;
            radius - (radius * radius - k * k).max(0.0).sqrt()
        } else {
            0.0
        };
        let c = sample(&[lo, hi], dx / r.width().max(1.0));
        let x = r.min.x + dx;
        mesh.colored_vertex(Pos2::new(x, r.min.y + inset), c);
        mesh.colored_vertex(Pos2::new(x, r.max.y - inset), c);
        if i > 0 {
            let b = 2 * i as u32;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b, b + 1);
        }
    }
    mesh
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
