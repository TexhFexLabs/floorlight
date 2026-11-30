//! The touch editor's 2D parts (P2.2.9): the edit button, the PIN pad and the PIN setup
//! dialog. They only report what the user did; the shell acts on it.

use crate::I18n;

/// What the user asked for this frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TouchRequest {
    /// The edit button: open the PIN pad.
    OpenPad,
    /// The PIN pad's OK with the entered digits.
    Submit(String),
    CancelPad,
    /// The setup dialog's Save with the new PIN.
    SetPin(String),
    CancelSetup,
}

/// Appends a digit (at most 8).
pub fn push_digit(entry: &mut String, d: char) {
    if d.is_ascii_digit() && entry.len() < 8 {
        entry.push(d);
    }
}

/// The round edit button at the bottom right of the viewer.
pub fn edit_button(
    ctx: &egui::Context,
    chrome: &mut crate::chrome::Chrome,
    i18n: &I18n,
) -> Option<TouchRequest> {
    let mut req = None;
    chrome.show(ctx, crate::chrome::Slot::BottomRight, "touch-edit", |ui| {
        let label = i18n.t("touch-edit");
        let b = crate::ds::icon::labeled(
            ui,
            crate::ds::icon::Icon::PencilRuler,
            &label,
            egui::vec2(96.0, 48.0),
        );
        if b.clicked() {
            req = Some(TouchRequest::OpenPad);
        }
    });
    req
}

/// A PIN pad with 48 px buttons (no system keyboard needed).
pub fn pin_pad(ctx: &egui::Context, i18n: &I18n, entry: &mut String) -> Option<TouchRequest> {
    let mut req = None;
    egui::Window::new(i18n.t("touch-pin-title"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.heading("•".repeat(entry.len()) + &"·".repeat(4usize.saturating_sub(entry.len())));
            let size = egui::vec2(56.0, 48.0);
            egui::Grid::new("pin-pad").show(ui, |ui| {
                for row in ["123", "456", "789"] {
                    for d in row.chars() {
                        if ui
                            .add(egui::Button::new(d.to_string()).min_size(size))
                            .clicked()
                        {
                            push_digit(entry, d);
                        }
                    }
                    ui.end_row();
                }
                if crate::ds::icon::button(ui, crate::ds::icon::Icon::Delete, size).clicked() {
                    entry.pop();
                }
                if ui.add(egui::Button::new("0").min_size(size)).clicked() {
                    push_digit(entry, '0');
                }
                if ui
                    .add(egui::Button::new(i18n.t("editor-ok")).min_size(size))
                    .clicked()
                {
                    req = Some(TouchRequest::Submit(entry.clone()));
                }
                ui.end_row();
            });
            if ui.button(i18n.t("editor-cancel")).clicked() {
                req = Some(TouchRequest::CancelPad);
            }
        });
    req
}

/// The desktop dialog that sets the touch editor PIN.
pub fn pin_setup(ctx: &egui::Context, i18n: &I18n, entry: &mut String) -> Option<TouchRequest> {
    let mut req = None;
    egui::Window::new(i18n.t("touch-pin-setup"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(i18n.t("touch-pin-rules"));
            ui.add(
                egui::TextEdit::singleline(entry)
                    .password(true)
                    .char_limit(8),
            );
            ui.horizontal(|ui| {
                if ui.button(i18n.t("touch-pin-save")).clicked() {
                    req = Some(TouchRequest::SetPin(entry.clone()));
                }
                if ui.button(i18n.t("editor-cancel")).clicked() {
                    req = Some(TouchRequest::CancelSetup);
                }
            });
        });
    req
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_only_and_at_most_eight() {
        let mut e = String::new();
        for c in "12a3456789".chars() {
            push_digit(&mut e, c);
        }
        assert_eq!(e, "12345678");
    }
}
