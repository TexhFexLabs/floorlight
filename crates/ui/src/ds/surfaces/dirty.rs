//! "Unsaved changes – Discard / Save": the bar a form shows while its draft differs.
//! [`DirtyBar::show_floating`] is the settings' screen-anchored bar over the full content
//! width (P10.5.1, mock `docs/design/v1.2/savebar.html` variant A).

use egui::{Stroke, Ui};

use crate::ds::icon::Icon;

use crate::ds::text;
use crate::ds::widgets::{Button, ButtonKind, ButtonSize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirtyAction {
    None,
    Save,
    Discard,
}

pub struct DirtyBar<'a> {
    dirty: bool,
    text: &'a str,
    discard: &'a str,
    save: &'a str,
}

impl<'a> DirtyBar<'a> {
    /// The texts come from the caller (translated).
    pub fn new(dirty: bool, text: &'a str, discard: &'a str, save: &'a str) -> Self {
        Self {
            dirty,
            text,
            discard,
            save,
        }
    }

    /// Margin between the floating bar and the content's sides and the screen bottom.
    pub const MARGIN: f32 = 16.0;
    /// About the floating bar's height (the form keeps this much room at its end).
    pub const HEIGHT: f32 = 64.0;

    /// The bar floating above the form: it spans `span`'s width (the form's cards; a phone's
    /// page inside the margins) and its bottom sits [`Self::MARGIN`] above `span`'s bottom
    /// (above a phone's tab bar). The border and dot use the theme's contrast colour
    /// (owner at the P10.5.1 preview). Draws nothing while the draft is clean.
    pub fn show_floating(self, ctx: &egui::Context, id: &str, span: egui::Rect) -> DirtyAction {
        if !self.dirty {
            return DirtyAction::None;
        }
        let t = crate::ds::tokens(ctx);
        let left = span.min.x;
        let width = span.width().max(200.0);
        let bottom = span.max.y - Self::MARGIN;
        let mut action = DirtyAction::None;
        egui::Area::new(egui::Id::unique(id))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(egui::pos2(left, bottom))
            .fade_in(false)
            .show(ctx, |ui| {
                ui.set_width(width);
                egui::Frame::new()
                    .fill(crate::ds::color::alpha(t.panel, 0.92))
                    .stroke(Stroke::new(1.0, crate::ds::color::alpha(t.accent, 0.45)))
                    .corner_radius(t.radius.section)
                    .shadow(egui::Shadow {
                        offset: [0, 10],
                        blur: 30,
                        spread: 0,
                        color: crate::ds::color::alpha(egui::Color32::BLACK, 0.45),
                    })
                    .inner_margin(egui::Margin {
                        left: 16,
                        right: 10,
                        top: 9,
                        bottom: 9,
                    })
                    .show(ui, |ui| {
                        // the inner margins (16 + 10) and the 1 px border on both sides
                        ui.set_width(width - 28.0);
                        ui.set_min_height(Self::HEIGHT - 20.0);
                        ui.horizontal_centered(|ui| {
                            crate::ds::surfaces::StatusDot::new(t.accent).show(ui);
                            ui.label(
                                text::body(self.text, &t)
                                    .font(text::font(text::Weight::Medium, t.size.body)),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if Button::new(self.save)
                                        .icon(Icon::Save)
                                        .kind(ButtonKind::Primary)
                                        .size(ButtonSize::S)
                                        .show(ui)
                                        .clicked()
                                    {
                                        action = DirtyAction::Save;
                                    }
                                    if Button::new(self.discard)
                                        .kind(ButtonKind::Ghost)
                                        .size(ButtonSize::S)
                                        .show(ui)
                                        .clicked()
                                    {
                                        action = DirtyAction::Discard;
                                    }
                                },
                            );
                        });
                    });
            });
        action
    }

    /// Draws nothing and returns `None` while the draft is clean.
    pub fn show(self, ui: &mut Ui) -> DirtyAction {
        if !self.dirty {
            return DirtyAction::None;
        }
        let t = crate::ds::tokens(ui.ctx());
        let mut action = DirtyAction::None;
        egui::Frame::new()
            .fill(t.panel)
            .stroke(Stroke::new(1.0, t.line2))
            .corner_radius(t.radius.section)
            .inner_margin(egui::Margin::symmetric(16, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    crate::ds::surfaces::StatusDot::new(t.warn).show(ui);
                    ui.label(text::body(self.text, &t));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if Button::new(self.save)
                            .kind(ButtonKind::Primary)
                            .size(ButtonSize::S)
                            .show(ui)
                            .clicked()
                        {
                            action = DirtyAction::Save;
                        }
                        if Button::new(self.discard)
                            .kind(ButtonKind::Ghost)
                            .size(ButtonSize::S)
                            .show(ui)
                            .clicked()
                        {
                            action = DirtyAction::Discard;
                        }
                    });
                });
            });
        action
    }
}
