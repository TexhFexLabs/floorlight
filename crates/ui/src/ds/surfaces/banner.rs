//! Connection banners (four looks, top centre of the stage) and toasts.

use egui::{Response, Stroke, Ui};

use crate::ds::icon::{self, Icon};
use crate::ds::text;
use crate::ds::widgets::{Button, ButtonKind, ButtonSize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerKind {
    Info,
    Ok,
    Warn,
    Alert,
}

impl BannerKind {
    fn color(self, t: &crate::ds::Tokens) -> egui::Color32 {
        match self {
            Self::Info => t.info,
            Self::Ok => t.ok,
            Self::Warn => t.warn,
            Self::Alert => t.alert,
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Info => Icon::Info,
            Self::Ok => Icon::CircleCheck,
            Self::Warn => Icon::TriangleAlert,
            Self::Alert => Icon::CircleAlert,
        }
    }
}

/// A banner: status icon, text and an optional action button. Returns whether the action
/// was clicked.
pub struct Banner<'a> {
    kind: BannerKind,
    text: &'a str,
    action: Option<&'a str>,
}

impl<'a> Banner<'a> {
    pub fn new(kind: BannerKind, text: &'a str) -> Self {
        Self {
            kind,
            text,
            action: None,
        }
    }

    pub fn action(mut self, label: &'a str) -> Self {
        self.action = Some(label);
        self
    }

    pub fn show(self, ui: &mut Ui) -> (Response, bool) {
        let t = crate::ds::tokens(ui.ctx());
        let c = self.kind.color(&t);
        let pill = t.pill(c);
        let mut clicked = false;
        let r = egui::Frame::new()
            .fill(crate::ds::color::mix_oklab(t.panel, c, 0.1))
            .stroke(Stroke::new(1.0, pill.stroke))
            .corner_radius(t.radius.input)
            .inner_margin(egui::Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    icon::show(ui, self.kind.icon(), 16.0, c);
                    ui.label(text::body(self.text, &t));
                    if let Some(a) = self.action {
                        clicked = Button::new(a)
                            .kind(ButtonKind::Ghost)
                            .size(ButtonSize::S)
                            .show(ui)
                            .clicked();
                    }
                });
            });
        (r.response, clicked)
    }
}

/// A short message card (bottom centre), drawn by the caller for as long as it lives.
pub struct Toast<'a> {
    text: &'a str,
    kind: BannerKind,
}

impl<'a> Toast<'a> {
    pub fn new(kind: BannerKind, text: &'a str) -> Self {
        Self { text, kind }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let r = egui::Frame::new()
            .fill(t.panel)
            .stroke(Stroke::new(1.0, t.line2))
            .corner_radius(t.radius.section)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .shadow(egui::Shadow {
                offset: [0, 24],
                blur: 60,
                spread: 0,
                color: t.shade,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    icon::show(ui, self.kind.icon(), 16.0, self.kind.color(&t));
                    ui.label(text::body(self.text, &t));
                });
            });
        r.response
    }
}
