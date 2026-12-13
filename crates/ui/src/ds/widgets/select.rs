//! A select field (looks like a text field with a chevron; the caller opens a popover of
//! [`MenuItem`]s under it) and the menu row itself.

use egui::{Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use super::{fade, focus_ring, galley};
use crate::ds::color::{alpha, mix_oklab};
use crate::ds::icon::{self, Icon};
use crate::ds::motion::{Anim, anim_bool};
use crate::ds::text::{Weight, font};

/// The closed select: the current value and a chevron, 34 px high (44 at Touch), full width.
pub struct Select<'a> {
    value: &'a str,
    open: bool,
}

impl<'a> Select<'a> {
    pub fn new(value: &'a str) -> Self {
        Self { value, open: false }
    }

    /// Draws the field as open (accent border, chevron up).
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let enabled = ui.is_enabled();
        let (rect, resp) = ui.allocate_exact_size(
            vec2(ui.available_width(), t.touch(t.control.m)),
            Sense::click(),
        );
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, enabled, self.value));
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        let hover = anim_bool(ui.ctx(), resp.id.with("hover"), resp.hovered(), Anim::Fast);
        let p = ui.painter();
        p.rect_filled(rect, t.radius.input, fade(t.card, enabled));
        let border = if self.open {
            t.focus
        } else {
            mix_oklab(t.line2, t.dim, hover * 0.5)
        };
        p.rect_stroke(
            rect,
            t.radius.input,
            Stroke::new(1.0, fade(border, enabled)),
            StrokeKind::Inside,
        );
        let g = galley(ui, self.value, font(Weight::Regular, t.size.body), t.text);
        let chevron = 14.0;
        let max_text = rect.width() - 11.0 - chevron - 20.0;
        let clip = egui::Rect::from_min_size(rect.min, vec2(11.0 + max_text, rect.height()));
        ui.painter().with_clip_rect(clip).galley(
            pos2(rect.min.x + 11.0, rect.center().y - g.size().y / 2.0),
            g,
            fade(t.text, enabled),
        );
        let c = egui::Rect::from_center_size(
            pos2(rect.max.x - 11.0 - chevron / 2.0, rect.center().y),
            Vec2::splat(chevron),
        );
        let i = if self.open {
            Icon::ChevronUp
        } else {
            Icon::ChevronDown
        };
        icon::paint(ui.painter(), i, c, fade(t.dim, enabled), 1.8);
        focus_ring(ui, &resp, rect, t.radius.input, &t);
        resp
    }
}

/// One row of a popover menu: full width, 32 px (44 at Touch); the selected row has a card
/// fill and an accent dot. A long label is cut at the row's end; an optional detail
/// (a code, a count) stands dim at the right.
pub struct MenuItem<'a> {
    label: &'a str,
    detail: Option<&'a str>,
    selected: bool,
}

impl<'a> MenuItem<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            detail: None,
            selected: false,
        }
    }

    /// A dim text at the row's right end, e.g. the language code `de-DE`.
    pub fn detail(mut self, detail: &'a str) -> Self {
        self.detail = Some(detail);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let enabled = ui.is_enabled();
        let (rect, resp) =
            ui.allocate_exact_size(vec2(ui.available_width(), t.touch(32.0)), Sense::click());
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, enabled, self.selected, self.label)
        });
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        let hover = anim_bool(ui.ctx(), resp.id.with("hover"), resp.hovered(), Anim::Fast);
        let p = ui.painter();
        let fill = if self.selected {
            t.card
        } else {
            alpha(t.card, hover * 0.9)
        };
        p.rect_filled(rect, t.radius.button, fill);
        let fg = if self.selected {
            t.text
        } else {
            mix_oklab(t.dim, t.text, hover)
        };
        // the dot's room stays free, selected or not, so details line up
        let mut end = rect.max.x - 26.0;
        if let Some(d) = self.detail {
            let dg = galley(ui, d, font(Weight::Regular, t.size.small), t.dim);
            let x = end - dg.size().x;
            ui.painter().galley(
                pos2(x, rect.center().y - dg.size().y / 2.0),
                dg,
                fade(t.dim, enabled),
            );
            end = x - 12.0;
        }
        let g = galley(ui, self.label, font(Weight::Regular, t.size.body), fg);
        let clip = egui::Rect::from_min_max(rect.min, pos2(end.max(rect.min.x), rect.max.y));
        ui.painter()
            .with_clip_rect(clip.intersect(ui.clip_rect()))
            .galley(
                pos2(rect.min.x + 10.0, rect.center().y - g.size().y / 2.0),
                g,
                fade(fg, enabled),
            );
        if self.selected {
            ui.painter()
                .circle_filled(pos2(rect.max.x - 14.0, rect.center().y), 3.0, t.accent);
        }
        focus_ring(ui, &resp, rect, t.radius.button, &t);
        resp
    }
}
