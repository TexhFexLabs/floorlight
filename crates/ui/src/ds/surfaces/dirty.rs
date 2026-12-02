//! "Unsaved changes – Discard / Save": the bar a form shows while its draft differs.

use egui::{Stroke, Ui};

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
