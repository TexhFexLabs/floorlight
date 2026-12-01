//! The touch editor's 2D parts (P2.2.9): the edit button, the PIN pad and the PIN setup
//! dialog. They only report what the user did; the shell acts on it.

use crate::I18n;
use crate::ds::icon::Icon;
use crate::ds::surfaces::Dialog;
use crate::ds::widgets::{Button, ButtonKind, Key, KeyKind, TextField};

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
        let b = Button::new(&label)
            .icon(Icon::PencilRuler)
            .kind(ButtonKind::Secondary)
            .min_width(96.0)
            .show(ui);
        if b.clicked() {
            req = Some(TouchRequest::OpenPad);
        }
    });
    req
}

/// A PIN pad key (logical px; Touch density keeps it at least 44).
pub const PAD_KEY: egui::Vec2 = egui::vec2(72.0, 52.0);
const PAD_GAP: f32 = 8.0;

/// The PIN pad dialog (tests read its rect).
fn pad_dialog(title: &str) -> Dialog<'_> {
    Dialog::new("pin-pad", title).width(3.0 * PAD_KEY.x + 2.0 * PAD_GAP)
}

/// The PIN pad's area id (tests).
pub fn pin_pad_id() -> egui::Id {
    pad_dialog("").area_id()
}

/// A modal PIN pad: entered digits as dots, 1–9, delete, 0 and OK as key caps, Cancel
/// (no system keyboard needed).
pub fn pin_pad(ctx: &egui::Context, i18n: &I18n, entry: &mut String) -> Option<TouchRequest> {
    let mut req = None;
    let title = i18n.t("touch-pin-title");
    pad_dialog(&title).show(ctx, |ui| {
        let t = crate::ds::tokens(ui.ctx());
        // the digits as dots: filled for typed ones, at least four places
        let places = entry.len().max(4);
        let (dots, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), egui::Sense::hover());
        let step = 20.0;
        let x0 = dots.center().x - step * (places as f32 - 1.0) / 2.0;
        for i in 0..places {
            let c = egui::pos2(x0 + step * i as f32, dots.center().y);
            if i < entry.len() {
                ui.painter().circle_filled(c, 5.0, t.text);
            } else {
                ui.painter()
                    .circle_stroke(c, 5.0, egui::Stroke::new(1.5, t.line2));
            }
        }
        ui.add_space(t.space[1]);
        ui.spacing_mut().item_spacing = egui::vec2(PAD_GAP, PAD_GAP);
        for row in ["123", "456", "789"] {
            ui.horizontal(|ui| {
                for d in row.chars() {
                    let label = d.to_string();
                    if Key::new(&label, PAD_KEY).show(ui).clicked() {
                        push_digit(entry, d);
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            let del = i18n.t("osk-backspace");
            if Key::icon(Icon::Delete, &del, PAD_KEY).show(ui).clicked() {
                entry.pop();
            }
            if Key::new("0", PAD_KEY).show(ui).clicked() {
                push_digit(entry, '0');
            }
            let ok = i18n.t("editor-ok");
            if Key::new(&ok, PAD_KEY)
                .kind(KeyKind::Accent)
                .show(ui)
                .clicked()
            {
                req = Some(TouchRequest::Submit(entry.clone()));
            }
        });
        ui.add_space(t.space[0]);
        let cancel = i18n.t("editor-cancel");
        if Button::new(&cancel)
            .kind(ButtonKind::Ghost)
            .min_width(ui.available_width())
            .show(ui)
            .clicked()
        {
            req = Some(TouchRequest::CancelPad);
        }
    });
    req
}

/// The desktop dialog that sets the touch editor PIN.
pub fn pin_setup(ctx: &egui::Context, i18n: &I18n, entry: &mut String) -> Option<TouchRequest> {
    let mut req = None;
    let title = i18n.t("touch-pin-setup");
    Dialog::new("pin-setup", &title).show(ctx, |ui| {
        let t = crate::ds::tokens(ui.ctx());
        ui.label(crate::ds::text::small(i18n.t("touch-pin-rules"), &t));
        if entry.len() > 8 {
            entry.truncate(8);
        }
        TextField::new(entry).password().mono().show(ui);
        ui.horizontal(|ui| {
            if Button::new(&i18n.t("touch-pin-save"))
                .kind(ButtonKind::Primary)
                .show(ui)
                .clicked()
            {
                req = Some(TouchRequest::SetPin(entry.clone()));
            }
            if Button::new(&i18n.t("editor-cancel"))
                .kind(ButtonKind::Ghost)
                .show(ui)
                .clicked()
            {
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

    #[test]
    fn pin_pad_layout_fits_800x480() {
        let ctx = egui::Context::default();
        let i18n = I18n::new("de");
        let mut entry = "12".to_owned();
        for _ in 0..3 {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 480.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                crate::style::set_density(ui.ctx(), crate::ds::Density::Touch);
                pin_pad(ui.ctx(), &i18n, &mut entry);
            });
            out.textures_delta.clear();
        }
        let r = ctx
            .memory(|m| m.area_rect(pin_pad_id()))
            .expect("pin pad area");
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 480.0));
        assert!(screen.contains_rect(r), "{r:?} leaves the 800×480 screen");
        const { assert!(PAD_KEY.x >= 44.0 && PAD_KEY.y >= 44.0) };
    }
}
