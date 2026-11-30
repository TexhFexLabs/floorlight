//! Hub-wide settings (P3.1.5): the HA URL, theme, port and web client. Admin only. The
//! token itself never reaches a client; the panel only shows whether one is stored.
//! P6.1.1 folds this into the settings UI.

use floorlight_protocol::HubSettings;
use floorlight_protocol::theme::{ThemeEntry, ThemeMode};

use crate::I18n;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HubSettingsAction {
    Refresh,
    Save(HubSettings),
    /// Store the HA URL and token on the core host (P3.1.6).
    SetCredentials {
        url: String,
        token: String,
    },
    /// Serve another house of the houses folder, by file stem (P7.6.3).
    SelectHouse(String),
}

/// The editable copy of the settings.
#[derive(Clone, Debug, Default, PartialEq)]
struct Draft {
    ha_url: String,
    /// The theme mode and the picked dark and light themes (P5.3.1; `None`: built-in).
    mode: ThemeMode,
    theme_dark: Option<String>,
    theme_light: Option<String>,
    port: String,
    web: bool,
    /// A new HA token being typed (never filled from the hub: it never sends it).
    token: String,
    /// The alert thresholds (P8.6.3); `f32` for the steppers.
    open_min: f32,
    unavailable_min: f32,
    battery_pct: f32,
}

impl Draft {
    fn of(s: &HubSettings) -> Self {
        Self {
            ha_url: s.ha_url.as_deref().unwrap_or_default().into(),
            mode: ThemeMode::parse(s.theme.as_deref()),
            theme_dark: s.theme_dark.as_deref().map(Into::into),
            theme_light: s.theme_light.as_deref().map(Into::into),
            port: s.port.to_string(),
            web: s.web,
            token: String::new(),
            open_min: s.alerts.open_min as f32,
            unavailable_min: s.alerts.unavailable_min as f32,
            battery_pct: s.alerts.battery_pct as f32,
        }
    }

    /// The settings to send; `None` while the port is not a number.
    fn to_settings(&self, base: &HubSettings) -> Option<HubSettings> {
        // an unchanged mode keeps the stored text (`None` and "auto" both mean Auto)
        let theme = if ThemeMode::parse(base.theme.as_deref()) == self.mode {
            base.theme.clone()
        } else {
            Some(self.mode.as_str().into())
        };
        Some(HubSettings {
            // the URL changes only together with the token (`SetCredentials`, review I1)
            ha_url: base.ha_url.clone(),
            theme,
            theme_dark: self.theme_dark.as_deref().map(Into::into),
            theme_light: self.theme_light.as_deref().map(Into::into),
            port: self.port.trim().parse().ok().filter(|&p| p != 0)?,
            web: self.web,
            has_token: base.has_token,
            credentials_allowed: base.credentials_allowed,
            // read-only: `ClientMsg::SelectHouse` switches the house (P7.6.3)
            house: base.house.clone(),
            houses: base.houses.clone(),
            alerts: floorlight_protocol::AlertThresholds {
                open_min: self.open_min.round() as u32,
                unavailable_min: self.unavailable_min.round() as u32,
                battery_pct: self.battery_pct.round() as u32,
            },
        })
    }
}

#[derive(Debug, Default)]
pub struct HubSettingsPanel {
    pub open: bool,
    draft: Option<Draft>,
    /// The settings the draft was made from (a new answer resets the draft).
    base: Option<HubSettings>,
}

impl HubSettingsPanel {
    pub fn open(&mut self) -> HubSettingsAction {
        self.open = true;
        self.draft = None;
        self.base = None;
        HubSettingsAction::Refresh
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        i18n: &I18n,
        current: Option<&HubSettings>,
        themes: &[ThemeEntry],
    ) -> Option<HubSettingsAction> {
        if !self.open {
            return None;
        }
        self.sync(current);
        let mut action = None;
        let mut open = true;
        egui::Window::new(i18n.t("hub-settings-title"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                action = self.body(ui, i18n, themes);
            });
        if !open {
            self.open = false;
        }
        action
    }

    /// Takes a new answer from the core host (a new base resets the draft).
    pub fn sync(&mut self, current: Option<&HubSettings>) {
        if let Some(c) = current
            && self.base.as_ref() != Some(c)
        {
            self.base = Some(c.clone());
            self.draft = Some(Draft::of(c));
        }
    }

