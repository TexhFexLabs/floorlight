//! The settings window (phase 6 plan, Task 6.1.1): one window with tabs for this device,
//! Home Assistant, the hub and its devices. Per-device values go through the host, hub-wide
//! ones through the admin messages. No hand-edit workflow is offered (SPEC §10.2).

use floorlight_protocol::theme::ThemeEntry;
use floorlight_protocol::{ConnectionState, DeviceInfo, HubSettings};

use super::devices::{DevicesAction, DevicesPanel, ShownCode};
use super::hub_settings::{HubSettingsAction, HubSettingsPanel};
use crate::I18n;
use crate::app::settings::{
    DeviceSettings, OskMode, ProcessInfo, ProcessRole, SettingsError, format_night, parse_night,
};
use crate::overlay::MarkerDensity;

/// A tab of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Device,
    HomeAssistant,
    Hub,
    Devices,
    Bundle,
    Backups,
}

impl Tab {
    /// Every tab, in the side navigation's order.
    pub const ALL: [Tab; 6] = [
        Tab::Device,
        Tab::HomeAssistant,
        Tab::Hub,
        Tab::Devices,
        Tab::Backups,
        Tab::Bundle,
    ];

    /// Only admins see this tab.
    pub fn admin_only(self) -> bool {
        self != Tab::Device
    }

    /// The Fluent key of the tab's name.
    pub fn label_key(self) -> &'static str {
        self.key()
    }

    fn key(self) -> &'static str {
        match self {
            Self::Device => "settings-tab-device",
            Self::HomeAssistant => "settings-tab-ha",
            Self::Hub => "settings-tab-hub",
            Self::Devices => "settings-tab-devices",
            Self::Bundle => "settings-tab-bundle",
            Self::Backups => "settings-tab-backups",
        }
    }
}

/// What the window asks the shell to do.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingsAction {
    /// Validate and store these device settings, then apply them.
    SaveDevice(DeviceSettings),
    Hub(HubSettingsAction),
    Devices(DevicesAction),
    /// Pick a theme file and send it to the core host.
    ImportTheme,
    /// Restart with the stored startup role and hub.
    Restart,
    /// Open the dashboards and thresholds editor.
    Dashboards,
    /// Export a bundle; credentials only with the tick.
    ExportBundle {
        with_secrets: bool,
    },
    /// Pick a bundle and preview it.
    ImportBundle,
    /// Apply the previewed bundle.
    ApplyBundle {
        with_secrets: bool,
    },
    CancelBundle,
    /// Sign in to HA with username and password (P6.2.1).
    HaLogin {
        url: String,
        username: String,
        password: String,
    },
    HaLoginMfa(String),
    /// Abandon the running sign-in (phase 6 review I2).
    HaLoginCancel,
    /// Ask the core host for the backup list.
    RefreshBackups,
    /// Restore this backup (confirmed).
    RestoreBackup(String),
}

/// The hub as a client sees it.
#[derive(Clone, Debug, PartialEq)]
pub enum HubStatus {
    /// This process is not a client of a hub.
    NotAClient,
    Reachable {
        version: Option<Box<str>>,
    },
    Unreachable(ConnectionState),
}

/// What the window shows besides its own draft.
pub struct SettingsView<'a> {
    pub info: &'a ProcessInfo,
    /// The session may change hub-wide settings.
    pub admin: bool,
    /// Paired devices exist on this core host (hub roles and clients of a hub).
    pub hub: bool,
    pub hub_settings: Option<&'a HubSettings>,
    pub hub_status: HubStatus,
    pub themes: &'a [ThemeEntry],
    pub devices: Option<&'a [DeviceInfo]>,
    pub pair_code: Option<&'a ShownCode>,
    /// The last theme import's answer (`Ok` or the error text).
    pub theme_result: Option<&'a Result<(), floorlight_protocol::Notice>>,
    pub backups: Option<&'a [floorlight_protocol::BackupEntry]>,
    pub ha_login: Option<&'a floorlight_protocol::HaLoginState>,
    /// HA refused the last MFA code and asks again.
    pub ha_login_wrong_code: bool,
    pub bundle_preview: Option<&'a floorlight_protocol::BundleDiff>,
    pub bundle_result: Option<&'a (bool, Vec<floorlight_protocol::Notice>)>,
    pub restore_error: Option<&'a floorlight_protocol::Notice>,
    /// A refused house switch (P7.6.3).
    pub house_error: Option<&'a floorlight_protocol::Notice>,
    /// The session's transport may carry credentials.
    pub secure: bool,
    /// The saved views of the house (for the default view).
    pub views: &'a [String],
    pub unix_ms: u64,
}

