//! The iOS app's first run (ADR 0071): find the hub (address or pairing QR code), read
//! its certificate, compare and pair. The steps are a pure state machine; the app runs
//! the network calls on worker threads and feeds the results back.
//!
//! With a scanned code that carries the fingerprint, the app compares the certificate
//! itself and pairs without asking (the QR code is the out-of-band channel, ADR 0037);
//! without it the user compares the fingerprint as on the desktop.

use floorlight_link::hub_client::HubTarget;
use floorlight_ui::I18n;
use floorlight_ui::panels::pairing::PairingPanel;

use crate::qr::{PairingTicket, parse_authority, parse_ticket};

/// Where the first run is.
#[derive(Debug)]
pub enum Step {
    /// The address form. `error` is a message key or a network error text.
    Address {
        address: String,
        error: Option<String>,
    },
    /// Reading the hub's certificate.
    Probing { target: HubTarget },
    /// The fingerprint and the code.
    Pair {
        target: HubTarget,
        fingerprint: [u8; 32],
        /// The fingerprint matched a scanned code.
        verified: bool,
        panel: PairingPanel,
    },
}

/// What the app must do for the first run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Probe(HubTarget),
    Pair {
        target: HubTarget,
        fingerprint: [u8; 32],
        code: String,
        name: String,
    },
    /// Open the QR scanner.
    Scan,
    /// Start the offline demo.
    Demo,
}

/// The first run's state.
#[derive(Debug)]
pub struct FirstRun {
    pub step: Step,
    device_name: String,
    /// The last scanned code (its pairing code and fingerprint).
    ticket: Option<PairingTicket>,
}

impl FirstRun {
    pub fn new(device_name: &str) -> Self {
        Self {
            step: Step::Address {
                address: String::new(),
                error: None,
            },
            device_name: device_name.to_owned(),
            ticket: None,
        }
    }

    /// "Continue" on the address form.
    pub fn submit_address(&mut self) -> Option<Request> {
        let Step::Address { address, error } = &mut self.step else {
            return None;
        };
        match parse_authority(address) {
            Some(target) => {
                // a typed address drops a scanned code for another hub
                if self.ticket.as_ref().is_some_and(|t| t.target != target) {
                    self.ticket = None;
                }
                self.step = Step::Probing {
                    target: target.clone(),
                };
                Some(Request::Probe(target))
            }
            None => {
                *error = Some("ios-setup-bad-address".into());
                None
            }
        }
    }

    /// A payload from the QR scanner.
    pub fn scanned(&mut self, payload: &str) -> Option<Request> {
        let Some(ticket) = parse_ticket(payload) else {
            self.back_to_address(Some("ios-setup-bad-qr".into()));
            return None;
        };
        let target = ticket.target.clone();
        self.ticket = Some(ticket);
        self.step = Step::Probing {
            target: target.clone(),
        };
        Some(Request::Probe(target))
    }

    /// The certificate probe finished.
    pub fn probed(&mut self, result: Result<[u8; 32], String>) -> Option<Request> {
        let Step::Probing { target } = &self.step else {
            return None;
        };
        let target = target.clone();
        let fingerprint = match result {
            Ok(fp) => fp,
            Err(e) => {
                self.back_to_address(Some(e));
                return None;
            }
        };
        let ticket = self.ticket.take().filter(|t| t.target == target);
        let verified = match ticket.as_ref().and_then(|t| t.fingerprint) {
            Some(expected) if expected != fingerprint => {
                self.back_to_address(Some("ios-setup-fp-mismatch".into()));
                return None;
            }
            Some(_) => true,
            None => false,
        };
        let mut panel = PairingPanel::new(&self.device_name);
        if let Some(t) = &ticket {
            panel.code.clone_from(&t.code);
        }
        // a verified scan pairs at once
        let request = if verified {
            panel.submit().map(|a| Request::Pair {
                target: target.clone(),
                fingerprint,
                code: a.code,
                name: a.name,
            })
        } else {
            None
        };
        self.step = Step::Pair {
            target,
            fingerprint,
            verified,
            panel,
        };
        request
    }

    /// Pairing failed (pairing succeeded ends the first run in the app).
    pub fn pair_failed(&mut self, error: String) {
        if let Step::Pair { panel, .. } = &mut self.step {
            panel.failed(error);
        }
    }