    /// The panel's content, embedded in the settings window (P6.1.1); call
    /// [`HubSettingsPanel::sync`] first.
    pub fn body(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        themes: &[ThemeEntry],
    ) -> Option<HubSettingsAction> {
        let mut action = None;
        let (Some(d), Some(base)) = (self.draft.as_mut(), self.base.as_ref()) else {
            ui.label(i18n.t("devices-loading"));
            return None;
        };
        egui::Grid::new("hub-settings-grid").show(ui, |ui| {
            ui.label(i18n.t("hub-settings-ha-url"));
            ui.text_edit_singleline(&mut d.ha_url);
            ui.end_row();
            ui.label(i18n.t("hub-settings-token"));
            ui.label(i18n.t(if base.has_token {
                "hub-settings-token-stored"
            } else {
                "hub-settings-token-missing"
            }));
            ui.end_row();
            ui.label(i18n.t("hub-settings-theme-mode"));
            egui::ComboBox::from_id_salt("hub-theme-mode")
                .selected_text(i18n.t(mode_key(d.mode)))
                .show_ui(ui, |ui| {
                    for m in [ThemeMode::Auto, ThemeMode::Dark, ThemeMode::Light] {
                        ui.selectable_value(&mut d.mode, m, i18n.t(mode_key(m)));
                    }
                });
            ui.end_row();
            for (key, pick, salt, dark) in [
                (
                    "hub-settings-theme-dark",
                    &mut d.theme_dark,
                    "hub-theme-dark",
                    true,
                ),
                (
                    "hub-settings-theme-light",
                    &mut d.theme_light,
                    "hub-theme-light",
                    false,
                ),
            ] {
                ui.label(i18n.t(key));
                theme_picker(ui, salt, pick, themes, dark, i18n);
                ui.end_row();
            }
            ui.label(i18n.t("hub-settings-port"));
            ui.text_edit_singleline(&mut d.port);
            ui.end_row();
            ui.label(i18n.t("hub-settings-web"));
            ui.checkbox(&mut d.web, "");
            ui.end_row();
        });
        ui.weak(i18n.t("hub-settings-port-hint"));
        ui.separator();
        if base.credentials_allowed {
            ui.horizontal(|ui| {
                ui.label(i18n.t("hub-settings-new-token"));
                ui.add(egui::TextEdit::singleline(&mut d.token).password(true));
                let ready = !d.token.trim().is_empty() && !d.ha_url.trim().is_empty();
                if ui
                    .add_enabled(ready, egui::Button::new(i18n.t("hub-settings-store-token")))
                    .clicked()
                {
                    action = Some(HubSettingsAction::SetCredentials {
                        url: d.ha_url.trim().into(),
                        token: std::mem::take(&mut d.token),
                    });
                }
            });
        } else {
            crate::style::warn_label(ui, i18n.t("hub-settings-insecure"));
        }
        // the alert thresholds (P8.6.3, ADR 0043); the hub tab is admin-only
        ui.add_space(12.0);
        crate::ds::surfaces::Section::new(&i18n.t("hub-settings-alerts")).show(ui, |ui| {
            use crate::ds::layout::row;
            use crate::ds::widgets::Stepper;
            let mins = |v: f32| format!("{v:.0} min");
            let pct = |v: f32| format!("{v:.0} %");
            row(ui, &i18n.t("hub-settings-alert-open"), None, |ui| {
                Stepper::new(&mut d.open_min, 1.0, 1.0..=1440.0, &mins).show(ui);
            });
            crate::ds::surfaces::Section::separator(ui);
            row(ui, &i18n.t("hub-settings-alert-unavailable"), None, |ui| {
                Stepper::new(&mut d.unavailable_min, 1.0, 1.0..=1440.0, &mins).show(ui);
            });
            crate::ds::surfaces::Section::separator(ui);
            row(ui, &i18n.t("hub-settings-alert-battery"), None, |ui| {
                Stepper::new(&mut d.battery_pct, 5.0, 5.0..=100.0, &pct).show(ui);
            });
        });
        ui.add_space(8.0);
        let settings = d.to_settings(base);
        ui.horizontal(|ui| {
            let changed = settings.as_ref() != Some(base);
            if ui
                .add_enabled(
                    settings.is_some() && changed,
                    egui::Button::new(i18n.t("hub-settings-save")),
                )
                .clicked()
            {
                action = settings.clone().map(HubSettingsAction::Save);
            }
            if settings.is_none() {
                crate::style::error_label(ui, i18n.t("hub-settings-bad-port"));
            }
        });
        action
    }
}

