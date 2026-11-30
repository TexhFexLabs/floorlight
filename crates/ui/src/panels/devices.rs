//! The paired devices (P3.1.2): list, revoke with confirmation, and new pairing codes.
//! Admin only. The panel reads what the hub sent (`ServerMsg::Devices`, `PairCode`) and
//! returns what the user asked for; the host turns it into a `ClientMsg`.

use floorlight_protocol::{DeviceId, DeviceInfo, Role};

use crate::{FluentArgs, I18n};

/// What the user asked for this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevicesAction {
    Refresh,
    Revoke(DeviceId),
    IssueCode(Role),
}

/// A pairing code to show large.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownCode {
    pub code: Box<str>,
    pub role: Role,
    /// Unix milliseconds.
    pub expires_ms: u64,
    /// The hub certificate, for native clients to compare (ADR 0037).
    pub fingerprint: Option<[u8; 32]>,
}

#[derive(Debug, Default)]
pub struct DevicesPanel {
    pub open: bool,
    /// A revoke waiting for its confirmation.
    confirm: Option<DeviceId>,
    /// The QR of the shown code's pairing URL (P6.6.3).
    pub qr: crate::qr::QrCache,
}

/// The role's label key.
pub fn role_key(role: Role) -> &'static str {
    match role {
        Role::Viewer => "role-viewer",
        Role::Controller => "role-controller",
        Role::Admin => "role-admin",
    }
}

/// "just now", "5 min ago", "3 h ago", "2 days ago".
pub fn ago(i18n: &I18n, now_ms: u64, then_ms: u64) -> String {
    let min = now_ms.saturating_sub(then_ms) / 60_000;
    let (key, n) = match min {
        0 => ("devices-just-now", 0),
        1..=59 => ("devices-min-ago", min),
        60..=2879 => ("devices-h-ago", min / 60),
        _ => ("devices-days-ago", min / 1440),
    };
    let mut args = FluentArgs::new();
    args.set("n", n);
    i18n.t_args(key, Some(&args)).into_owned()
}

/// The fingerprint as `AB12 CD34 …` in two lines of eight groups (ADR 0037).
pub fn fingerprint_lines(fp: &[u8; 32]) -> String {
    let groups: Vec<String> = fp
        .chunks(2)
        .map(|c| format!("{:02X}{:02X}", c[0], c[1]))
        .collect();
    format!("{}\n{}", groups[..8].join(" "), groups[8..].join(" "))
}

/// "123 456": a 6-digit code in two groups.
pub fn group_code(code: &str) -> String {
    if code.len() == 6 && code.is_ascii() {
        format!("{} {}", &code[..3], &code[3..])
    } else {
        code.to_string()
    }
}

impl DevicesPanel {
    /// Opens the panel; the caller fetches the list (`Refresh`).
    pub fn open(&mut self) -> DevicesAction {
        self.open = true;
        self.confirm = None;
        DevicesAction::Refresh
    }

    pub fn ask_revoke(&mut self, id: DeviceId) {
        self.confirm = Some(id);
    }

    /// Confirms the pending revoke.
    pub fn confirm_revoke(&mut self) -> Option<DevicesAction> {
        self.confirm.take().map(DevicesAction::Revoke)
    }

    pub fn cancel_revoke(&mut self) {
        self.confirm = None;
    }

    pub fn confirming(&self) -> Option<DeviceId> {
        self.confirm
    }

