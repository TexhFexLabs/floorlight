//! A text field: card fill, hairline border, accent border while focused. It wraps egui's
//! `TextEdit`, so the on-screen keyboard's focus hook keeps working.

use egui::{Id, Response, Stroke, Ui};

use crate::ds::text::{Weight, font};

pub struct TextField<'a> {
    text: &'a mut String,
    id: Option<Id>,
    mono: bool,
    password: bool,
    placeholder: Option<&'a str>,
    width: Option<f32>,
}

impl<'a> TextField<'a> {
    pub fn new(text: &'a mut String) -> Self {
        Self {
            text,
            id: None,
            mono: false,
            password: false,
            placeholder: None,
            width: None,
        }
    }

    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    /// Geist Mono (codes, ids, URLs).
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    pub fn password(mut self) -> Self {
        self.password = true;
        self
    }

    pub fn placeholder(mut self, text: &'a str) -> Self {
        self.placeholder = Some(text);
        self
    }

    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let w = self.width.unwrap_or_else(|| ui.available_width());
        // one text row inside, padded to 34 px (44 at Touch)
        let row = (t.size.body * 1.4).round();
        let pad = egui::Margin::symmetric(11, ((t.touch(34.0) - row) / 2.0).max(2.0) as i8);
        let focused = self.id.is_some_and(|id| ui.memory(|m| m.has_focus(id)));
        let border = if focused { t.accent } else { t.line2 };
        let weight = if self.mono {
            Weight::Mono
        } else {
            Weight::Regular
        };
        let mut edit = egui::TextEdit::singleline(self.text)
            .frame(egui::Frame::NONE)
            .font(font(weight, t.size.body))
            .text_color(t.text)
            .password(self.password)
            .margin(egui::Margin::ZERO)
            .desired_width(w - f32::from(pad.left) - f32::from(pad.right));
        if let Some(id) = self.id {
            edit = edit.id(id);
        }
        if let Some(ph) = self.placeholder {
            edit = edit.hint_text(egui::RichText::new(ph).color(t.faint));
        }
        let enabled = ui.is_enabled();
        let resp = egui::Frame::new()
            .fill(super::fade(t.card, enabled))
            .stroke(Stroke::new(1.0, border))
            .corner_radius(t.radius.input)
            .inner_margin(pad)
            .show(ui, |ui| {
                ui.spacing_mut().interact_size.y = row;
                ui.add(edit)
            })
            .inner;
        // a focused field stays in view, also when the on-screen keyboard takes the
        // bottom of the screen after it got the focus
        if resp.has_focus() && !ui.clip_rect().contains_rect(resp.rect) {
            resp.scroll_to_me(None);
        }
        resp
    }
}
