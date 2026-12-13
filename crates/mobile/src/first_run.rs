//! The iOS app's first run (ADR 0071): find the hub (address or pairing QR code), read
//! its certificate, compare and pair. The steps are a pure state machine; the app runs
//! the network calls on worker threads and feeds the results back.
//!
//! With a scanned code that carries the fingerprint, the app compares the certificate
//! itself (the QR code is the out-of-band channel, ADR 0037) and asks once, "Pair with
//! <hub>?", so a planted code cannot pair the phone silently (owner decision E8,
//! 2026-12-13); without the fingerprint the user compares it as on the desktop.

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
    /// Home Assistant's login for the hub through ingress (ADR 0072).
    HaLogin(HaForm),
    /// A scanned code's fingerprint matched the hub: one tap confirms the pairing (E8).
    ConfirmScan {
        target: HubTarget,
        fingerprint: [u8; 32],
        code: String,
    },
    /// The fingerprint and the code.
    Pair {
        target: HubTarget,
        fingerprint: [u8; 32],
        /// The fingerprint matched a scanned code.
        verified: bool,
        panel: PairingPanel,
    },
}

/// The Home Assistant login form.
#[derive(Default)]
pub struct HaForm {
    pub url: String,
    pub user: String,
    pub password: String,
    /// HA asked for a second factor; the code goes here.
    pub mfa: Option<String>,
    pub busy: bool,
    /// A message key or an error text.
    pub error: Option<String>,
}

/// What the app must do for the first run.
#[derive(Clone, PartialEq, Eq)]
pub enum Request {
    Probe(HubTarget),
    Pair {
        target: HubTarget,
        fingerprint: [u8; 32],
        code: String,
        name: String,
    },
    /// Sign in to Home Assistant (ADR 0072).
    HaLogin {
        url: String,
        user: String,
        password: String,
    },
    /// The second factor of a running HA login.
    HaMfa {
        code: String,
    },
    /// Open the QR scanner.
    Scan,
    /// Start the offline demo.
    Demo,
    /// Close the form and keep what runs (adding Home Assistant access was cancelled).
    Close,
}

// The password never reaches a log through `{:?}` (review phase-13 nit).
impl std::fmt::Debug for HaForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HaForm")
            .field("url", &self.url)
            .field("user", &self.user)
            .field("mfa", &self.mfa.is_some())
            .field("busy", &self.busy)
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Probe(t) => f.debug_tuple("Probe").field(t).finish(),
            Self::Pair { target, name, .. } => f
                .debug_struct("Pair")
                .field("target", target)
                .field("name", name)
                .finish_non_exhaustive(),
            Self::HaLogin { url, user, .. } => f
                .debug_struct("HaLogin")
                .field("url", url)
                .field("user", user)
                .finish_non_exhaustive(),
            Self::HaMfa { .. } => f.write_str("HaMfa"),
            Self::Scan => f.write_str("Scan"),
            Self::Demo => f.write_str("Demo"),
            Self::Close => f.write_str("Close"),
        }
    }
}

