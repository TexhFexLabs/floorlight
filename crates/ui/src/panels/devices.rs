//! The paired devices (P3.1.2): list, revoke with confirmation, and new pairing codes.
//! Admin only. The panel reads what the hub sent (`ServerMsg::Devices`, `PairCode`) and
//! returns what the user asked for; the host turns it into a `ClientMsg`.

use floorlight_protocol::{DeviceId, DeviceInfo, DeviceKey, DeviceKind, ProfileEntry, Role};

use crate::{FluentArgs, I18n};

/// What the user asked for this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevicesAction {
    Refresh,
    Revoke(DeviceId),
    IssueCode(Role),
    /// Open this device's profile (P10.5.4).
    Open(DeviceKey),
    /// Forget a device (confirmed; a paired one is also revoked).
    Remove(DeviceKey),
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
    /// A device removal waiting for its confirmation (P10.5.4).
    confirm_remove: Option<DeviceKey>,
    /// The QR of the shown code's pairing URL (P6.6.3).
    pub qr: crate::qr::QrCache,
    /// Last frame's copy button (tests).
    pub copy_rect: Option<egui::Rect>,
}

/// How long a pairing code is valid (the hub's 5 minutes, ADR 0037).
pub const CODE_TTL_MS: u64 = 300_000;

/// The countdown of a shown code: "m:ss" and the part of its validity left (1 → 0); `None`
/// once it expired.
pub fn countdown(code: &ShownCode, now_ms: u64) -> Option<(String, f32)> {
    let left = code.expires_ms.checked_sub(now_ms).filter(|&l| l > 0)?;
    let secs = left.div_ceil(1000);
    let part = (left as f32 / CODE_TTL_MS as f32).clamp(0.0, 1.0);
    Some((format!("{}:{:02}", secs / 60, secs % 60), part))
}

/// Milliseconds until the countdown's next whole second, while a valid code is shown;
/// `None` otherwise (no frames for it then, ADR 0047's one-frame-per-second rule).
pub fn next_tick(code: Option<&ShownCode>, now_ms: u64) -> Option<u64> {
    let left = code?.expires_ms.checked_sub(now_ms).filter(|&l| l > 0)?;
    Some(match left % 1000 {
        0 => 1000,
        r => r,
    })
}

/// After this long without being seen, an offline device shows greyed with a Remove
/// button (design §4.1; nothing is deleted on its own).
pub const STALE_MS: u64 = 90 * 86_400_000;

/// `true` for an offline device not seen for [`STALE_MS`] (P10.5.4).
pub fn is_stale(e: &ProfileEntry, now_ms: u64) -> bool {
    !e.online && now_ms.saturating_sub(e.last_seen_ms) > STALE_MS
}

