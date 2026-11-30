//! A six-digit pairing code: six boxes over one hidden text field, so typing advances and
//! backspace goes back by itself, and the on-screen keyboard works.

use egui::{Id, Response, Stroke, StrokeKind, Ui, pos2, vec2};

use super::galley;
use crate::ds::text::{Weight, font};

/// The code's length.
pub const DIGITS: usize = 6;

pub struct CodeInput<'a> {
    code: &'a mut String,
    id: Id,
}

impl<'a> CodeInput<'a> {
    /// `code` holds the digits typed so far (at most six; anything else is dropped).
    pub fn new(code: &'a mut String, id: Id) -> Self {
        Self { code, id }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let (bw, bh, gap) = (40.0, t.touch(48.0), 8.0);
        let total = vec2(DIGITS as f32 * bw + (DIGITS as f32 - 1.0) * gap, bh);
        let (rect, _) = ui.allocate_exact_size(total, egui::Sense::hover());
        let before = self.code.clone();
        // the hidden field covers the boxes and takes the clicks and keys
        let mut resp = ui.put(
            rect,
            egui::TextEdit::singleline(self.code)
                .id(self.id)
                .frame(egui::Frame::NONE)
                .text_color(egui::Color32::TRANSPARENT)
                .char_limit(DIGITS),
        );
        self.code.retain(|c| c.is_ascii_digit());
        self.code.truncate(DIGITS);
        if *self.code != before {
            resp.mark_changed();
        }
        let focused = resp.has_focus();
        let p = ui.painter();
        let n = self.code.chars().count();
        for i in 0..DIGITS {
            let r = egui::Rect::from_min_size(
                pos2(rect.min.x + i as f32 * (bw + gap), rect.min.y),
                vec2(bw, bh),
            );
            let active = focused && i == n.min(DIGITS - 1);
            p.rect_filled(r, t.radius.input, t.card);
            p.rect_stroke(
                r,
                t.radius.input,
                Stroke::new(
                    if active { 1.5 } else { 1.0 },
                    if active { t.accent } else { t.line2 },
                ),
                StrokeKind::Inside,
            );
            if let Some(c) = self.code.chars().nth(i) {
                let g = galley(ui, &c.to_string(), font(Weight::Mono, 20.0), t.text);
                p.galley(r.center() - g.size() / 2.0, g, t.text);
            }
        }
        resp
    }
}
