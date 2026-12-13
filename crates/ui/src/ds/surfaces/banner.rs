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
    pub(crate) fn color(self, t: &crate::ds::Tokens) -> egui::Color32 {
        match self {
            Self::Info => t.info,
            Self::Ok => t.ok,
            Self::Warn => t.warn,
            Self::Alert => t.alert,
        }
    }

    pub(crate) fn icon(self) -> Icon {
        match self {
            Self::Info => Icon::Info,
            Self::Ok => Icon::CircleCheck,
            Self::Warn => Icon::TriangleAlert,
            Self::Alert => Icon::CircleAlert,
        }
    }
}

/// A banner as in the mockup: a status dot, the text, then a dim note ("in 4 s") or an
/// action link. Returns whether the action was clicked.
pub struct Banner<'a> {
    kind: BannerKind,
    text: &'a str,
    note: Option<&'a str>,
    action: Option<&'a str>,
}

impl<'a> Banner<'a> {
    pub fn new(kind: BannerKind, text: &'a str) -> Self {
        Self {
            kind,
            text,
            note: None,
            action: None,
        }
    }

    pub fn note(mut self, note: &'a str) -> Self {
        self.note = Some(note);
        self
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
            .corner_radius(12.0)
            .inner_margin(egui::Margin::symmetric(16, 9))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let (dot, _) =
                        ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.5, c);
                    ui.add(egui::Label::new(text::body(self.text, &t)).wrap());
                    if let Some(n) = self.note {
                        ui.label(text::small(n, &t).color(t.dim));
                    }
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
