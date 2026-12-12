//! Buttons: labelled (primary, secondary, ghost, danger) and icon-only (plain or glass).

use egui::{Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use super::{fade, focus_ring, galley};
use crate::ds::color::{alpha, mix_oklab};
use crate::ds::icon::{self, Icon};
use crate::ds::motion::{Anim, anim_bool};
use crate::ds::text::{Weight, font};

/// Button variants (design system v2 §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ButtonKind {
    /// Inverted fill (`accent`, light on dark themes).
    Primary,
    /// Solid panel fill with a hairline border.
    #[default]
    Secondary,
    /// Tertiary: no fill or border; a card fill on hover.
    Ghost,
    /// Solid alert fill, for destructive actions.
    Danger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ButtonSize {
    /// 28 px, small text.
    S,
    /// 32 px.
    #[default]
    M,
    /// 40 px.
    L,
}

impl ButtonSize {
    fn height(self, t: &crate::ds::Tokens) -> f32 {
        match self {
            Self::S => t.control.s,
            Self::M => t.control.m,
            Self::L => t.control.l,
        }
    }

    fn pad(self) -> f32 {
        match self {
            Self::S => 10.0,
            Self::M => 12.0,
            Self::L => 16.0,
        }
    }
}

/// A labelled button, optionally with an icon before the label.
pub struct Button<'a> {
    label: &'a str,
    icon: Option<Icon>,
    kind: ButtonKind,
    size: ButtonSize,
    selected: bool,
    min_width: f32,
}

impl<'a> Button<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            icon: None,
            kind: ButtonKind::default(),
            size: ButtonSize::default(),
            selected: false,
            min_width: 0.0,
        }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    /// A toggled look (secondary buttons get the card fill and a stronger border).
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn min_width(mut self, w: f32) -> Self {
        self.min_width = w;
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let enabled = ui.is_enabled();
        let text_size = if self.size == ButtonSize::S {
            t.size.small
        } else {
            t.size.body
        };
        let weight = Weight::Medium;
        let g = galley(ui, self.label, font(weight, text_size), t.text);
        let icon_side = if self.size == ButtonSize::S {
            14.0
        } else {
            16.0
        };
        let icon_w = self.icon.map_or(0.0, |_| {
            icon_side + if self.label.is_empty() { 0.0 } else { 8.0 }
        });
        let h = t.touch(self.size.height(&t));
        let w = (self.size.pad() * 2.0 + icon_w + g.size().x)
            .max(self.min_width)
            .max(h);
        let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, self.label));
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        let hover = anim_bool(ui.ctx(), resp.id.with("hover"), resp.hovered(), Anim::Fast);
        let pressed = resp.is_pointer_button_down_on();
        let radius = t.radius.button;
        let (fill, border, fg) = match self.kind {
            ButtonKind::Primary => {
                let f = mix_oklab(
                    t.accent,
                    t.bg,
                    0.12 * hover + if pressed { 0.12 } else { 0.0 },
                );
                (f, None, t.on_accent)
            }
            ButtonKind::Secondary => {
                let base = if self.selected { t.card } else { t.panel };
                let f = mix_oklab(base, t.card, hover);
                let f = if pressed {
                    mix_oklab(f, t.text, 0.06)
                } else {
                    f
                };
                let b = if self.selected {
                    t.text
                } else {
                    mix_oklab(t.line2, t.text, 0.25 * hover)
                };
                (f, Some(b), t.text)
            }
            ButtonKind::Ghost => {
                let f = alpha(t.card, hover * if pressed { 1.0 } else { 0.85 });
                (f, None, mix_oklab(t.dim, t.text, hover))
            }
            ButtonKind::Danger => {
                let f = mix_oklab(
                    t.alert,
                    t.bg,
                    0.12 * hover + if pressed { 0.12 } else { 0.0 },
                );
                (f, None, egui::Color32::WHITE)
            }
        };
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
        let content_w = icon_w + g.size().x;
        let mut x = rect.center().x - content_w / 2.0;
        if let Some(i) = self.icon {
            let r = egui::Rect::from_center_size(
                pos2(x + icon_side / 2.0, rect.center().y),
                Vec2::splat(icon_side),
            );
            icon::paint(p, i, r, fade(fg, enabled), 1.5);
            x += icon_w;
        }
        p.galley(
            pos2(x, rect.center().y - g.size().y / 2.0),
            g,
            fade(fg, enabled),
        );
        focus_ring(ui, &resp, rect, radius, &t);
        resp
    }
}

/// An icon-only button: plain (transparent, card on hover), floating (`glass`: a solid
/// panel with a border, for controls over the 3D stage) or primary (a round accent disc,
/// the media play button).
pub struct IconButton<'a> {
    icon: Icon,
    glass: bool,
    primary: bool,
    size: f32,
    tooltip: Option<&'a str>,
    selected: bool,
}

impl<'a> IconButton<'a> {
    pub fn new(icon: Icon) -> Self {
        Self {
            icon,
            glass: false,
            primary: false,
            size: 28.0,
            tooltip: None,
            selected: false,
        }
    }

    /// A solid floating button for controls over the 3D stage (design system v2).
    pub fn glass(mut self) -> Self {
        self.glass = true;
        self.size = 32.0;
        self
    }

    /// A round accent disc with the icon in `on_accent`.
    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }

    /// 28, 40 or 44 px.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub fn tooltip(mut self, text: &'a str) -> Self {
        self.tooltip = Some(text);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let enabled = ui.is_enabled();
        let side = t.touch(self.size);
        let (rect, mut resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, enabled, self.tooltip.unwrap_or(""))
        });
        if ui.is_rect_visible(rect) {
            let hover = anim_bool(ui.ctx(), resp.id.with("hover"), resp.hovered(), Anim::Fast);
            let radius = if self.primary {
                side / 2.0
            } else {
                t.radius.button
            };
            if self.primary {
                let pressed = resp.is_pointer_button_down_on();
                let fill = mix_oklab(
                    t.accent,
                    t.bg,
                    0.12 * hover + if pressed { 0.12 } else { 0.0 },
                );
                let p = ui.painter();
                p.circle_filled(rect.center(), side / 2.0, fade(fill, enabled));
                let icon_side = (self.size * 0.4).clamp(14.0, 22.0);
                let r = egui::Rect::from_center_size(rect.center(), Vec2::splat(icon_side));
                icon::paint(p, self.icon, r, fade(t.on_accent, enabled), 2.0);
                focus_ring(ui, &resp, rect, radius, &t);
                if let Some(tip) = self.tooltip {
                    resp = resp.on_hover_text(tip);
                }
                return resp;
            }
            let p = ui.painter();
            if self.glass {
                crate::ds::surfaces::paint_floating(p, rect, radius, &t);
            }
            let fill = if self.selected {
                t.card
            } else {
                alpha(t.card, hover * 0.9)
            };
            p.rect_filled(
                rect.shrink(if self.glass { 1.0 } else { 0.0 }),
                radius,
                fill,
            );
            let fg = if self.selected {
                t.text
            } else {
                mix_oklab(t.dim, t.text, hover)
            };
            let icon_side = (self.size * 0.45).clamp(14.0, 20.0);
            let r = egui::Rect::from_center_size(rect.center(), Vec2::splat(icon_side));
            icon::paint(p, self.icon, r, fade(fg, enabled), 1.5);
            focus_ring(ui, &resp, rect, radius, &t);
        }
        if let Some(tip) = self.tooltip {
            resp = resp.on_hover_text(tip);
        }
        resp
    }
}