/// The first run's state.
#[derive(Debug)]
pub struct FirstRun {
    pub step: Step,
    device_name: String,
    /// The last scanned code (its pairing code and fingerprint).
    ticket: Option<PairingTicket>,
    /// Only Home Assistant access is being added to a running link: "Back" closes the
    /// form instead of showing the address form.
    adding: bool,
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
            adding: false,
        }
    }

    /// The first run again after the stored credentials stopped working: the address
    /// form says why (`error`: a message key; review phase-13 I3).
    pub fn lost(device_name: &str, error: &str) -> Self {
        let mut f = Self::new(device_name);
        f.step = Step::Address {
            address: String::new(),
            error: Some(error.to_owned()),
        };
        f
    }

    /// Only the Home Assistant form, to add the remote route to a device paired on the
    /// LAN (ADR 0072: a phone uses both routes).
    pub fn adding_ha(device_name: &str) -> Self {
        let mut f = Self::new(device_name);
        f.step = Step::HaLogin(HaForm::default());
        f.adding = true;
        f
    }

    /// Whether this form only adds Home Assistant access to a running link.
    pub fn is_adding(&self) -> bool {
        self.adding
    }

    /// "Back" on the Home Assistant form.
    pub fn back_from_ha(&mut self) -> Option<Request> {
        if self.adding {
            return Some(Request::Close);
        }
        self.back_to_address(None);
        None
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

    /// The QR scanner failed (camera denied, …): the address form shows why.
    pub fn scan_failed(&mut self, message: &str) {
        self.back_to_address(Some(message.to_owned()));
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
        // a verified scan asks once before it pairs (owner decision E8)
        if verified && let Some(t) = &ticket {
            self.step = Step::ConfirmScan {
                target,
                fingerprint,
                code: t.code.clone(),
            };
            return None;
        }
        let mut panel = PairingPanel::new(&self.device_name);
        if let Some(t) = &ticket {
            panel.code.clone_from(&t.code);
        }
        self.step = Step::Pair {
            target,
            fingerprint,
            verified,
            panel,
        };
        None
    }

    /// "Pair" on the confirmation of a verified scan: pairs with the scanned code. The
    /// pairing step shows while it runs (and its error, if it fails).
    pub fn confirm_scan(&mut self) -> Option<Request> {
        let Step::ConfirmScan {
            target,
            fingerprint,
            code,
        } = &self.step
        else {
            return None;
        };
        let (target, fingerprint) = (target.clone(), *fingerprint);
        let mut panel = PairingPanel::new(&self.device_name);
        panel.code.clone_from(code);
        let request = panel.submit().map(|a| Request::Pair {
            target: target.clone(),
            fingerprint,
            code: a.code,
            name: a.name,
        });
        self.step = Step::Pair {
            target,
            fingerprint,
            verified: true,
            panel,
        };
        request
    }

    /// "Cancel" on the confirmation: back to the address form, nothing paired.
    pub fn cancel_scan(&mut self) {
        if matches!(self.step, Step::ConfirmScan { .. }) {
            self.back_to_address(None);
        }
    }

    /// "Connect through Home Assistant" on the address form.
    pub fn open_ha(&mut self) {
        self.step = Step::HaLogin(HaForm::default());
    }

    /// "Sign in" on the HA form.
    pub fn submit_ha(&mut self) -> Option<Request> {
        let Step::HaLogin(f) = &mut self.step else {
            return None;
        };
        if f.busy {
            return None;
        }
        if let Some(code) = &f.mfa {
            let code = code.trim().to_owned();
            if code.is_empty() {
                return None;
            }
            f.busy = true;
            f.error = None;
            return Some(Request::HaMfa { code });
        }
        match floorlight_link::ingress::base_url(&f.url) {
            Ok(_) => {}
            Err(floorlight_link::ingress::IngressError::NotHttps) => {
                f.error = Some("ios-setup-ha-needs-https".into());
                return None;
            }
            Err(_) => {
                f.error = Some("ios-setup-ha-bad-url".into());
                return None;
            }
        }
        if f.user.trim().is_empty() || f.password.is_empty() {
            return None;
        }
        f.busy = true;
        f.error = None;
        Some(Request::HaLogin {
            url: f.url.trim().to_owned(),
            user: f.user.trim().to_owned(),
            password: f.password.clone(),
        })
    }

    /// HA asks for a second factor.
    pub fn ha_needs_mfa(&mut self) {
        if let Step::HaLogin(f) = &mut self.step {
            f.busy = false;
            f.mfa = Some(String::new());
            f.password.clear();
        }
    }

    /// The HA login failed (`error`: a message key or text).
    pub fn ha_failed(&mut self, error: String) {
        if let Step::HaLogin(f) = &mut self.step {
            f.busy = false;
            f.error = Some(error);
        }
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
            Step::Probing { target }
            | Step::Pair { target, .. }
            | Step::ConfirmScan { target, .. } => target.address(),
            Step::HaLogin(_) => String::new(),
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
        if matches!(self.step, Step::HaLogin(_)) {
            return self.ha_form(ctx, i18n);
        }
        if matches!(self.step, Step::ConfirmScan { .. }) {
            return self.confirm_form(ctx, i18n);
        }
        self.address_form(ctx, i18n, can_scan)
    }

    /// "Pair with <hub>?" after a verified scan (owner decision E8).
    fn confirm_form(&mut self, ctx: &egui::Context, i18n: &I18n) -> Option<Request> {
        use floorlight_ui::ds::text;
        use floorlight_ui::ds::widgets::{Button, ButtonKind};
        let Step::ConfirmScan { target, .. } = &self.step else {
            return None;
        };
        let t = floorlight_ui::ds::tokens(ctx);
        let mut args = floorlight_ui::FluentArgs::new();
        args.set("hub", target.host.clone());
        let title = i18n.t_args("ios-setup-confirm", Some(&args)).into_owned();
        let address = target.address();
        let (mut pair, mut cancel) = (false, false);
        floorlight_ui::ds::surfaces::Dialog::new("ios-setup-confirm", &title).show_with_footer(
            ctx,
            |ui| {
                ui.label(text::mono(address.as_str(), &t).color(t.dim));
                ui.label(text::small(i18n.t("ios-setup-verified").as_ref(), &t).color(t.ok));
            },
            |ui| {
                pair = Button::new(&i18n.t("ios-setup-pair"))
                    .kind(ButtonKind::Primary)
                    .show(ui)
                    .clicked();
                cancel = Button::new(&i18n.t("ios-setup-cancel"))
                    .kind(ButtonKind::Ghost)
                    .show(ui)
                    .clicked();
            },
        );
        if cancel {
            self.cancel_scan();
            return None;
        }
        if pair { self.confirm_scan() } else { None }
    }

    fn ha_form(&mut self, ctx: &egui::Context, i18n: &I18n) -> Option<Request> {
        use floorlight_ui::ds::icon::Icon;
        use floorlight_ui::ds::text;
        use floorlight_ui::ds::widgets::{Button, ButtonKind, TextField};
        let Step::HaLogin(f) = &mut self.step else {
            return None;
        };
        let t = floorlight_ui::ds::tokens(ctx);
        let screen = ctx.content_rect();
        let w = 420.0_f32.min(screen.width() - 32.0);
        let h = 480.0_f32.min(screen.height() - 32.0);
        let (mut submit, mut back) = (false, false);
        floorlight_ui::ds::surfaces::GlassPanel::new("ios-setup-ha")
            .rect(egui::Rect::from_center_size(
                screen.center(),
                egui::vec2(w, h),
            ))
            .show(ctx, |ui| {
                ui.label(text::title(i18n.t("ios-setup-ha").into_owned(), &t));
                ui.add_space(t.space[2]);
                ui.label(text::body(i18n.t("ios-setup-ha-intro").into_owned(), &t).color(t.dim));
                ui.add_space(t.space[3]);
                let busy = f.busy;
                ui.add_enabled_ui(!busy, |ui| {
                    if let Some(code) = &mut f.mfa {
                        ui.label(text::eyebrow(i18n.t("ios-setup-ha-mfa").as_ref(), &t));
                        TextField::new(code).mono().show(ui);
                    } else {
                        ui.label(text::eyebrow(i18n.t("ios-setup-ha-url").as_ref(), &t));
                        let hint = i18n.t("ios-setup-ha-url-hint");
                        TextField::new(&mut f.url)
                            .mono()
                            .placeholder(&hint)
                            .show(ui);
                        ui.add_space(t.space[2]);
                        ui.label(text::eyebrow(i18n.t("ios-setup-ha-user").as_ref(), &t));
                        TextField::new(&mut f.user).show(ui);
                        ui.add_space(t.space[2]);
                        ui.label(text::eyebrow(i18n.t("ios-setup-ha-password").as_ref(), &t));
                        TextField::new(&mut f.password).password().show(ui);
                    }
                });
                if let Some(e) = &f.error {
                    ui.add_space(t.space[1]);
                    ui.label(text::small(i18n.message(e), &t).color(t.alert));
                }
                ui.add_space(t.space[3]);
                ui.horizontal(|ui| {
                    let ready = !busy;
                    if ui
                        .add_enabled_ui(ready, |ui| {
                            Button::new(&i18n.t("ios-setup-ha-sign-in"))
                                .kind(ButtonKind::Primary)
                                .show(ui)
                        })
                        .inner
                        .clicked()
                    {
                        submit = true;
                    }
                    if busy {
                        ui.spinner();
                    }
                    if Button::new(&i18n.t("ios-setup-back"))
                        .icon(Icon::ChevronLeft)
                        .kind(ButtonKind::Ghost)
                        .show(ui)
                        .clicked()
                    {
                        back = true;
                    }
                });
            });
        if back {
            return self.back_from_ha();
        }
        if submit { self.submit_ha() } else { None }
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
        let mut open_ha = false;
        floorlight_ui::ds::surfaces::GlassPanel::new("ios-setup")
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
                        ui.add_space(t.space[2]);
                        if Button::new(&i18n.t("ios-setup-ha-open"))
                            .icon(Icon::House)
                            .kind(ButtonKind::Ghost)
                            .show(ui)
                            .clicked()
                        {
                            open_ha = true;
                        }
                    }
                    Step::Pair { .. } | Step::HaLogin(_) | Step::ConfirmScan { .. } => {}
                }
            });
        if submit {
            request = self.submit_address();
        }
        if open_ha {
            self.open_ha();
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

    /// Owner decision E8: a scanned code whose fingerprint matches asks once, then pairs.
    #[test]
    fn a_scanned_code_with_a_matching_fingerprint_asks_once_then_pairs() {
        let mut f = FirstRun::new("iPhone");
        let fp = "11".repeat(32);
        let r = f.scanned(&format!("https://zima:7420/pair?code=123456&fp={fp}"));
        assert_eq!(r, Some(Request::Probe(target("zima"))));
        assert_eq!(
            f.probed(Ok([0x11; 32])),
            None,
            "nothing pairs before the tap"
        );
        assert!(matches!(&f.step, Step::ConfirmScan { code, .. } if code == "123456"));
        assert_eq!(
            f.confirm_scan(),
            Some(Request::Pair {
                target: target("zima"),
                fingerprint: [0x11; 32],
                code: "123456".into(),
                name: "iPhone".into()
            })
        );
        assert!(matches!(f.step, Step::Pair { verified: true, .. }));
        assert_eq!(f.confirm_scan(), None, "only from the confirmation");
    }

    #[test]
    fn cancelling_a_verified_scan_pairs_nothing() {
        let mut f = FirstRun::new("iPhone");
        let fp = "11".repeat(32);
        f.scanned(&format!("https://zima:7420/pair?code=123456&fp={fp}"));
        f.probed(Ok([0x11; 32]));
        f.cancel_scan();
        assert!(
            matches!(&f.step, Step::Address { error: None, address } if address == "zima:7420")
        );
        assert_eq!(f.confirm_scan(), None);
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
    fn debug_output_hides_the_password() {
        let r = Request::HaLogin {
            url: "https://h".into(),
            user: "u".into(),
            password: "pw-secret".into(),
        };
        let mut f = FirstRun::new("x");
        f.open_ha();
        if let Step::HaLogin(h) = &mut f.step {
            h.password = "pw-secret".into();
        }
        let text = format!("{r:?} {f:?}");
        assert!(!text.contains("pw-secret"), "{text}");
    }

    #[test]
    fn adding_home_assistant_closes_on_back_and_a_lost_login_says_why() {
        let mut f = FirstRun::adding_ha("x");
        assert!(f.is_adding() && matches!(f.step, Step::HaLogin(_)));
        assert_eq!(f.back_from_ha(), Some(Request::Close));
        let mut f = FirstRun::new("x");
        f.open_ha();
        assert_eq!(
            f.back_from_ha(),
            None,
            "the first run goes back to the address"
        );
        assert!(matches!(f.step, Step::Address { .. }));
        let f = FirstRun::lost("x", "ios-setup-lost-access");
        assert!(matches!(
            &f.step,
            Step::Address { error: Some(e), .. } if e == "ios-setup-lost-access"
        ));
    }

    #[test]
    fn the_ha_login_checks_the_url_and_asks_for_mfa() {
        let mut f = FirstRun::new("x");
        f.open_ha();
        let Step::HaLogin(form) = &mut f.step else {
            panic!("ha step");
        };
        form.url = "homeassistant.local".into();
        form.user = "felix".into();
        form.password = "pw".into();
        assert_eq!(f.submit_ha(), None);
        assert!(
            matches!(&f.step, Step::HaLogin(h) if h.error.as_deref() == Some("ios-setup-ha-bad-url"))
        );
        // the remote route never sends the login in cleartext (review I4)
        if let Step::HaLogin(h) = &mut f.step {
            h.url = "http://192.168.1.5:8123".into();
        }
        assert_eq!(f.submit_ha(), None);
        assert!(
            matches!(&f.step, Step::HaLogin(h) if h.error.as_deref() == Some("ios-setup-ha-needs-https"))
        );
        if let Step::HaLogin(h) = &mut f.step {
            h.url = "https://ha.example.org".into();
        }
        assert_eq!(
            f.submit_ha(),
            Some(Request::HaLogin {
                url: "https://ha.example.org".into(),
                user: "felix".into(),
                password: "pw".into()
            })
        );
        assert_eq!(f.submit_ha(), None, "busy");
        f.ha_needs_mfa();
        if let Step::HaLogin(h) = &mut f.step {
            assert!(h.password.is_empty(), "the password is not kept");
            h.mfa = Some("123456".into());
        }
        assert_eq!(
            f.submit_ha(),
            Some(Request::HaMfa {
                code: "123456".into()
            })
        );
        f.ha_failed("ha-login-failed-invalid-code".into());
        assert!(matches!(&f.step, Step::HaLogin(h) if !h.busy && h.error.is_some()));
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
                Step::Pair { .. } | Step::HaLogin(_) | Step::ConfirmScan { .. } => {}
            }
        }
        assert!(matches!(f.step, Step::Pair { .. }));
        // the confirmation of a verified scan draws too
        f.scanned(&format!(
            "https://zima:7420/pair?code=654321&fp={}",
            "03".repeat(32)
        ));
        f.probed(Ok([3; 32]));
        assert!(matches!(f.step, Step::ConfirmScan { .. }));
        let mut out = ctx.run_ui(egui::RawInput::default(), |root| {
            let _ = f.show(root.ctx(), &i18n, true);
        });
        out.textures_delta.clear();
        f.open_ha();
        let mut out = ctx.run_ui(egui::RawInput::default(), |root| {
            let _ = f.show(root.ctx(), &i18n, false);
        });
        out.textures_delta.clear();
    }
}