    /// Draws the window. `now_ms` is Unix time (for "last seen" and the code's validity).
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        i18n: &I18n,
        devices: Option<&[DeviceInfo]>,
        code: Option<&ShownCode>,
        now_ms: u64,
    ) -> Option<DevicesAction> {
        if !self.open {
            return None;
        }
        let mut action = None;
        let mut open = true;
        egui::Window::new(i18n.t("devices-title"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                action = self.body(ui, i18n, devices, code, now_ms, None);
            });
        if !open {
            self.open = false;
            self.confirm = None;
        }
        action
    }

    /// The panel's content, embedded in the settings window (P6.1.1). With `pair_base`
    /// a fresh code is also shown as a QR code of the pairing page (P6.6.3).
    pub fn body(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        devices: Option<&[DeviceInfo]>,
        code: Option<&ShownCode>,
        now_ms: u64,
        pair_base: Option<&str>,
    ) -> Option<DevicesAction> {
        use crate::ds::widgets::{Button, ButtonKind, ButtonSize};
        let t = crate::ds::tokens(ui.ctx());
        let mut action = None;
        match devices {
            None => {
                ui.label(
                    crate::ds::text::small(i18n.t("devices-loading").as_ref(), &t).color(t.dim),
                );
            }
            Some([]) => {
                crate::ds::surfaces::EmptyState::new(
                    crate::ds::icon::Icon::Smartphone,
                    i18n.t("devices-none").as_ref(),
                    "",
                )
                .show(ui);
            }
            Some(list) => {
                crate::ds::surfaces::Card::new().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for (i, d) in list.iter().enumerate() {
                        if i > 0 {
                            crate::ds::surfaces::Section::separator(ui);
                        }
                        ui.horizontal(|ui| {
                            ui.set_min_height(t.touch(40.0));
                            crate::ds::icon::show(
                                ui,
                                crate::ds::icon::Icon::Smartphone,
                                16.0,
                                t.dim,
                            );
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(crate::ds::text::body(&*d.name, &t));
                                ui.label(
                                    crate::ds::text::small(ago(i18n, now_ms, d.last_seen_ms), &t)
                                        .color(t.dim),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if self.confirm == Some(d.id) {
                                        if Button::new(&i18n.t("editor-cancel"))
                                            .kind(ButtonKind::Ghost)
                                            .size(ButtonSize::S)
                                            .show(ui)
                                            .clicked()
                                        {
                                            self.cancel_revoke();
                                        }
                                        if Button::new(&i18n.t("devices-revoke-confirm"))
                                            .kind(ButtonKind::Danger)
                                            .size(ButtonSize::S)
                                            .show(ui)
                                            .clicked()
                                        {
                                            action = self.confirm_revoke();
                                        }
                                    } else if Button::new(&i18n.t("devices-revoke"))
                                        .kind(ButtonKind::Ghost)
                                        .size(ButtonSize::S)
                                        .show(ui)
                                        .clicked()
                                    {
                                        self.ask_revoke(d.id);
                                    }
                                    let c = match d.role {
                                        Role::Admin => t.accent,
                                        Role::Controller => t.info,
                                        Role::Viewer => t.dim,
                                    };
                                    crate::ds::surfaces::Pill::new(&i18n.t(role_key(d.role)), c)
                                        .show(ui);
                                },
                            );
                        });
                    }
                });
            }
        }
        ui.add_space(t.space[4]);
        crate::ds::surfaces::Section::new(&i18n.t("devices-new-code")).show(ui, |ui| {
            ui.horizontal(|ui| {
                for role in [Role::Viewer, Role::Controller, Role::Admin] {
                    if Button::new(&i18n.t(role_key(role)))
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::S)
                        .show(ui)
                        .clicked()
                    {
                        action = Some(DevicesAction::IssueCode(role));
                    }
                }
            });
            if let Some(c) = code.filter(|c| c.expires_ms > now_ms) {
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(group_code(&c.code))
                        .font(crate::ds::text::font(crate::ds::text::Weight::Mono, 40.0))
                        .color(t.text),
                );
                let mut args = FluentArgs::new();
                args.set("role", i18n.t(role_key(c.role)).into_owned());
                args.set("min", c.expires_ms.saturating_sub(now_ms).div_ceil(60_000));
                ui.label(
                    crate::ds::text::small(
                        i18n.t_args("devices-code-valid", Some(&args)).as_ref(),
                        &t,
                    )
                    .color(t.dim),
                );
                if let Some(base) = pair_base
                    && let Some(img) = self.qr.get(&crate::qr::pair_url(base, &c.code))
                {
                    ui.add_space(8.0);
                    ui.label(crate::ds::text::eyebrow(i18n.t("devices-qr").as_ref(), &t));
                    crate::qr::paint(ui, img, 240.0);
                }
                if let Some(fp) = &c.fingerprint {
                    ui.label(crate::ds::text::eyebrow(
                        i18n.t("devices-fingerprint").as_ref(),
                        &t,
                    ));
                    ui.label(crate::ds::text::mono(fingerprint_lines(fp), &t));
                }
            }
        });
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revoke_needs_a_confirmation() {
        let mut p = DevicesPanel::default();
        assert_eq!(p.open(), DevicesAction::Refresh);
        assert_eq!(p.confirm_revoke(), None, "nothing asked yet");
        p.ask_revoke(DeviceId(3));
        assert_eq!(p.confirming(), Some(DeviceId(3)));
        p.cancel_revoke();
        assert_eq!(p.confirm_revoke(), None);
        p.ask_revoke(DeviceId(4));
        assert_eq!(p.confirm_revoke(), Some(DevicesAction::Revoke(DeviceId(4))));
        assert_eq!(p.confirming(), None);
    }

    #[test]
    fn labels() {
        let i18n = I18n::new("en");
        assert_eq!(ago(&i18n, 100_000, 90_000), "just now");
        assert!(ago(&i18n, 10 * 60_000, 0).contains('1'));
        assert!(ago(&i18n, 3 * 3_600_000, 0).contains('3'));
        assert!(ago(&i18n, 5 * 86_400_000, 0).contains('5'));
        assert_eq!(group_code("012345"), "012 345");
        assert_eq!(group_code("12"), "12");
        let fp = fingerprint_lines(&[0xab; 32]);
        assert_eq!(fp.lines().count(), 2);
        assert!(fp.starts_with("ABAB ABAB "));
    }

    #[test]
    fn window_runs_headless() {
        let ctx = egui::Context::default();
        let i18n = I18n::new("de");
        let mut p = DevicesPanel::default();
        p.open();
        let list = [DeviceInfo {
            id: DeviceId(1),
            name: "Mac".into(),
            role: Role::Admin,
            paired_ms: 0,
            last_seen_ms: 0,
        }];
        let code = ShownCode {
            code: "123456".into(),
            role: Role::Viewer,
            expires_ms: 300_000,
            fingerprint: Some([0xab; 32]),
        };
        let mut out = ctx.run_ui(egui::RawInput::default(), |root| {
            assert_eq!(p.show(root.ctx(), &i18n, Some(&list), Some(&code), 1), None);
        });
        // no GPU here: the font atlas upload is dropped on purpose
        out.textures_delta.clear();
        assert!(p.open);
    }
}
