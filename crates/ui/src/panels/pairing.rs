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
        use crate::ds::text;
        use crate::ds::widgets::{Button, ButtonKind, CodeInput, TextField};
        let t = crate::ds::tokens(ctx);
        let mut action = None;
        let screen = ctx.content_rect();
        let w = 420.0_f32.min(screen.width() - 32.0);
        let h = 470.0_f32.min(screen.height() - 32.0);
        crate::ds::surfaces::GlassPanel::new("pairing")
            .rect(egui::Rect::from_center_size(
                screen.center(),
                egui::vec2(w, h),
            ))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) =
                        ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, t.radius.input, t.accent);
                    crate::ds::icon::paint(
                        ui.painter(),
                        crate::ds::icon::Icon::FlCube,
                        r.shrink(8.0),
                        t.on_accent,
                        2.0,
                    );
                    ui.add_space(t.space[2]);
                    ui.vertical(|ui| {
                        ui.label(text::title(i18n.t("pairing-title").into_owned(), &t));
                        ui.label(text::mono(address, &t).color(t.dim));
                    });
                });
                ui.add_space(t.space[3]);
                ui.label(text::eyebrow(i18n.t("pairing-compare").as_ref(), &t));
                ui.add_space(t.space[0] * 0.5);
                crate::ds::surfaces::Card::new().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(text::mono(fingerprint_lines(fingerprint), &t));
                });
                ui.add_space(t.space[3]);
                ui.label(text::eyebrow(i18n.t("pairing-code").as_ref(), &t));
                let r = CodeInput::new(&mut self.code, egui::Id::unique("pairing-code")).show(ui);
                ui.add_space(t.space[2]);
                ui.label(text::eyebrow(i18n.t("pairing-name").as_ref(), &t));
                TextField::new(&mut self.name).show(ui);
                if r.changed()
                    && self.code_digits().is_some()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                {
                    action = self.submit();
                }
                ui.add_space(t.space[3]);
                ui.horizontal(|ui| {
                    let ready = !self.busy && self.code_digits().is_some();
                    let label = i18n.t("pairing-pair");
                    if ui
                        .add_enabled_ui(ready, |ui| {
                            Button::new(&label).kind(ButtonKind::Primary).show(ui)
                        })
                        .inner
                        .clicked()
                    {
                        action = self.submit();
                    }
                    if self.busy {
                        ui.spinner();
                    }
                });
                if let Some(e) = &self.error {
                    ui.add_space(t.space[1]);
                    ui.label(text::small(e.as_str(), &t).color(t.alert));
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
