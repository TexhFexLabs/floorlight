//! Small display pieces: chips, status pills, status dots, initials avatars, empty states and
//! loading skeletons.

use egui::{Color32, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::ds::icon::{self, Icon};
use crate::ds::text::{self, Weight, font};
use crate::ds::widgets;

/// A neutral chip: hairline pill with dim text (entity ids in mono, capabilities). With
/// [`Chip::toggle`] it is clickable and shows whether it is on (the media group chips).
pub struct Chip<'a> {
    text: &'a str,
    mono: bool,
    dot: Option<Color32>,
    toggle: Option<bool>,
}

impl<'a> Chip<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            mono: false,
            dot: None,
            toggle: None,
        }
    }

    /// Clickable; `on` draws a card fill, a `line2` border, full text and an accent dot.
    pub fn toggle(mut self, on: bool) -> Self {
        self.toggle = Some(on);
        self
    }

    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    /// A status dot before the text (the "Home Assistant" chip).
    pub fn dot(mut self, c: Color32) -> Self {
        self.dot = Some(c);
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let f = font(
            if self.mono {
                Weight::Mono
            } else {
                Weight::Regular
            },
            t.size.small,
        );
        let on = self.toggle == Some(true);
        let dot = if on { Some(t.accent) } else { self.dot };
        let dot = dot.or(self.toggle.map(|_| t.faint));
        let g = ui
            .painter()
            .layout_no_wrap(self.text.to_owned(), f, Color32::PLACEHOLDER);
        let dot_w = if dot.is_some() { 14.0 } else { 0.0 };
        let h = if self.toggle.is_some() {
            t.touch(28.0)
        } else {
            24.0
        };
        let size = vec2(g.size().x + 20.0 + dot_w, h);
        let sense = if self.toggle.is_some() {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, resp) = ui.allocate_exact_size(size, sense);
        let hover = if self.toggle.is_some() {
            crate::ds::motion::anim_bool(
                ui.ctx(),
                resp.id.with("hover"),
                resp.hovered(),
                crate::ds::motion::Anim::Fast,
            )
        } else {
            0.0
        };
        if let Some(on) = self.toggle {
            let enabled = ui.is_enabled();
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, on, self.text)
            });
        }
        let p = ui.painter();
        let fill = if on {
            t.card
        } else {
            crate::ds::color::alpha(t.card, hover * 0.9)
        };
        p.rect_filled(rect, 999.0, fill);
        let border = if on { t.line2 } else { t.line };
        p.rect_stroke(rect, 999.0, Stroke::new(1.0, border), StrokeKind::Inside);
        let mut x = rect.min.x + 10.0;
        if let Some(c) = dot {
            p.circle_filled(pos2(x + 3.5, rect.center().y), 3.5, c);
            x += dot_w;
        }
        let fg = if on {
            t.text
        } else {
            crate::ds::color::mix_oklab(t.dim, t.text, hover)
        };
        let fg = if ui.is_enabled() {
            fg
        } else {
            fg.gamma_multiply(crate::ds::widgets::DISABLED_ALPHA)
        };
        p.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, fg);
        resp
    }
}

/// A status pill: fill 12 %, border 35 %, text in the status colour.
pub struct Pill<'a> {
    text: &'a str,
    color: Color32,
}

impl<'a> Pill<'a> {
    pub fn new(text: &'a str, color: Color32) -> Self {
        Self { text, color }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let c = t.pill(self.color);
        let g = ui.painter().layout_no_wrap(
            self.text.to_owned(),
            font(Weight::Medium, t.size.eyebrow),
            c.text,
        );
        let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 20.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 999.0, c.fill);
        p.rect_stroke(rect, 999.0, Stroke::new(1.0, c.stroke), StrokeKind::Inside);
        p.galley(rect.center() - g.size() / 2.0, g, c.text);
        resp
    }
}

/// A small dot with a soft ring in the status colour.
pub struct StatusDot {
    color: Color32,
    size: f32,
}

impl StatusDot {
    pub fn new(color: Color32) -> Self {
        Self { color, size: 8.0 }
    }

    pub fn size(mut self, s: f32) -> Self {
        self.size = s;
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let (rect, resp) =
            ui.allocate_exact_size(vec2(self.size + 6.0, self.size + 6.0), Sense::hover());
        Self::paint(ui.painter(), rect.center(), self.size, self.color);
        resp
    }

    pub fn paint(p: &egui::Painter, at: egui::Pos2, size: f32, color: Color32) {
        p.circle_filled(at, size / 2.0 + 3.0, crate::ds::color::alpha(color, 0.18));
        p.circle_filled(at, size / 2.0, color);
    }
}

/// Initials in a round avatar (the identity block).
pub struct Avatar<'a> {
    initials: &'a str,
    size: f32,
}

impl<'a> Avatar<'a> {
    pub fn new(initials: &'a str) -> Self {
        Self {
            initials,
            size: 32.0,
        }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let (rect, resp) = ui.allocate_exact_size(vec2(self.size, self.size), Sense::hover());
        let p = ui.painter();
        p.circle_filled(rect.center(), self.size / 2.0, t.text);
        let g = p.layout_no_wrap(
            self.initials.to_uppercase(),
            font(Weight::SemiBold, t.size.eyebrow - 1.0),
            t.bg,
        );
        p.galley(rect.center() - g.size() / 2.0, g, t.bg);
        resp
    }
}

/// An icon, a title and a hint, centred, with an optional action button.
pub struct EmptyState<'a> {
    icon: Icon,
    title: &'a str,
    hint: &'a str,
    action: Option<&'a str>,
}

impl<'a> EmptyState<'a> {
    pub fn new(icon: Icon, title: &'a str, hint: &'a str) -> Self {
        Self {
            icon,
            title,
            hint,
            action: None,
        }
    }

    pub fn action(mut self, label: &'a str) -> Self {
        self.action = Some(label);
        self
    }

    /// `true` when the action was clicked.
    pub fn show(self, ui: &mut Ui) -> bool {
        let t = crate::ds::tokens(ui.ctx());
        let mut clicked = false;
        ui.vertical_centered(|ui| {
            ui.add_space(t.space[5]);
            icon::show(ui, self.icon, 32.0, t.faint);
            ui.add_space(t.space[2]);
            ui.label(text::title(self.title, &t));
            ui.label(text::small(self.hint, &t));
            if let Some(a) = self.action {
                ui.add_space(t.space[2]);
                clicked = widgets::Button::new(a).show(ui).clicked();
            }
            ui.add_space(t.space[5]);
        });
        clicked
    }
}

/// A loading placeholder bar that pulses gently (only while visible).
pub struct Skeleton {
    size: egui::Vec2,
}

impl Skeleton {
    pub fn new(w: f32, h: f32) -> Self {
        Self { size: vec2(w, h) }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let (rect, resp) = ui.allocate_exact_size(self.size, Sense::hover());
        let phase = if t.motion == crate::ds::MotionMode::Reduced {
            0.5
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(50));
            (ui.input(|i| i.time) * 2.0).sin() as f32 * 0.5 + 0.5
        };
        ui.painter().rect_filled(
            rect,
            t.radius.button,
            crate::ds::color::mix_oklab(t.card, t.line2, 0.3 + 0.4 * phase),
        );
        resp
    }
}
