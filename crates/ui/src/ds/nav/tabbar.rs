//! The phone's bottom tab bar: icon over label, the active one in the text colour.

use egui::{Rect, Sense, Stroke, Ui, pos2, vec2};

use super::NavItem;
use crate::ds::icon;
use crate::ds::text::{Weight, font};

pub struct TabBar<'a, T: Copy + PartialEq> {
    items: &'a [NavItem<'a, T>],
    active: Option<T>,
}

impl<'a, T: Copy + PartialEq> TabBar<'a, T> {
    pub fn new(items: &'a [NavItem<'a, T>], active: Option<T>) -> Self {
        Self { items, active }
    }

    /// The bar's height (above the safe-area inset).
    pub const HEIGHT: f32 = 56.0;

    pub fn show(self, ui: &mut Ui, rect: Rect) -> Option<T> {
        let mut rects = Vec::new();
        self.show_with_rects(ui, rect, &mut rects)
    }

    pub fn show_with_rects(self, ui: &mut Ui, rect: Rect, rects: &mut Vec<(T, Rect)>) -> Option<T> {
        let t = crate::ds::tokens(ui.ctx());
        let p = ui.painter();
        p.rect_filled(rect, 0.0, t.surface);
        p.hline(rect.x_range(), rect.min.y + 0.5, Stroke::new(1.0, t.line));
        let n = self.items.len().max(1) as f32;
        let w = rect.width() / n;
        let mut clicked = None;
        for (i, it) in self.items.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(rect.min.x + w * i as f32, rect.min.y),
                vec2(w, Self::HEIGHT),
            );
            rects.push((it.id, r));
            let resp = ui.interact(r, egui::Id::unique("ds-tab").with(i), Sense::click());
            let on = self.active == Some(it.id);
            let fg = if on { t.text } else { t.dim };
            let ir = Rect::from_center_size(pos2(r.center().x, r.min.y + 20.0), vec2(20.0, 20.0));
            icon::paint(ui.painter(), it.icon, ir, fg, 1.5);
            // long labels ("Einstellungen") are cut with an ellipsis inside their cell
            let mut job = egui::text::LayoutJob::simple_singleline(
                it.label.to_owned(),
                font(Weight::Medium, t.size.eyebrow - 1.0),
                fg,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width((w - 8.0).max(0.0));
            let g = ui.painter().layout_job(job);
            ui.painter()
                .galley(pos2(r.center().x - g.size().x / 2.0, r.min.y + 36.0), g, fg);
            if resp.clicked() {
                clicked = Some(it.id);
            }
        }
        clicked
    }
}