/// The icon of a device kind (P10.5.4).
pub fn kind_icon(kind: DeviceKind) -> crate::ds::icon::Icon {
    use crate::ds::icon::Icon;
    match kind {
        DeviceKind::App => Icon::Monitor,
        DeviceKind::Browser => Icon::AppWindow,
        DeviceKind::HubDisplay => Icon::Server,
    }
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

    /// Every device with a profile (P10.5.4): kind, name, role, online state and last seen;
    /// a click opens its profile, a stale one can be removed. `mine` is this device.
    pub fn profiles_list(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        list: &[ProfileEntry],
        mine: Option<DeviceKey>,
        now_ms: u64,
    ) -> Option<DevicesAction> {
        use crate::ds::widgets::{Button, ButtonKind, ButtonSize};
        let t = crate::ds::tokens(ui.ctx());
        let mut action = None;
        if list.is_empty() {
            crate::ds::surfaces::EmptyState::new(
                crate::ds::icon::Icon::Smartphone,
                i18n.t("devices-none").as_ref(),
                "",
            )
            .show(ui);
            return None;
        }
        let narrow = ui.available_width() < crate::ds::layout::ROW_WRAP;
        crate::ds::surfaces::Card::new().show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (i, d) in list.iter().enumerate() {
                if i > 0 {
                    crate::ds::surfaces::Section::separator(ui);
                }
                let stale = is_stale(d, now_ms);
                let row = ui.horizontal(|ui| {
                    ui.set_min_height(t.touch(44.0));
                    if stale {
                        ui.multiply_opacity(0.5);
                    }
                    crate::ds::icon::show(ui, kind_icon(d.kind), 18.0, t.dim);
                    let mut open = false;
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.horizontal(|ui| {
                            open = ui
                                .add(
                                    egui::Label::new(crate::ds::text::body(&*d.name, &t))
                                        .sense(egui::Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked();
                            // the role next to the name: the right side keeps only the
                            // buttons, so a phone row does not overlap
                            let c = match d.role {
                                Role::Admin => t.accent,
                                Role::Controller => t.info,
                                Role::Viewer => t.dim,
                            };
                            crate::ds::surfaces::Pill::new(&i18n.t(role_key(d.role)), c).show(ui);
                            if mine == Some(d.key) {
                                crate::ds::surfaces::Pill::new(&i18n.t("devices-this"), t.dim)
                                    .show(ui);
                            }
                        });
                        let seen = if d.online {
                            i18n.t("devices-online").into_owned()
                        } else if d.last_seen_ms == 0 {
                            i18n.t("devices-never-seen").into_owned()
                        } else {
                            ago(i18n, now_ms, d.last_seen_ms)
                        };
                        let line = match &d.first_user {
                            Some(u) => {
                                let mut args = FluentArgs::new();
                                args.set("user", u.to_string());
                                format!(
                                    "{seen} · {}",
                                    i18n.t_args("devices-first-user", Some(&args))
                                )
                            }
                            None => seen,
                        };
                        ui.horizontal(|ui| {
                            crate::ds::surfaces::StatusDot::new(if d.online {
                                t.ok
                            } else {
                                t.faint
                            })
                            .show(ui);
                            ui.label(crate::ds::text::small(line, &t).color(t.dim));
                        });
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let opened = if narrow {
                            crate::ds::widgets::IconButton::new(crate::ds::icon::Icon::ChevronRight)
                                .tooltip(&i18n.t("devices-open"))
                                .show(ui)
                                .clicked()
                        } else {
                            Button::new(&i18n.t("devices-open"))
                                .kind(ButtonKind::Ghost)
                                .size(ButtonSize::S)
                                .icon(crate::ds::icon::Icon::ChevronRight)
                                .show(ui)
                                .clicked()
                        };
                        if opened {
                            open = true;
                        }
                        if stale && mine != Some(d.key) {
                            if self.confirm_remove == Some(d.key) {
                                if Button::new(&i18n.t("editor-cancel"))
                                    .kind(ButtonKind::Ghost)
                                    .size(ButtonSize::S)
                                    .show(ui)
                                    .clicked()
                                {
                                    self.confirm_remove = None;
                                }
                                if Button::new(&i18n.t("devices-remove-confirm"))
                                    .kind(ButtonKind::Danger)
                                    .size(ButtonSize::S)
                                    .show(ui)
                                    .clicked()
                                {
                                    self.confirm_remove = None;
                                    action = Some(DevicesAction::Remove(d.key));
                                }
                            } else if Button::new(&i18n.t("devices-remove"))
                                .kind(ButtonKind::Ghost)
                                .size(ButtonSize::S)
                                .show(ui)
                                .clicked()
                            {
                                self.confirm_remove = Some(d.key);
                            }
                        }
                    });
                    open
                });
                if row.inner && action.is_none() {
                    action = Some(DevicesAction::Open(d.key));
                }
            }
        });
        action
    }

    /// The pairing section alone (P10.5.4: the device list comes from the profiles).
    pub fn pairing(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        code: Option<&ShownCode>,
        now_ms: u64,
        pair_base: Option<&str>,
    ) -> Option<DevicesAction> {
        self.pairing_section(ui, i18n, code, now_ms, pair_base)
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
        // adding a device first, then the paired ones
        let pairing = self.pairing_section(ui, i18n, code, now_ms, pair_base);
        ui.add_space(t.space[4]);
        ui.label(crate::ds::text::eyebrow(&i18n.t("devices-all"), &t));
        ui.add_space(t.space[1]);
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
        if pairing.is_some() {
            action = pairing;
        }
        action
    }

    /// "Add a device" (P10.5.4 rework): a tile per role with what it may do and a button
    /// that issues a one-time code; the code shows under the tiles with its countdown and,
    /// with `pair_base`, the QR code of the pairing page next to it (P6.6.3).
    fn pairing_section(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        code: Option<&ShownCode>,
        now_ms: u64,
        pair_base: Option<&str>,
    ) -> Option<DevicesAction> {
        let t = crate::ds::tokens(ui.ctx());
        let mut action = None;
        let shown = code.and_then(|c| countdown(c, now_ms).map(|cd| (c, cd)));
        crate::ds::surfaces::Section::new(&i18n.t("devices-add")).show(ui, |ui| {
            ui.set_width(ui.available_width());
            // the head: what this does
            ui.horizontal_top(|ui| {
                badge(ui, crate::ds::icon::Icon::QrCode, t.accent);
                ui.add_space(t.space[1]);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(crate::ds::text::title(i18n.t("devices-add-title"), &t));
                    ui.label(crate::ds::text::small(i18n.t("devices-add-hint"), &t).color(t.dim));
                });
            });
            ui.add_space(t.space[3]);
            // a tile per role, as many side by side as fit
            let gap = t.space[2];
            let roles = [Role::Viewer, Role::Controller, Role::Admin];
            let avail = ui.available_width();
            // never more columns than roles: the tiles fill the row
            let n = crate::ds::layout::columns(avail, 200.0, gap)
                .0
                .min(roles.len());
            let w = (avail - gap * (n as f32 - 1.0)) / n as f32;
            for (i, chunk) in roles.chunks(n).enumerate() {
                if i > 0 {
                    ui.add_space(gap - ui.spacing().item_spacing.y);
                }
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for &role in chunk {
                        let active = shown.as_ref().is_some_and(|(c, _)| c.role == role);
                        if role_tile(ui, i18n, role, w, active, n == 1) {
                            action = Some(DevicesAction::IssueCode(role));
                        }
                    }
                });
            }
            self.copy_rect = None;
            if let Some((c, (left, part))) = shown {
                crate::ds::surfaces::Section::separator(ui);
                let qr =
                    pair_base.and_then(|base| self.qr.get(&crate::qr::pair_url(base, &c.code)));
                let wide = qr.is_some() && ui.available_width() >= 560.0;
                let mut copy_rect = None;
                let mut code_block = |ui: &mut egui::Ui| {
                    let mut args = FluentArgs::new();
                    args.set("role", i18n.t(role_key(c.role)).into_owned());
                    ui.label(crate::ds::text::eyebrow(
                        i18n.t_args("devices-code-title", Some(&args)).as_ref(),
                        &t,
                    ));
                    ui.add_space(t.space[1]);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(group_code(&c.code))
                                .font(crate::ds::text::font(crate::ds::text::Weight::Mono, 40.0))
                                .color(t.text),
                        );
                        ui.add_space(t.space[2]);
                        let copy = crate::ds::widgets::IconButton::new(crate::ds::icon::Icon::Copy)
                            .size(32.0)
                            .tooltip(i18n.t("devices-copy").as_ref())
                            .show(ui);
                        copy_rect = Some(copy.rect);
                        if copy.clicked() {
                            ui.ctx().copy_text(c.code.to_string());
                        }
                    });
                    // the expiry bar and the live mm:ss
                    ui.horizontal(|ui| {
                        let (r, _) =
                            ui.allocate_exact_size(egui::vec2(220.0, 4.0), egui::Sense::hover());
                        let p = ui.painter();
                        p.rect_filled(r, 2.0, t.line);
                        let mut fill = r;
                        fill.set_width(r.width() * part);
                        p.rect_filled(fill, 2.0, if part < 0.2 { t.warn } else { t.accent });
                        ui.add_space(t.space[1]);
                        ui.label(crate::ds::text::mono(left.clone(), &t).color(t.dim));
                    });
                    ui.add_space(t.space[1]);
                    ui.label(
                        crate::ds::text::small(i18n.t_args("devices-code-for", Some(&args)), &t)
                            .color(t.dim),
                    );
                    if let Some(fp) = &c.fingerprint {
                        ui.add_space(t.space[2]);
                        ui.label(
                            crate::ds::text::small(i18n.t("devices-fingerprint"), &t).color(t.dim),
                        );
                        ui.label(crate::ds::text::mono(fingerprint_lines(fp), &t));
                    }
                };
                let qr_block = |ui: &mut egui::Ui| {
                    if let Some(img) = qr {
                        ui.vertical(|ui| {
                            ui.label(crate::ds::text::small(i18n.t("devices-qr"), &t).color(t.dim));
                            ui.add_space(t.space[1]);
                            crate::qr::paint(ui, img, 180.0);
                        });
                    }
                };
                if wide {
                    ui.horizontal_top(|ui| {
                        let qr_w = 200.0;
                        ui.allocate_ui_with_layout(
                            egui::vec2(ui.available_width() - qr_w - t.space[4], 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            &mut code_block,
                        );
                        // the QR code flush with the card's right edge
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), qr_block);
                    });
                } else {
                    code_block(ui);
                    ui.add_space(t.space[3]);
                    qr_block(ui);
                }
                self.copy_rect = copy_rect;
                if let Some(ms) = next_tick(Some(c), now_ms) {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(ms));
                }
            }
        });
        action
    }
}