/// The window's state.
#[derive(Default)]
pub struct SettingsPanel {
    pub open: bool,
    pub tab: Tab,
    draft: Option<DeviceSettings>,
    /// The settings stored now (the draft is compared to it).
    stored: Option<DeviceSettings>,
    night_text: String,
    error: Option<SettingsError>,
    /// The startup role or hub changed: a restart applies them.
    pub restart_needed: bool,
    pub hub: HubSettingsPanel,
    pub devices: DevicesPanel,
    /// The bundle tab's ticks.
    export_secrets: bool,
    import_secrets: bool,
    /// The backup waiting for its restore confirmation.
    confirm_restore: Option<String>,
    /// The HA login form (P6.2.1); the password is cleared once sent.
    login_url: String,
    login_user: String,
    login_password: String,
    login_code: String,
}

impl SettingsPanel {
    /// Opens on `tab` with the device's current settings.
    pub fn open_with(&mut self, tab: Tab, current: DeviceSettings) {
        self.open = true;
        self.tab = tab;
        self.night_text = format_night(current.kiosk.night);
        self.draft = Some(current.clone());
        self.stored = Some(current);
        self.error = None;
    }

    /// The host stored `s`.
    pub fn saved(&mut self, s: DeviceSettings) {
        let before = self.stored.as_ref();
        self.restart_needed |= before
            .is_some_and(|b| b.startup_role != s.startup_role || b.startup_hub != s.startup_hub);
        self.stored = Some(s.clone());
        self.draft = Some(s);
        self.error = None;
    }

    /// Storing failed: shown under the form.
    pub fn failed(&mut self, e: SettingsError) {
        self.error = Some(e);
    }

    pub fn error(&self) -> Option<SettingsError> {
        self.error
    }

    /// Tabs this session may see.
    pub fn tabs(admin: bool, hub: bool) -> Vec<Tab> {
        let mut t = vec![Tab::Device];
        if admin {
            t.push(Tab::HomeAssistant);
            t.push(Tab::Hub);
            if hub {
                t.push(Tab::Devices);
            }
            t.push(Tab::Backups);
            t.push(Tab::Bundle);
        }
        t
    }

