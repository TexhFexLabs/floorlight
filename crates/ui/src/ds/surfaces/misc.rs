//! Small display pieces: chips, status pills, status dots, initials avatars, empty states and
//! loading skeletons.

use egui::{Color32, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::ds::icon::{self, Icon};
use crate::ds::text::{self, Weight, font};
use crate::ds::widgets;

/// A neutral chip: hairline pill with dim text (entity ids in mono, capabilities).
pub struct Chip<'a> {
    text: &'a str,
    mono: bool,
    dot: Option<Color32>,
}

impl<'a> Chip<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            mono: false,
            dot: None,
        }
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
        let g = ui.painter().layout_no_wrap(self.text.to_owned(), f, t.dim);
        let dot_w = if self.dot.is_some() { 14.0 } else { 0.0 };
        let size = vec2(g.size().x + 20.0 + dot_w, 24.0);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
        let p = ui.painter();
        p.rect_stroke(rect, 999.0, Stroke::new(1.0, t.line), StrokeKind::Inside);
        let mut x = rect.min.x + 10.0;
        if let Some(c) = self.dot {
            p.circle_filled(pos2(x + 3.5, rect.center().y), 3.5, c);
            x += dot_w;
        }
        p.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, t.dim);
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
        let g =
            ui.painter()
                .layout_no_wrap(self.text.to_owned(), font(Weight::Medium, 11.0), c.text);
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
            font(Weight::SemiBold, 11.0),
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
