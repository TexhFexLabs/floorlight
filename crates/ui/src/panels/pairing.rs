//! First-run pairing of a native client (P3.2.1, ADR 0037): the hub's certificate
//! fingerprint, which the user compares with the hub's screen or log, and the 6-digit code.

use crate::I18n;
use crate::panels::devices::fingerprint_lines;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairingAction {
    pub code: String,
    pub name: String,
}

#[derive(Debug)]
pub struct PairingPanel {
    pub code: String,
    pub name: String,
    /// A pairing request is running.
    pub busy: bool,
    /// The last failure, shown under the form.
    pub error: Option<String>,
}

impl PairingPanel {
    pub fn new(default_name: &str) -> Self {
        Self {
            code: String::new(),
            name: default_name.into(),
            busy: false,
            error: None,
        }
    }

    /// Six digits (spaces allowed, as in "123 456").
    pub fn code_digits(&self) -> Option<String> {
        let d: String = self.code.chars().filter(|c| !c.is_whitespace()).collect();
        (d.len() == 6 && d.bytes().all(|b| b.is_ascii_digit())).then_some(d)
    }

    /// Starts a request: the action to run, and the panel waits for its result.
    pub fn submit(&mut self) -> Option<PairingAction> {
        if self.busy {
            return None;
        }
        let code = self.code_digits()?;
        self.busy = true;
        self.error = None;
        Some(PairingAction {
            code,
            name: self.name.trim().to_string(),
        })
    }

    /// The request failed; the user may try again.
    pub fn failed(&mut self, error: String) {
        self.busy = false;
        self.error = Some(error);
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        i18n: &I18n,
        address: &str,
        fingerprint: &[u8; 32],
    ) -> Option<PairingAction> {
        let mut action = None;
        egui::Window::new(i18n.t("pairing-title"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(address);
                ui.add_space(4.0);
                ui.label(i18n.t("pairing-compare"));
                ui.monospace(fingerprint_lines(fingerprint));
                ui.add_space(8.0);
                egui::Grid::new("pairing-grid").show(ui, |ui| {
                    ui.label(i18n.t("pairing-code"));
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.code)
                            .char_limit(7)
                            .desired_width(120.0),
                    );
                    ui.end_row();
                    ui.label(i18n.t("pairing-name"));
                    ui.text_edit_singleline(&mut self.name);
                    ui.end_row();
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        action = self.submit();
                    }
                });
                ui.horizontal(|ui| {
                    let ready = !self.busy && self.code_digits().is_some();
                    if ui
                        .add_enabled(ready, egui::Button::new(i18n.t("pairing-pair")))
                        .clicked()
                    {
                        action = self.submit();
                    }
                    if self.busy {
                        ui.spinner();
                    }
                });
                if let Some(e) = &self.error {
                    ui.colored_label(egui::Color32::from_rgb(255, 120, 100), e);
                }
            });
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_needs_six_digits_and_one_request_at_a_time() {
        let mut p = PairingPanel::new("Mac");
        p.code = "12345".into();
        assert_eq!(p.submit(), None);
        p.code = "123 456".into();
        assert_eq!(
            p.submit(),
            Some(PairingAction {
                code: "123456".into(),
                name: "Mac".into()
            })
        );
        assert_eq!(p.submit(), None, "busy");
        p.failed("wrong or expired code".into());
        assert!(!p.busy && p.error.is_some());
        assert!(p.submit().is_some());
    }

    #[test]
    fn window_runs_headless() {
        let ctx = egui::Context::default();
        let i18n = I18n::new("en");
        let mut p = PairingPanel::new("Mac");
        let mut out = ctx.run_ui(egui::RawInput::default(), |root| {
            assert_eq!(p.show(root.ctx(), &i18n, "zima:7420", &[0xab; 32]), None);
        });
        // no GPU here: the font atlas upload is dropped on purpose
        out.textures_delta.clear();
    }
}