/// The active house (P7.6.3): a combo of the houses folder; picking another one asks the
/// core host to serve it. `error` is the last refused switch.
pub fn house_picker(
    ui: &mut egui::Ui,
    i18n: &I18n,
    s: &HubSettings,
    error: Option<&floorlight_protocol::Notice>,
) -> Option<HubSettingsAction> {
    let mut action = None;
    ui.horizontal(|ui| {
        ui.label(i18n.t("hub-settings-house"));
        let shown = s.house.as_deref().map_or_else(
            || i18n.t("hub-settings-house-other").to_string(),
            Into::into,
        );
        egui::ComboBox::from_id_salt("hub-house")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for h in &s.houses {
                    let active = s.house.as_deref() == Some(&**h);
                    if ui.selectable_label(active, &**h).clicked() && !active {
                        action = Some(HubSettingsAction::SelectHouse(h.to_string()));
                    }
                }
            });
    });
    ui.weak(i18n.t("hub-settings-house-hint"));
    if let Some(e) = error {
        crate::style::error_label(ui, i18n.notice(e));
    }
    action
}

fn mode_key(m: ThemeMode) -> &'static str {
    match m {
        ThemeMode::Auto => "hub-settings-theme-auto",
        ThemeMode::Dark => "hub-settings-theme-dark-mode",
        ThemeMode::Light => "hub-settings-theme-light-mode",
    }
}

/// A combo of the available themes of one base (dark or light, review N5); the first
/// entry is "built-in" (`None`).
fn theme_picker(
    ui: &mut egui::Ui,
    salt: &str,
    pick: &mut Option<String>,
    themes: &[ThemeEntry],
    dark: bool,
    i18n: &I18n,
) {
    let builtin = i18n.t("hub-settings-theme-builtin").to_string();
    egui::ComboBox::from_id_salt(salt)
        .selected_text(pick.clone().unwrap_or_else(|| builtin.clone()))
        .show_ui(ui, |ui| {
            ui.selectable_value(pick, None, builtin.clone());
            for t in themes.iter().filter(|t| t.dark == dark) {
                ui.selectable_value(pick, Some(t.name.to_string()), t.name.to_string());
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> HubSettings {
        HubSettings {
            ha_url: Some("ws://ha:8123/api/websocket".into()),
            theme: None,
            theme_dark: None,
            theme_light: None,
            port: 7420,
            web: true,
            has_token: true,
            credentials_allowed: false,
            house: None,
            houses: Vec::new(),
            alerts: Default::default(),
        }
    }

    #[test]
    fn draft_roundtrips_and_checks_the_port() {
        let s = settings();
        let mut d = Draft::of(&s);
        assert_eq!(d.to_settings(&s), Some(s.clone()));
        // review I1: "Save" never changes the URL; it changes only with a new token
        d.ha_url = "ws://elsewhere:8123/api/websocket".into();
        assert_eq!(d.to_settings(&s).unwrap().ha_url, s.ha_url);
        // P5.3.1: the mode and the theme picks reach the settings
        let mut t = Draft::of(&s);
        t.mode = ThemeMode::Light;
        t.theme_dark = Some("Night".into());
        let out = t.to_settings(&s).unwrap();
        assert_eq!(out.theme.as_deref(), Some("light"));
        assert_eq!(out.theme_dark.as_deref(), Some("Night"));
        assert_eq!(out.theme_light, None);
        d.port = "x".into();
        assert_eq!(d.to_settings(&s), None);
        d.port = "0".into();
        assert_eq!(d.to_settings(&s), None);
    }

    #[test]
    fn window_runs_headless() {
        let ctx = egui::Context::default();
        let i18n = I18n::new("de");
        let mut p = HubSettingsPanel::default();
        assert_eq!(p.open(), HubSettingsAction::Refresh);
        let s = settings();
        let mut out = ctx.run_ui(egui::RawInput::default(), |root| {
            let paper = ThemeEntry {
                name: "Paper".into(),
                dark: false,
            };
            assert_eq!(p.show(root.ctx(), &i18n, Some(&s), &[paper]), None);
        });
        // no GPU here: the font atlas upload is dropped on purpose
        out.textures_delta.clear();
    }
}