/// An icon on a tinted rounded square (the head of "Add a device", the role tiles).
fn badge(ui: &mut egui::Ui, icon: crate::ds::icon::Icon, c: egui::Color32) {
    let t = crate::ds::tokens(ui.ctx());
    let (r, _) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(r, t.radius.input, c.gamma_multiply(0.16));
    let inner = egui::Rect::from_center_size(r.center(), egui::vec2(18.0, 18.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    crate::ds::icon::show(&mut child, icon, 18.0, c);
}

/// A role's tile: icon, name, what the role may do and "Create code"; `active` while a
/// code for this role is shown. `true` when the button was clicked.
fn role_tile(
    ui: &mut egui::Ui,
    i18n: &I18n,
    role: Role,
    w: f32,
    active: bool,
    compact: bool,
) -> bool {
    use crate::ds::widgets::{Button, ButtonKind, ButtonSize};
    let t = crate::ds::tokens(ui.ctx());
    let (icon, c, hint) = match role {
        Role::Viewer => (
            crate::ds::icon::Icon::Eye,
            t.dim,
            "devices-role-viewer-hint",
        ),
        Role::Controller => (
            crate::ds::icon::Icon::SlidersHorizontal,
            t.info,
            "devices-role-controller-hint",
        ),
        Role::Admin => (
            crate::ds::icon::Icon::ShieldCheck,
            t.accent,
            "devices-role-admin-hint",
        ),
    };
    let pad = t.space[3];
    let mut clicked = false;
    egui::Frame::new()
        .fill(t.bg)
        .stroke(egui::Stroke::new(
            1.0,
            if active { t.accent } else { t.line },
        ))
        .corner_radius(t.radius.input)
        .inner_margin(pad)
        .show(ui, |ui| {
            let label = if active {
                i18n.t("devices-code-again")
            } else {
                i18n.t("devices-create-code")
            };
            let button = |ui: &mut egui::Ui| {
                Button::new(&label)
                    .icon(crate::ds::icon::Icon::Plus)
                    .kind(if active {
                        ButtonKind::Secondary
                    } else {
                        ButtonKind::Primary
                    })
                    .size(ButtonSize::M)
                    .show(ui)
                    .clicked()
            };
            if compact {
                // one column (a phone): the icon beside the text, the button under it
                ui.horizontal_top(|ui| {
                    ui.set_width(w - 2.0 * pad - 2.0);
                    badge(ui, icon, c);
                    ui.add_space(t.space[1]);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = t.space[0];
                        ui.label(crate::ds::text::body(i18n.t(role_key(role)), &t));
                        ui.label(crate::ds::text::small(i18n.t(hint), &t).color(t.dim));
                        ui.add_space(t.space[1]);
                        clicked = button(ui);
                    });
                });
                return;
            }
            // the tiles sit in a row; the tile's content stacks
            ui.vertical(|ui| {
                ui.set_width(w - 2.0 * pad - 2.0);
                ui.spacing_mut().item_spacing.y = t.space[0];
                badge(ui, icon, c);
                ui.add_space(t.space[1]);
                ui.label(crate::ds::text::body(i18n.t(role_key(role)), &t));
                // three lines for every hint, so the buttons line up
                let (r, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), (t.size.small * 1.35 * 3.0).ceil()),
                    egui::Sense::hover(),
                );
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(r)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                child.label(crate::ds::text::small(i18n.t(hint), &t).color(t.dim));
                ui.add_space(t.space[1]);
                clicked = button(ui);
            });
        });
    clicked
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

    /// P8.12.3: one UI frame per second, only while a valid code is shown; the frame lands
    /// on the next whole second of the countdown.
    #[test]
    fn countdown_ticks_only_while_code_shown() {
        let code = ShownCode {
            code: "123456".into(),
            role: Role::Viewer,
            expires_ms: 300_000,
            fingerprint: None,
        };
        assert_eq!(countdown(&code, 0), Some(("5:00".to_owned(), 1.0)));
        let (text, left) = countdown(&code, 61_500).unwrap();
        assert_eq!(text, "3:59");
        assert!((left - 238.5 / 300.0).abs() < 1e-4);
        assert_eq!(countdown(&code, 300_000), None, "expired");
        assert_eq!(next_tick(Some(&code), 61_500), Some(500));
        assert_eq!(next_tick(Some(&code), 61_000), Some(1_000));
        assert_eq!(next_tick(Some(&code), 299_999), Some(1));
        assert_eq!(
            next_tick(Some(&code), 300_000),
            None,
            "no tick after expiry"
        );
        assert_eq!(next_tick(None, 0), None, "no tick without a code");
    }

    /// P8.12.3: the copy button puts the bare code on the clipboard.
    #[test]
    fn copy_puts_code_on_clipboard() {
        let ctx = egui::Context::default();
        let t = crate::ds::Tokens::fallback();
        crate::ds::apply(&ctx, &t, egui::Visuals::dark());
        let i18n = I18n::new("en");
        let mut p = DevicesPanel::default();
        let code = ShownCode {
            code: "123456".into(),
            role: Role::Admin,
            expires_ms: 300_000,
            fingerprint: None,
        };
        let frame = |events: Vec<egui::Event>, p: &mut DevicesPanel| {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 900.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                p.body(ui, &i18n, Some(&[]), Some(&code), 1_000, None);
            });
            out.textures_delta.clear();
            out.platform_output
        };
        frame(vec![], &mut p);
        let at = p.copy_rect.expect("copy button shown").center();
        frame(vec![egui::Event::PointerMoved(at)], &mut p);
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![press(true)], &mut p);
        let out = frame(vec![press(false)], &mut p);
        assert!(
            out.commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(s) if s == "123456")),
            "{:?}",
            out.commands
        );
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