    /// Draws the settings as a full page body inside `root` (P8.3.1, D10; restyled in P8.6.3).
    pub fn show_page(
        &mut self,
        root: &mut egui::Ui,
        i18n: &I18n,
        v: SettingsView<'_>,
    ) -> Option<SettingsAction> {
        let tabs = Self::tabs(v.admin, v.hub);
        if !tabs.contains(&self.tab) {
            self.tab = Tab::Device;
        }
        self.hub.sync(v.hub_settings);
        let tk = crate::ds::tokens(root.ctx());
        let mut action = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(tk.bg).inner_margin(egui::Margin {
                left: 20,
                right: 20,
                top: 16,
                bottom: 16,
            }))
            .show(root, |ui| {
                ui.scope_builder(
                    egui::UiBuilder::new().scope_id(egui::Id::unique("settings-page-body")),
                    |ui| {
                        action = self.show_body(ui, i18n, &v, &tabs, None);
                    },
                );
            });
        action
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        i18n: &I18n,
        v: SettingsView<'_>,
    ) -> Option<SettingsAction> {
        if !self.open {
            return None;
        }
        let tabs = Self::tabs(v.admin, v.hub);
        if !tabs.contains(&self.tab) {
            self.tab = Tab::Device;
        }
        self.hub.sync(v.hub_settings);
        let mut action = None;
        let mut open = true;
        let screen = ctx.content_rect();
        egui::Window::new(i18n.t("settings-title"))
            .id(egui::Id::unique("settings-window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .max_width((screen.width() - 32.0).max(280.0))
            .max_height((screen.height() - 48.0).max(240.0))
            .show(ctx, |ui| {
                action = self.show_body(ui, i18n, &v, &tabs, Some(screen.height()));
            });
        if !open {
            self.open = false;
            self.devices.cancel_revoke();
        }
        action
    }

    fn show_body(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        v: &SettingsView<'_>,
        tabs: &[Tab],
        window_h: Option<f32>,
    ) -> Option<SettingsAction> {
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            for t in tabs {
                let b = egui::Button::selectable(self.tab == *t, i18n.t(t.key()))
                    .min_size(egui::vec2(44.0, 36.0));
                if ui.add(b).clicked() && self.tab != *t {
                    self.tab = *t;
                    if *t == Tab::Backups {
                        action = Some(SettingsAction::RefreshBackups);
                    }
                }
            }
        });
        ui.separator();
        let footer = self.tab == Tab::Device;
        // save and its error sit above the form: always visible, whatever scrolls
        if footer {
            if let Some(a) = self.device_footer(ui, i18n, v) {
                action = Some(a);
            }
            ui.separator();
        }
        let mut scroll = egui::ScrollArea::vertical();
        if let Some(h) = window_h {
            scroll = scroll.max_height(if footer {
                // the tabs and the footer keep their room on small screens
                (h * 0.55).min(h - 260.0).max(100.0)
            } else {
                (h - 140.0).max(120.0)
            });
        }
        scroll.show(ui, |ui| match self.tab {
            Tab::Device => self.device_tab(ui, i18n, v),
            Tab::HomeAssistant | Tab::Hub => {
                if self.tab == Tab::HomeAssistant
                    && let Some(a) = self.login_form(ui, i18n, v)
                {
                    action = Some(a);
                }
                if let Some(s) = v.hub_settings
                    && self.tab == Tab::Hub
                    && let Some(a) = super::hub_settings::house_picker(ui, i18n, s, v.house_error)
                {
                    action = Some(SettingsAction::Hub(a));
                }
                if v.hub_settings.is_none() {
                    ui.label(i18n.t("devices-loading"));
                } else if let Some(a) = self.hub.body(ui, i18n, v.themes) {
                    action = Some(SettingsAction::Hub(a));
                }
                if self.tab == Tab::Hub {
                    ui.separator();
                    if ui.button(i18n.t("settings-import-theme")).clicked() {
                        action = Some(SettingsAction::ImportTheme);
                    }
                    match v.theme_result {
                        Some(Ok(())) => {
                            ui.label(i18n.t("settings-theme-imported"));
                        }
                        Some(Err(e)) => {
                            ui.colored_label(ui.visuals().error_fg_color, i18n.notice(e));
                        }
                        None => {}
                    }
                }
            }
            Tab::Bundle => action = self.bundle_tab(ui, i18n, v),
            Tab::Backups => {
                if let Some(a) = self.backups_tab(ui, i18n, v) {
                    action = Some(a);
                }
            }
            Tab::Devices => {
                action = self
                    .devices
                    .body(
                        ui,
                        i18n,
                        v.devices,
                        v.pair_code,
                        v.unix_ms,
                        v.info.pair_base.as_deref(),
                    )
                    .map(SettingsAction::Devices);
            }
        });
        action
    }

    fn device_tab(&mut self, ui: &mut egui::Ui, i18n: &I18n, v: &SettingsView<'_>) {
        // role and hub status (owner feedback 2026-11-29)
        egui::Grid::new("settings-role")
            .num_columns(2)
            .show(ui, |ui| {
                ui.label(i18n.t("settings-role"));
                ui.label(i18n.t(v.info.role.key()));
                ui.end_row();
                if let Some(h) = &v.info.hub {
                    ui.label(i18n.t("settings-hub"));
                    ui.label(h.as_str());
                    ui.end_row();
                }
                if v.hub_status != HubStatus::NotAClient {
                    ui.label(i18n.t("settings-hub-status"));
                    let (key, color) = match &v.hub_status {
                        HubStatus::Reachable { .. } => {
                            ("settings-hub-reachable", ui.visuals().selection.bg_fill)
                        }
                        _ => ("settings-hub-unreachable", ui.visuals().error_fg_color),
                    };
                    ui.colored_label(color, i18n.t(key));
                    ui.end_row();
                }
                ui.label(i18n.t("settings-version"));
                let mut args = crate::FluentArgs::new();
                args.set("app", v.info.version);
                match &v.hub_status {
                    HubStatus::Reachable { version: Some(h) } if &**h != v.info.version => {
                        args.set("hub", h.to_string());
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            i18n.t_args("settings-version-mismatch", Some(&args)),
                        );
                    }
                    _ => {
                        ui.label(i18n.t_args("settings-version-app", Some(&args)));
                    }
                }
                ui.end_row();
            });
        ui.separator();
        let Some(d) = self.draft.as_mut() else {
            ui.label(i18n.t("devices-loading"));
            return;
        };
        egui::Grid::new("settings-device")
            .num_columns(2)
            .show(ui, |ui| {
                ui.label(i18n.t("settings-language"));
                let system = i18n.t("settings-language-system").into_owned();
                let name = |l: &str| match l {
                    "de" => "Deutsch",
                    _ => "English",
                };
                egui::ComboBox::from_id_salt("settings-language")
                    .selected_text(
                        d.language
                            .as_deref()
                            .map_or(system.clone(), |l| name(l).to_owned()),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut d.language, None, system.clone());
                        for l in crate::i18n::LANGUAGES {
                            ui.selectable_value(&mut d.language, Some(l.to_owned()), name(l));
                        }
                    });
                ui.end_row();
                ui.label(i18n.t("settings-quality"));
                let qkey =
                    |q: floorlight_render::Quality| format!("settings-quality-{}", q.as_str());
                egui::ComboBox::from_id_salt("settings-quality")
                    .selected_text(i18n.t(&qkey(d.prefs.quality)).into_owned())
                    .show_ui(ui, |ui| {
                        use floorlight_render::Quality;
                        for q in [Quality::Auto, Quality::High, Quality::Medium, Quality::Low] {
                            let label = i18n.t(&qkey(q)).into_owned();
                            ui.selectable_value(&mut d.prefs.quality, q, label);
                        }
                    });
                ui.end_row();
                ui.label(i18n.t("settings-markers"));
                egui::ComboBox::from_id_salt("settings-markers")
                    .selected_text(i18n.t(density_key(d.prefs.marker_density)))
                    .show_ui(ui, |ui| {
                        for m in [
                            MarkerDensity::All,
                            MarkerDensity::Important,
                            MarkerDensity::None,
                        ] {
                            ui.selectable_value(
                                &mut d.prefs.marker_density,
                                m,
                                i18n.t(density_key(m)),
                            );
                        }
                    });
                ui.end_row();
                ui.label(i18n.t("settings-label-distance"));
                let (lo, hi) = crate::app::host::ROOM_LABEL_DIST_RANGE_M;
                ui.add(egui::Slider::new(&mut d.prefs.room_label_dist_m, lo..=hi).suffix(" m"));
                ui.end_row();
                ui.label(i18n.t("settings-default-view"));
                let home = i18n.t("settings-default-view-home").into_owned();
                egui::ComboBox::from_id_salt("settings-default-view")
                    .selected_text(d.default_view.clone().unwrap_or_else(|| home.clone()))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut d.default_view, None, home.clone());
                        for name in v.views {
                            ui.selectable_value(
                                &mut d.default_view,
                                Some(name.clone()),
                                name.as_str(),
                            );
                        }
                    });
                ui.end_row();
                if v.info.keyring {
                    ui.label(i18n.t("settings-keyring"));
                    ui.checkbox(&mut d.keyring, i18n.t("settings-keyring-hint"));
                    ui.end_row();
                }
                ui.label(i18n.t("settings-osk"));
                egui::ComboBox::from_id_salt("settings-osk")
                    .selected_text(i18n.t(osk_key(d.osk)))
                    .show_ui(ui, |ui| {
                        for m in [OskMode::Auto, OskMode::Always, OskMode::Never] {
                            ui.selectable_value(&mut d.osk, m, i18n.t(osk_key(m)));
                        }
                    });
                ui.end_row();
            });
        if v.info.restart_supported {
            ui.separator();
            crate::style::section(ui, &i18n.t("settings-startup"));
            egui::Grid::new("settings-startup")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label(i18n.t("settings-startup-role"));
                    let current = d.startup_role.unwrap_or_default();
                    egui::ComboBox::from_id_salt("settings-startup-role")
                        .selected_text(i18n.t(current.key()))
                        .show_ui(ui, |ui| {
                            for r in [
                                ProcessRole::Standalone,
                                ProcessRole::HubApp,
                                ProcessRole::Hub,
                                ProcessRole::Client,
                            ] {
                                ui.selectable_value(&mut d.startup_role, Some(r), i18n.t(r.key()));
                            }
                        });
                    ui.end_row();
                    if d.startup_role == Some(ProcessRole::Client) {
                        ui.label(i18n.t("settings-startup-hub"));
                        let mut text = d.startup_hub.clone().unwrap_or_default();
                        if ui
                            .add(egui::TextEdit::singleline(&mut text).hint_text("server:7420")) // i18n-ok: an example value
                            .changed()
                        {
                            d.startup_hub =
                                (!text.trim().is_empty()).then(|| text.trim().to_owned());
                        }
                        ui.end_row();
                    }
                });
        }
        ui.separator();
        crate::style::section(ui, &i18n.t("settings-kiosk"));
        egui::Grid::new("settings-kiosk")
            .num_columns(2)
            .show(ui, |ui| {
                ui.label(i18n.t("settings-kiosk-home"));
                ui.add(
                    egui::DragValue::new(&mut d.kiosk.idle_home_s)
                        .range(10..=3600)
                        .suffix(" s"),
                );
                ui.end_row();
                ui.label(i18n.t("settings-kiosk-dim"));
                ui.add(
                    egui::DragValue::new(&mut d.kiosk.dim_s)
                        .range(20..=7200)
                        .suffix(" s"),
                );
                ui.end_row();
                ui.label(i18n.t("settings-kiosk-dim-level"));
                let mut pct = (d.kiosk.dim_level * 100.0).round() as u32;
                if ui
                    .add(egui::Slider::new(&mut pct, 5..=100).suffix(" %"))
                    .changed()
                {
                    d.kiosk.dim_level = pct as f32 / 100.0;
                }
                ui.end_row();
                ui.label(i18n.t("settings-kiosk-night"));
                ui.add(egui::TextEdit::singleline(&mut self.night_text).hint_text("22:00-06:00"));
                ui.end_row();
            });
    }

    fn login_form(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        v: &SettingsView<'_>,
    ) -> Option<SettingsAction> {
        use floorlight_protocol::HaLoginState;
        let mut action = None;
        crate::style::section(ui, &i18n.t("ha-login-title"));
        if !v.secure {
            ui.weak(i18n.t("ha-login-failed-insecure-transport"));
            ui.separator();
            return None;
        }
        if self.login_url.is_empty()
            && let Some(u) = v.hub_settings.and_then(|h| h.ha_url.as_deref())
        {
            self.login_url = u.to_owned();
        }
        match v.ha_login {
            Some(HaLoginState::NeedMfa { module }) => {
                let mut args = crate::FluentArgs::new();
                args.set("module", module.to_string());
                ui.label(i18n.t_args("ha-login-mfa", Some(&args)));
                if v.ha_login_wrong_code {
                    crate::style::error_label(ui, i18n.t("ha-login-failed-invalid-code"));
                }
                ui.add(egui::TextEdit::singleline(&mut self.login_code).hint_text("123456"));
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !self.login_code.trim().is_empty(),
                            egui::Button::new(i18n.t("ha-login-confirm")),
                        )
                        .clicked()
                    {
                        action = Some(SettingsAction::HaLoginMfa(std::mem::take(
                            &mut self.login_code,
                        )));
                    }
                    if ui.button(i18n.t("editor-cancel")).clicked() {
                        self.login_code.clear();
                        action = Some(SettingsAction::HaLoginCancel);
                    }
                });
            }
            state => {
                egui::Grid::new("ha-login").num_columns(2).show(ui, |ui| {
                    ui.label(i18n.t("hub-settings-ha-url"));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.login_url)
                            .hint_text("ws://homeassistant.local:8123/api/websocket"), // i18n-ok: an example value
                    );
                    ui.end_row();
                    ui.label(i18n.t("ha-login-user"));
                    ui.text_edit_singleline(&mut self.login_user);
                    ui.end_row();
                    ui.label(i18n.t("ha-login-password"));
                    ui.add(egui::TextEdit::singleline(&mut self.login_password).password(true));
                    ui.end_row();
                });
                let ready = !self.login_url.trim().is_empty()
                    && !self.login_user.trim().is_empty()
                    && !self.login_password.is_empty();
                if ui
                    .add_enabled(ready, egui::Button::new(i18n.t("ha-login-sign-in")))
                    .clicked()
                {
                    action = Some(SettingsAction::HaLogin {
                        url: self.login_url.trim().to_owned(),
                        username: self.login_user.trim().to_owned(),
                        password: std::mem::take(&mut self.login_password),
                    });
                }
                match state {
                    Some(HaLoginState::Done) => {
                        ui.label(i18n.t("ha-login-done"));
                    }
                    Some(HaLoginState::Failed { code }) => {
                        let key = format!("ha-login-failed-{code}");
                        let text = i18n.t(&key).into_owned();
                        ui.colored_label(ui.visuals().error_fg_color, text);
                    }
                    _ => {}
                }
            }
        }
        ui.weak(i18n.t("ha-login-or-token"));
        ui.separator();
        action
    }

    fn backups_tab(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        v: &SettingsView<'_>,
    ) -> Option<SettingsAction> {
        let mut action = None;
        ui.weak(i18n.t("backups-hint"));
        if let Some(e) = v.restore_error {
            crate::style::error_label(ui, i18n.notice(e));
        }
        let Some(list) = v.backups else {
            ui.label(i18n.t("devices-loading"));
            return None;
        };
        if list.is_empty() {
            ui.label(i18n.t("backups-none"));
            return None;
        }
        egui::Grid::new("backups-grid")
            .striped(true)
            .show(ui, |ui| {
                for b in list {
                    ui.label(format_utc(b.unix_ms));
                    ui.label(i18n.t(match b.kind {
                        floorlight_protocol::BackupKind::Rolling => "backups-kind-rolling",
                        floorlight_protocol::BackupKind::Daily => "backups-kind-daily",
                        floorlight_protocol::BackupKind::Migration => "backups-kind-migration",
                    }));
                    ui.weak(format!("{} KiB", b.bytes.div_ceil(1024)));
                    if self.confirm_restore.as_deref() == Some(&*b.name) {
                        if ui.button(i18n.t("backups-restore-confirm")).clicked() {
                            action = Some(SettingsAction::RestoreBackup(b.name.to_string()));
                            self.confirm_restore = None;
                        }
                        if ui.button(i18n.t("editor-cancel")).clicked() {
                            self.confirm_restore = None;
                        }
                    } else if ui.button(i18n.t("backups-restore")).clicked() {
                        self.confirm_restore = Some(b.name.to_string());
                    }
                    ui.end_row();
                }
            });
        action
    }

    fn bundle_tab(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        v: &SettingsView<'_>,
    ) -> Option<SettingsAction> {
        let mut action = None;
        crate::style::section(ui, &i18n.t("bundle-export"));
        ui.checkbox(
            &mut self.export_secrets,
            i18n.t("bundle-include-credentials"),
        );
        if self.export_secrets {
            ui.colored_label(ui.visuals().warn_fg_color, i18n.t("bundle-secrets-warning"));
            if !v.secure {
                ui.weak(i18n.t("bundle-secrets-insecure"));
            }
        }
        if ui.button(i18n.t("bundle-export-button")).clicked() {
            action = Some(SettingsAction::ExportBundle {
                with_secrets: self.export_secrets,
            });
        }
        ui.separator();
        crate::style::section(ui, &i18n.t("bundle-import"));
        match v.bundle_preview {
            None => {
                if ui.button(i18n.t("bundle-import-button")).clicked() {
                    action = Some(SettingsAction::ImportBundle);
                }
            }
            Some(d) => {
                let mut args = crate::FluentArgs::new();
                args.set("version", d.app_version.to_string());
                ui.label(i18n.t_args("bundle-from-version", Some(&args)));
                let list = |ui: &mut egui::Ui, key: &str, items: &[Box<str>]| {
                    if !items.is_empty() {
                        ui.label(i18n.t(key));
                        for it in items {
                            ui.label(format!("  • {it}"));
                        }
                    }
                };
                list(ui, "bundle-houses-new", &d.houses_new);
                list(ui, "bundle-themes-new", &d.themes_new);
                list(ui, "bundle-themes-kept", &d.themes_kept);
                list(ui, "bundle-config-changes", &d.config_changes);
                if d.has_credentials {
                    ui.checkbox(
                        &mut self.import_secrets,
                        i18n.t("bundle-include-credentials"),
                    );
                    if self.import_secrets && !v.secure {
                        ui.weak(i18n.t("bundle-secrets-insecure"));
                    }
                }
                ui.horizontal(|ui| {
                    if ui.button(i18n.t("bundle-apply")).clicked() {
                        action = Some(SettingsAction::ApplyBundle {
                            with_secrets: d.has_credentials && self.import_secrets,
                        });
                    }
                    if ui.button(i18n.t("editor-cancel")).clicked() {
                        action = Some(SettingsAction::CancelBundle);
                    }
                });
            }
        }
        if let Some((ok, notes)) = v.bundle_result {
            let color = if *ok {
                ui.visuals().text_color()
            } else {
                ui.visuals().error_fg_color
            };
            for n in notes {
                ui.colored_label(color, i18n.notice(n));
            }
        }
        action
    }

    /// Save, restart and the error: under the scrolled form, always visible.
    fn device_footer(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        v: &SettingsView<'_>,
    ) -> Option<SettingsAction> {
        let mut action = None;
        let d = self.draft.as_ref()?;
        let mut candidate = d.clone();
        let night = parse_night(&self.night_text);
        if let Ok(n) = night {
            candidate.kiosk.night = n;
        }
        let changed = self.stored.as_ref() != Some(&candidate);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(changed, egui::Button::new(i18n.t("settings-save")))
                .clicked()
            {
                match night.and_then(|_| candidate.validate()) {
                    Ok(()) => action = Some(SettingsAction::SaveDevice(candidate.clone())),
                    Err(e) => self.error = Some(e),
                }
            }
            if self.restart_needed
                && v.info.restart_supported
                && ui.button(i18n.t("settings-restart")).clicked()
            {
                action = Some(SettingsAction::Restart);
            }
        });
        if self.restart_needed {
            ui.weak(i18n.t("settings-restart-needed"));
        }
        if let Some(e) = self.error {
            ui.colored_label(ui.visuals().error_fg_color, i18n.t(e.key()));
        }
        action
    }
}

fn density_key(m: MarkerDensity) -> &'static str {
    match m {
        MarkerDensity::All => "markers-all",
        MarkerDensity::Important => "markers-important",
        MarkerDensity::None => "markers-none",
    }
}

fn osk_key(m: OskMode) -> &'static str {
    match m {
        OskMode::Auto => "settings-osk-auto",
        OskMode::Always => "settings-osk-always",
        OskMode::Never => "settings-osk-never",
    }
}

/// `YYYY-MM-DD HH:MM UTC` for Unix milliseconds (the backup list).
pub fn format_utc(unix_ms: u64) -> String {
    let s = unix_ms / 1000;
    let z = (s / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        s % 86_400 / 3600,
        s % 3600 / 60
    )
}
