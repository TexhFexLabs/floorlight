//! The disk bar: a row of small cells, the used share filled (status colour by level).

use egui::{Color32, Response, Sense, Ui, vec2};

pub struct CellBar {
    pct: f32,
    cells: usize,
    color: Option<Color32>,
}

impl CellBar {
    pub fn new(pct: f32, cells: usize) -> Self {
        Self {
            pct,
            cells: cells.max(1),
            color: None,
        }
    }

    pub fn color(mut self, c: Color32) -> Self {
        self.color = Some(c);
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 14.0), Sense::hover());
        let gap = 2.0;
        let cw = ((w - gap * (self.cells as f32 - 1.0)) / self.cells as f32).max(1.0);
        let filled = ((self.pct / 100.0).clamp(0.0, 1.0) * self.cells as f32).round() as usize;
        let on = self.color.unwrap_or(t.text);
        for i in 0..self.cells {
            let r = egui::Rect::from_min_size(
                rect.min + vec2(i as f32 * (cw + gap), 0.0),
                vec2(cw, rect.height()),
            );
            ui.painter()
                .rect_filled(r, 2.0, if i < filled { on } else { t.line2 });
        }
        resp
    }
}
