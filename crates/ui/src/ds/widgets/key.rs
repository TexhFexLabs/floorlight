//! A key cap for the on-screen keyboard and the PIN pad (design spec §5.8): a card with a
//! hairline, the accent fill for Enter/OK, at least 44 px at Touch density.

use egui::{Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use super::{fade, galley};
use crate::ds::color::mix_oklab;
use crate::ds::icon::{self, Icon};
use crate::ds::motion::{Anim, anim_bool};
use crate::ds::text::{Weight, font};

/// How a key looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyKind {
    /// A character key: card fill.
    #[default]
    Char,
    /// Shift, backspace, layout switch: the panel fill, dim text.
    Function,
    /// Enter / OK: the accent fill.
    Accent,
}

pub struct Key<'a> {
    label: &'a str,
    icon: Option<Icon>,
    size: Vec2,
    kind: KeyKind,
    selected: bool,
}

impl<'a> Key<'a> {
    pub fn new(label: &'a str, size: Vec2) -> Self {
        Self {
            label,
            icon: None,
            size,
            kind: KeyKind::Char,
            selected: false,
        }
    }

    /// An icon-only key (`name` is its accessible label).
    pub fn icon(icon: Icon, name: &'a str, size: Vec2) -> Self {
        Self {
            label: name,
            icon: Some(icon),
            size,
            kind: KeyKind::Function,
            selected: false,
        }
    }

    pub fn kind(mut self, kind: KeyKind) -> Self {
        self.kind = kind;
        self
    }

    /// A latched key (shift).
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let enabled = ui.is_enabled();
        let size = vec2(t.touch(self.size.x), t.touch(self.size.y));
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, self.label));
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        let hover = anim_bool(ui.ctx(), resp.id.with("hover"), resp.hovered(), Anim::Fast);
        let pressed = resp.is_pointer_button_down_on();
        let (base, fg, border) = match (self.kind, self.selected) {
            (KeyKind::Accent, _) | (_, true) => (t.accent, t.on_accent, None),
            (KeyKind::Char, false) => (t.card, t.text, Some(t.line2)),
            (KeyKind::Function, false) => (t.panel, t.dim, Some(t.line2)),
        };
        let toward = if self.kind == KeyKind::Accent || self.selected {
            t.bg
        } else {
            t.text
        };
        let fill = mix_oklab(
            base,
            toward,
            0.06 * hover + if pressed { 0.12 } else { 0.0 },
        );
        let radius = t.radius.input;
        let p = ui.painter();
        p.rect_filled(rect, radius, fade(fill, enabled));
        if let Some(b) = border {
            p.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0, fade(b, enabled)),
                StrokeKind::Inside,
            );
        }
        match self.icon {
            Some(i) => {
                let side = (rect.height().min(rect.width()) * 0.42).clamp(16.0, 22.0);
                let r = egui::Rect::from_center_size(rect.center(), Vec2::splat(side));
                icon::paint(p, i, r, fade(fg, enabled), 1.8);
            }
            None => {
                // one character reads large; words (space, ABC) at body size
                let one = self.label.chars().count() == 1;
                let size = if one { t.size.title } else { t.size.body };
                let weight = if one { Weight::Regular } else { Weight::Medium };
                let g = galley(ui, self.label, font(weight, size), fg);
                p.galley(
                    pos2(
                        rect.center().x - g.size().x / 2.0,
                        rect.center().y - g.size().y / 2.0,
                    ),
                    g,
                    fade(fg, enabled),
                );
            }
        }
        resp
    }
}