    fn back_to_address(&mut self, error: Option<String>) {
        let address = match &self.step {
            Step::Address { address, .. } => address.clone(),
            Step::Probing { target } | Step::Pair { target, .. } => target.address(),
        };
        self.step = Step::Address { address, error };
    }

    /// Draws the current step. `can_scan`: the device has a camera.
    pub fn show(&mut self, ctx: &egui::Context, i18n: &I18n, can_scan: bool) -> Option<Request> {
        if let Step::Pair {
            target,
            fingerprint,
            verified,
            panel,
        } = &mut self.step
        {
            let address = target.address();
            let action = panel.show(ctx, i18n, &address, fingerprint);
            if *verified {
                note(ctx, i18n.t("ios-setup-verified").as_ref());
            }
            return action.map(|a| Request::Pair {
                target: target.clone(),
                fingerprint: *fingerprint,
                code: a.code,
                name: a.name,
            });
        }
        self.address_form(ctx, i18n, can_scan)
    }

    fn address_form(
        &mut self,
        ctx: &egui::Context,
        i18n: &I18n,
        can_scan: bool,
    ) -> Option<Request> {
        use floorlight_ui::ds::icon::Icon;
        use floorlight_ui::ds::text;
        use floorlight_ui::ds::widgets::{Button, ButtonKind, TextField};
        let t = floorlight_ui::ds::tokens(ctx);
        let screen = ctx.content_rect();
        let w = 420.0_f32.min(screen.width() - 32.0);
        let h = 440.0_f32.min(screen.height() - 32.0);
        let mut request = None;
        let mut submit = false;
        floorlight_ui::ds::surfaces::GlassPanel::new("first-run")
            .rect(egui::Rect::from_center_size(
                screen.center(),
                egui::vec2(w, h),
            ))
            .show(ctx, |ui| {
                ui.label(text::title(i18n.t("ios-setup-title").into_owned(), &t));
                ui.add_space(t.space[2]);
                ui.label(text::body(i18n.t("ios-setup-intro").into_owned(), &t).color(t.dim));
                ui.add_space(t.space[3]);
                match &mut self.step {
                    Step::Probing { target } => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(text::body(i18n.t("ios-setup-connecting").into_owned(), &t));
                        });
                        ui.label(text::mono(target.address(), &t).color(t.dim));
                    }
                    Step::Address { address, error } => {
                        if can_scan
                            && Button::new(&i18n.t("ios-setup-scan"))
                                .icon(Icon::QrCode)
                                .kind(ButtonKind::Primary)
                                .show(ui)
                                .clicked()
                        {
                            request = Some(Request::Scan);
                        }
                        ui.add_space(t.space[3]);
                        ui.label(text::eyebrow(i18n.t("ios-setup-address").as_ref(), &t));
                        let hint = i18n.t("ios-setup-address-hint");
                        let r = TextField::new(address).mono().placeholder(&hint).show(ui);
                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            submit = true;
                        }
                        if let Some(e) = error {
                            ui.add_space(t.space[1]);
                            ui.label(text::small(i18n.message(e), &t).color(t.alert));
                        }
                        ui.add_space(t.space[2]);
                        ui.horizontal(|ui| {
                            let ready = !address.trim().is_empty();
                            if ui
                                .add_enabled_ui(ready, |ui| {
                                    Button::new(&i18n.t("ios-setup-continue")).show(ui)
                                })
                                .inner
                                .clicked()
                            {
                                submit = true;
                            }
                            if Button::new(&i18n.t("ios-setup-demo"))
                                .icon(Icon::Play)
                                .kind(ButtonKind::Ghost)
                                .show(ui)
                                .clicked()
                            {
                                request = Some(Request::Demo);
                            }
                        });
                    }
                    Step::Pair { .. } => {}
                }
            });
        if submit {
            request = self.submit_address();
        }
        request
    }
}

