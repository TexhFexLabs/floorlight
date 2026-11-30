//! A sparkline: the values as a thin line with a dot at the end.

use egui::{Color32, Response, Sense, Stroke, Ui, vec2};

use super::{points, polyline, range};

pub struct Sparkline<'a> {
    values: &'a [f32],
    color: Option<Color32>,
    size: egui::Vec2,
}

impl<'a> Sparkline<'a> {
    pub fn new(values: &'a [f32]) -> Self {
        Self {
            values,
            color: None,
            size: vec2(80.0, 20.0),
        }
    }

    pub fn color(mut self, c: Color32) -> Self {
        self.color = Some(c);
        self
    }

    pub fn size(mut self, w: f32, h: f32) -> Self {
        self.size = vec2(w, h);
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let (rect, resp) = ui.allocate_exact_size(self.size, Sense::hover());
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        let c = self.color.unwrap_or(t.dim);
        let (lo, hi) = range(self.values);
        let pts = points(self.values, rect.shrink(2.0), lo, hi);
        polyline(ui.painter(), &pts, Stroke::new(1.4, c));
        if let Some(Some(end)) = pts.iter().rev().find(|p| p.is_some()) {
            ui.painter().circle_filled(*end, 2.5, c);
        }
        resp
    }
}