/// A one-line note at the bottom of the screen.
fn note(ctx: &egui::Context, msg: &str) {
    use floorlight_ui::ds::text;
    let t = floorlight_ui::ds::tokens(ctx);
    egui::Area::new(egui::Id::unique("ios-setup-note"))
        .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -t.space[4]))
        .show(ctx, |ui| {
            ui.label(text::small(msg, &t).color(t.ok));
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(host: &str) -> HubTarget {
        HubTarget {
            host: host.into(),
            port: 7420,
        }
    }

    #[test]
    fn a_typed_address_probes_then_waits_for_the_code() {
        let mut f = FirstRun::new("iPhone");
        if let Step::Address { address, .. } = &mut f.step {
            *address = "zima".into();
        }
        assert_eq!(f.submit_address(), Some(Request::Probe(target("zima"))));
        assert_eq!(
            f.probed(Ok([1; 32])),
            None,
            "the user compares and types the code"
        );
        let Step::Pair {
            verified, panel, ..
        } = &mut f.step
        else {
            panic!("pair step");
        };
        assert!(!*verified);
        assert!(panel.code.is_empty());
        assert_eq!(panel.name, "iPhone");
    }

    #[test]
    fn a_bad_address_stays_on_the_form() {
        let mut f = FirstRun::new("x");
        if let Step::Address { address, .. } = &mut f.step {
            *address = "zima:port".into();
        }
        assert_eq!(f.submit_address(), None);
        assert!(
            matches!(&f.step, Step::Address { error: Some(e), .. } if e == "ios-setup-bad-address")
        );
    }

    #[test]
    fn a_scanned_code_with_a_matching_fingerprint_pairs_at_once() {
        let mut f = FirstRun::new("iPhone");
        let fp = "11".repeat(32);
        let r = f.scanned(&format!("https://zima:7420/pair?code=123456&fp={fp}"));
        assert_eq!(r, Some(Request::Probe(target("zima"))));
        assert_eq!(
            f.probed(Ok([0x11; 32])),
            Some(Request::Pair {
                target: target("zima"),
                fingerprint: [0x11; 32],
                code: "123456".into(),
                name: "iPhone".into()
            })
        );
        assert!(matches!(f.step, Step::Pair { verified: true, .. }));
    }

    #[test]
    fn a_fingerprint_mismatch_refuses_to_pair() {
        let mut f = FirstRun::new("iPhone");
        let fp = "11".repeat(32);
        f.scanned(&format!("https://zima/pair?code=123456&fp={fp}"));
        assert_eq!(f.probed(Ok([0x22; 32])), None);
        assert!(
            matches!(&f.step, Step::Address { error: Some(e), address } if e == "ios-setup-fp-mismatch" && address == "zima:7420")
        );
    }

    #[test]
    fn a_scanned_code_without_fingerprint_prefills_the_code() {
        let mut f = FirstRun::new("iPhone");
        f.scanned("https://zima:7420/pair?code=654321");
        assert_eq!(f.probed(Ok([3; 32])), None);
        let Step::Pair {
            panel, verified, ..
        } = &f.step
        else {
            panic!("pair step");
        };
        assert_eq!(panel.code, "654321");
        assert!(!*verified);
    }

    #[test]
    fn probe_errors_and_foreign_codes_return_to_the_form() {
        let mut f = FirstRun::new("x");
        f.scanned("https://zima:7420/pair?code=654321");
        f.probed(Err("cannot reach the hub".into()));
        assert!(
            matches!(&f.step, Step::Address { error: Some(e), .. } if e == "cannot reach the hub")
        );
        assert_eq!(f.scanned("https://example.org"), None);
        assert!(matches!(&f.step, Step::Address { error: Some(e), .. } if e == "ios-setup-bad-qr"));
    }

    #[test]
    fn pairing_errors_show_in_the_panel() {
        let mut f = FirstRun::new("x");
        f.scanned("https://zima:7420/pair?code=654321");
        f.probed(Ok([3; 32]));
        f.pair_failed("wrong or expired code".into());
        let Step::Pair { panel, .. } = &f.step else {
            panic!("pair step");
        };
        assert_eq!(panel.error.as_deref(), Some("wrong or expired code"));
    }

    #[test]
    fn every_step_draws_headless() {
        let ctx = egui::Context::default();
        let i18n = I18n::new("de");
        let mut f = FirstRun::new("iPhone");
        for _ in 0..3 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |root| {
                let _ = f.show(root.ctx(), &i18n, true);
            });
            out.textures_delta.clear();
            match &f.step {
                Step::Address { .. } => {
                    f.scanned("https://zima:7420/pair?code=654321");
                }
                Step::Probing { .. } => {
                    f.probed(Ok([3; 32]));
                }
                Step::Pair { .. } => {}
            }
        }
        assert!(matches!(f.step, Step::Pair { .. }));
    }
}
