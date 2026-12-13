//! Settings (SPEC §10.2, ADR 0033, P3.1.5):
//! - `config.toml` ([`DeviceConfig`]): per device — role, hub address, language, quality,
//!   marker density, kiosk settings, default view, the touch editor PIN.
//! - `hub.toml` ([`HubConfig`]): on the core host, editable by admin clients — the HA
//!   connection, houses, theme, thresholds, port, TLS files, web client.
//!
//! An old `config.toml` with hub-wide keys is split on first start ([`split_settings`]);
//! the original is kept as `config.toml.bak-<unix>`. Unknown keys are kept in both files.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use floorlight_protocol::{FieldKey, Values};
use serde::{Deserialize, Serialize};

/// Keys that belong in `hub.toml`.
pub const HUB_KEYS: &[&str] = &[
    "ha_url",
    "house",
    "houses_dir",
    "theme",
    "theme_dark",
    "theme_light",
    "thresholds",
    "dashboards",
    "port",
    "tls_cert",
    "tls_key",
    "web",
    "sources",
];

/// Hub-wide settings (`hub.toml` on the core host).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HubConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ha_url: Option<String>,
    /// The house file served (default `houses/home.ron`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub house: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub houses_dir: Option<PathBuf>,
    /// 1.1 keys `theme`, `theme_dark`, `theme_light`: read once, moved into
    /// `device_defaults` by [`HubConfig::load`] and never written again (ADR 0054).
    /// Public only so struct literals with `..HubConfig::default()` work in tests.
    #[serde(default, rename = "theme", skip_serializing)]
    pub legacy_theme: Option<String>,
    #[serde(default, rename = "theme_dark", skip_serializing)]
    pub legacy_theme_dark: Option<String>,
    #[serde(default, rename = "theme_light", skip_serializing)]
    pub legacy_theme_light: Option<String>,
    /// The admin defaults for every device (`[device_defaults]`, ADR 0054), keyed by
    /// [`FieldKey::as_str`]: theme mode, dark and light theme, language, …
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub device_defaults: BTreeMap<String, String>,
    /// Overlay thresholds (phase 4).
    #[serde(default, skip_serializing_if = "toml::Table::is_empty")]
    pub thresholds: toml::Table,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// The user's own certificate and key for HTTPS (else the self-signed one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_cert: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_key: Option<PathBuf>,
    /// Serve the web client (default on).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<bool>,
    /// Server dashboards (`[[dashboards.servers]]`, P4.4.3).
    #[serde(
        default,
        skip_serializing_if = "floorlight_protocol::dash::Dashboards::is_empty"
    )]
    pub dashboards: floorlight_protocol::dash::Dashboards,
    /// More Home Assistant instances and data sources (`[[sources]]`, P7.8.2, P7.5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<crate::sources::SourceConfig>,
    /// Alert thresholds (`[alerts]`, P8.5.1, ADR 0043).
    #[serde(default, skip_serializing_if = "AlertsConfig::is_default")]
    pub alerts: AlertsConfig,
    /// The quick access default list (`[quick]`, P8.11.2, ADR 0047).
    #[serde(default, skip_serializing_if = "QuickConfig::is_empty")]
    pub quick: QuickConfig,
    /// The TTS engine of the announcements (a `tts.*` entity, P10.5.3); `None`: the
    /// first one Home Assistant has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tts_engine: Option<String>,
    /// The language the announcements are spoken in (a code of the engine's list such as
    /// `de-DE`, 1.2.1); `None`: each device's language, matched to the engine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tts_language: Option<String>,
    /// Keys this version does not know; kept on save.
    #[serde(flatten)]
    pub extra: toml::Table,
}

/// `[quick]` in `hub.toml` (P8.11.2, ADR 0047): the quick access default list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QuickConfig {
    #[serde(default)]
    pub entities: Vec<String>,
}

impl QuickConfig {
    fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    /// The list as entity refs (`<source>:<id>`, a plain id is Home Assistant's source 0;
    /// review M1); entries a hand edit made invalid are dropped.
    pub fn refs(&self) -> Vec<floorlight_protocol::EntityRef> {
        let all: Vec<_> = self
            .entities
            .iter()
            .filter_map(|e| floorlight_protocol::EntityRef::from_stored(e))
            .filter(|e| floorlight_protocol::msg::QUICK_DOMAINS.contains(&e.domain()))
            .collect();
        all.into_iter()
            .take(floorlight_protocol::msg::QUICK_MAX)
            .collect()
    }
}

/// `[alerts]` in `hub.toml` (P8.5.1, ADR 0043): when the core's alert rules fire.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AlertsConfig {
    /// Minutes a door, window or garage may stay open.
    pub open_min: u32,
    /// Minutes a bound entity may stay unavailable.
    pub unavailable_min: u32,
    /// Battery percentage below which a battery alerts.
    pub battery_pct: f32,
}

impl Default for AlertsConfig {
    fn default() -> Self {
        let d = floorlight_core::alerts::AlertConfig::default();
        Self {
            open_min: d.open_min,
            unavailable_min: d.unavailable_min,
            battery_pct: d.battery_pct,
        }
    }
}

impl AlertsConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Within the ranges the settings accept (review M8: `hub.toml` may be edited by hand).
    pub fn clamped(self) -> Self {
        let d = Self::default();
        Self {
            open_min: self.open_min.clamp(1, 1440),
            unavailable_min: self.unavailable_min.clamp(1, 1440),
            battery_pct: if self.battery_pct.is_finite() {
                self.battery_pct.round().clamp(1.0, 100.0)
            } else {
                d.battery_pct
            },
        }
    }

    /// The core's form.
    pub fn to_core(self) -> floorlight_core::alerts::AlertConfig {
        let c = self.clamped();
        floorlight_core::alerts::AlertConfig {
            open_min: c.open_min,
            unavailable_min: c.unavailable_min,
            battery_pct: c.battery_pct,
        }
    }
}

/// Device settings; the whole file is kept as a table so unknown keys survive a save.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceConfig {
    table: toml::Table,
}

/// Why `config.toml` cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("{path}: {message}")]
    Parse { path: String, message: String },
}

fn read_table(path: &Path) -> Result<Option<(String, toml::Table)>, ConfigError> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(ConfigError::Io {
                path: path.display().to_string(),
                source,
            });
        }
    };
    let table = text
        .parse::<toml::Table>()
        .map_err(|e| ConfigError::Parse {
            path: path.display().to_string(),
            message: e.to_string(),
        })?;
    Ok(Some((text, table)))
}

/// Writes `text` atomically with mode 0600 (temp file + rename).
fn write_atomic(path: &Path, text: &str) -> Result<(), ConfigError> {
    let io = |source| ConfigError::Io {
        path: path.display().to_string(),
        source,
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let tmp = path.with_extension("toml.tmp");
    {
        use std::io::Write as _;
        let mut f = std::fs::File::create(&tmp).map_err(io)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(std::fs::Permissions::from_mode(0o600))
                .map_err(io)?;
        }
        f.write_all(text.as_bytes()).map_err(io)?;
        // the new file is on disk before it replaces the old one (P6.1.1)
        f.sync_all().map_err(io)?;
    }
    std::fs::rename(&tmp, path).map_err(io)
}

fn to_text(path: &Path, value: &impl Serialize) -> Result<String, ConfigError> {
    toml::to_string(value).map_err(|e| ConfigError::Parse {
        path: path.display().to_string(),
        message: e.to_string(),
    })
}

impl HubConfig {
    /// Reads `hub.toml`; a missing file is the default.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let Some((_, table)) = read_table(path)? else {
            return Ok(Self::default());
        };
        let mut hub: Self = table
            .try_into()
            .map_err(|e: toml::de::Error| ConfigError::Parse {
                path: path.display().to_string(),
                message: e.to_string(),
            })?;
        hub.migrate_legacy_theme();
        Ok(hub)
    }

    /// Moves the 1.1 hub-wide theme keys into `[device_defaults]` (ADR 0054). A value
    /// already in `[device_defaults]` wins; the old keys are gone on the next save.
    fn migrate_legacy_theme(&mut self) {
        let old = [
            (self.legacy_theme.take(), FieldKey::ThemeMode),
            (self.legacy_theme_dark.take(), FieldKey::ThemeDark),
            (self.legacy_theme_light.take(), FieldKey::ThemeLight),
        ];
        let mut moved = false;
        for (value, key) in old {
            if let Some(v) = value {
                self.device_defaults
                    .entry(key.as_str().to_owned())
                    .or_insert(v);
                moved = true;
            }
        }
        if moved {
            tracing::info!("hub.toml: theme settings moved to [device_defaults]");
        }
    }

    /// The admin default of `key`, if set.
    pub fn device_default(&self, key: FieldKey) -> Option<&str> {
        self.device_defaults.get(key.as_str()).map(String::as_str)
    }

    /// Sets or (with `None` or an empty value) removes the admin default of `key`.
    pub fn set_device_default(&mut self, key: FieldKey, value: Option<&str>) {
        match value.map(str::trim).filter(|v| !v.is_empty()) {
            Some(v) => {
                self.device_defaults
                    .insert(key.as_str().to_owned(), v.to_owned());
            }
            None => {
                self.device_defaults.remove(key.as_str());
            }
        }
    }

    /// The admin defaults as profile values (unknown keys are skipped).
    pub fn device_default_values(&self) -> Values {
        self.device_defaults
            .iter()
            .filter_map(|(k, v)| Some((FieldKey::parse(k)?, v.as_str().into())))
            .collect()
    }

    /// Replaces the admin defaults this version knows with `values`; keys it does not
    /// know (from a newer hub) stay (review N2).
    pub fn set_device_default_values(&mut self, values: &Values) {
        self.device_defaults
            .retain(|k, _| FieldKey::parse(k).is_none());
        self.device_defaults.extend(
            values
                .iter()
                .map(|(k, v)| (k.as_str().to_owned(), v.to_string())),
        );
    }

    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        write_atomic(path, &to_text(path, self)?)
    }
}

impl HubConfig {
    /// What admins see (never the token itself, only whether one is stored).
    pub fn settings(
        &self,
        has_token: bool,
        credentials_allowed: bool,
    ) -> floorlight_protocol::HubSettings {
        floorlight_protocol::HubSettings {
            addon: false,
            tts_engine: self.tts_engine.as_deref().map(Into::into),
            tts_language: self.tts_language.as_deref().map(Into::into),
            // filled in by the core host from Home Assistant (1.2.1)
            tts_voices: Vec::new(),
            quick: self.quick.refs(),
            ha_url: self.ha_url.as_deref().map(Into::into),
            theme: self.device_default(FieldKey::ThemeMode).map(Into::into),
            theme_dark: self.device_default(FieldKey::ThemeDark).map(Into::into),
            theme_light: self.device_default(FieldKey::ThemeLight).map(Into::into),
            port: self.port.unwrap_or(floorlight_hub::server::HUB_PORT),
            web: self.web.unwrap_or(true),
            has_token,
            credentials_allowed,
            // filled in by the core host, which knows the served house (P7.6.3)
            house: None,
            houses: Vec::new(),
            alerts: {
                let a = self.alerts.clamped();
                floorlight_protocol::AlertThresholds {
                    open_min: a.open_min,
                    unavailable_min: a.unavailable_min,
                    battery_pct: a.battery_pct as u32,
                }
            },
        }
    }

    /// Takes an admin's changes. The HA URL is refused here: it changes only together
    /// with the token (`SetHaCredentials`, guarded by the transport), or the stored token
    /// would be sent to the new host (review I1).
    pub fn apply(&mut self, s: &floorlight_protocol::HubSettings) -> Result<(), String> {
        let url = s.ha_url.as_deref().map(str::trim).filter(|u| !u.is_empty());
        if url != self.ha_url.as_deref() {
            return Err(
                "the HA URL changes only together with the token (Home Assistant credentials)"
                    .into(),
            );
        }
        if s.port == 0 {
            return Err("the port must be 1–65535".into());
        }
        if !s.alerts.is_valid() {
            return Err("alert thresholds out of range".into());
        }
        floorlight_protocol::msg::check_quick(&s.quick)?;
        let tts = s
            .tts_engine
            .as_deref()
            .map(str::trim)
            .filter(|e| !e.is_empty());
        if tts.is_some_and(|e| !is_tts_engine(e)) {
            return Err("the TTS engine must be a tts.* entity".into());
        }
        let lang = s
            .tts_language
            .as_deref()
            .map(str::trim)
            .filter(|l| !l.is_empty());
        if lang.is_some_and(|l| !is_language_code(l)) {
            return Err("the voice language must be a code such as de-DE".into());
        }
        self.tts_engine = tts.map(str::to_owned);
        self.tts_language = lang.map(str::to_owned);
        self.quick = QuickConfig {
            entities: s.quick.iter().map(|e| e.to_stored()).collect(),
        };
        self.alerts = AlertsConfig {
            open_min: s.alerts.open_min,
            unavailable_min: s.alerts.unavailable_min,
            battery_pct: s.alerts.battery_pct as f32,
        };
        self.set_device_default(FieldKey::ThemeMode, s.theme.as_deref());
        self.set_device_default(FieldKey::ThemeDark, s.theme_dark.as_deref());
        self.set_device_default(FieldKey::ThemeLight, s.theme_light.as_deref());
        self.port = Some(s.port);
        self.web = Some(s.web);
        Ok(())
    }
}

/// `true` for a language code as TTS engines list them (`de`, `de-DE`, `en-us`,
/// `zh-Hans-CN`): ASCII letters and digits in parts of 1–8 joined by `-` or `_`, at most
/// 35 characters (1.2.1).
fn is_language_code(code: &str) -> bool {
    code.len() <= 35
        && code.split(['-', '_']).all(|part| {
            (1..=8).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_alphanumeric())
        })
}

/// `true` for a `tts.<object id>` entity id (P10.5.3).
fn is_tts_engine(id: &str) -> bool {
    id.strip_prefix("tts.").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    })
}

/// Moves hub-wide keys from an old `config.toml` into a new `hub.toml` (P3.1.5). Does
/// nothing if `hub.toml` exists or `config.toml` has no hub key. The original is kept
/// byte for byte as `config.toml.bak-<unix_s>`. Returns the backup path if it split.
pub fn split_settings(
    config: &Path,
    hub: &Path,
    unix_s: u64,
) -> Result<Option<PathBuf>, ConfigError> {
    if hub.exists() {
        return Ok(None);
    }
    let Some((text, mut table)) = read_table(config)? else {
        return Ok(None);
    };
    let mut hub_table = toml::Table::new();
    for key in HUB_KEYS {
        if let Some(v) = table.remove(*key) {
            hub_table.insert((*key).into(), v);
        }
    }
    if hub_table.is_empty() {
        return Ok(None);
    }
    let backup = PathBuf::from(format!("{}.bak-{unix_s}", config.display()));
    std::fs::write(&backup, &text).map_err(|source| ConfigError::Io {
        path: backup.display().to_string(),
        source,
    })?;
    write_atomic(hub, &to_text(hub, &hub_table)?)?;
    write_atomic(config, &to_text(config, &table)?)?;
    tracing::info!(backup = %backup.display(), "split config.toml into config.toml and hub.toml");
    Ok(Some(backup))
}

impl DeviceConfig {
    /// Reads `config.toml`; a missing file is an empty config.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => {
                return Err(ConfigError::Io {
                    path: path.display().to_string(),
                    source,
                });
            }
        };
        let table = text
            .parse::<toml::Table>()
            .map_err(|e| ConfigError::Parse {
                path: path.display().to_string(),
                message: e.to_string(),
            })?;
        Ok(Self { table })
    }

    /// Writes `config.toml` atomically (temp file + rename). Owner only: it holds the
    /// touch-editor PIN hash (review M2).
    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        write_atomic(path, &to_text(path, &self.table)?)
    }

    /// The stored touch editor PIN hash (`[touch_editor] pin`).
    pub fn touch_pin(&self) -> Option<&str> {
        self.table.get("touch_editor")?.get("pin")?.as_str()
    }

    /// The viewer preferences (`[viewer]`, P4.1.1); missing or invalid values keep their
    /// defaults.
    pub fn prefs(&self) -> floorlight_ui::app::DevicePrefs {
        let mut p = floorlight_ui::app::DevicePrefs::default();
        if let Some(t) = self.table.get("viewer").and_then(|v| v.as_table()) {
            for (k, v) in t {
                let text = match v {
                    toml::Value::String(s) => s.clone(),
                    toml::Value::Float(f) => f.to_string(),
                    toml::Value::Integer(i) => i.to_string(),
                    toml::Value::Boolean(b) => b.to_string(),
                    _ => continue,
                };
                if !p.set(k, &text) {
                    tracing::warn!(key = %k, "ignoring an invalid [viewer] setting");
                }
            }
        }
        p
    }

    pub fn set_prefs(&mut self, p: &floorlight_ui::app::DevicePrefs) {
        let section = self
            .table
            .entry("viewer")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        if let Some(t) = section.as_table_mut() {
            t.insert(
                "marker_density".into(),
                toml::Value::String(p.marker_density.as_str().into()),
            );
            t.insert(
                "room_label_distance_m".into(),
                toml::Value::Float(f64::from(p.room_label_dist_m)),
            );
            t.insert(
                "heatmap".into(),
                toml::Value::String(p.heatmap_value().into_owned()),
            );
            t.insert(
                "quality".into(),
                toml::Value::String(p.quality.as_str().into()),
            );
            t.insert("roof".into(), toml::Value::Boolean(p.roof));
            t.insert(
                "motion".into(),
                toml::Value::String(p.motion.as_str().into()),
            );
            // where quality Auto stepped to (ADR 0065)
            match p.auto_step {
                Some(step) => {
                    t.insert("auto_step".into(), toml::Value::String(step.as_pair()));
                }
                None => {
                    t.remove("auto_step");
                }
            }
        }
    }

    fn section(&self, name: &str) -> Option<&toml::Table> {
        self.table.get(name).and_then(|v| v.as_table())
    }

    fn section_mut(&mut self, name: &str) -> &mut toml::Table {
        let v = self
            .table
            .entry(name)
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        if !v.is_table() {
            *v = toml::Value::Table(toml::Table::new());
        }
        v.as_table_mut().expect("a table")
    }

    /// Every per-device setting (P6.1.1): `[viewer]` prefs, `[device]` (role, hub,
    /// language, default view, osk) and `[kiosk]`. Missing or invalid values keep their
    /// defaults.
    pub fn device_settings(&self) -> floorlight_ui::app::settings::DeviceSettings {
        use floorlight_ui::app::settings::{DeviceSettings, OskMode, ProcessRole, parse_night};
        let mut s = DeviceSettings {
            prefs: self.prefs(),
            ..Default::default()
        };
        let text = |t: &toml::Table, k: &str| t.get(k).and_then(|v| v.as_str()).map(str::to_owned);
        if let Some(d) = self.section("device") {
            s.language = text(d, "language")
                .filter(|l| floorlight_ui::i18n::LANGUAGES.contains(&l.as_str()));
            s.default_view = text(d, "default_view").filter(|v| !v.is_empty());
            s.location_room = text(d, "location_room").filter(|v| !v.is_empty());
            s.hidden_floors = text(d, "hidden_floors")
                .map(|v| floorlight_ui::hidden::parse_ids(&v))
                .unwrap_or_default();
            s.alert_show = text(d, "alert_show")
                .and_then(|v| floorlight_ui::alerts_ui::AlertShow::parse(&v))
                .unwrap_or_default();
            for (_, name) in floorlight_ui::app::settings::Announce::KEYS {
                if let Some(v) = text(d, name) {
                    s.announce.load(name, &v);
                }
            }
            s.hidden_rooms = text(d, "hidden_rooms")
                .map(|v| floorlight_ui::hidden::parse_ids(&v))
                .unwrap_or_default();
            s.ui_scale = d
                .get("ui_scale")
                .and_then(|v| v.as_integer())
                .and_then(|n| u16::try_from(n.clamp(0, i64::from(u16::MAX))).ok())
                .map(floorlight_ui::app::settings::UiScale::new)
                .unwrap_or_default();
            s.startup_role = text(d, "role").and_then(|r| ProcessRole::parse(&r));
            s.startup_hub = text(d, "hub").filter(|h| !h.is_empty());
            s.osk = text(d, "osk")
                .and_then(|o| OskMode::parse(&o))
                .unwrap_or_default();
            s.keyring = d
                .get("keyring")
                .and_then(toml::Value::as_bool)
                .unwrap_or(false);
            s.device_name = text(d, "name").filter(|n| !n.trim().is_empty());
            // the theme choice kept from the last profile (themes v3, ADR 0056)
            s.theme.mode = text(d, "theme_mode")
                .and_then(|m| floorlight_ui::app::theme::ThemeChoice::parse_mode(&m).ok())
                .flatten();
            s.theme.dark = text(d, "theme_dark").filter(|n| !n.is_empty());
            s.theme.light = text(d, "theme_light").filter(|n| !n.is_empty());
            s.profile_synced = d
                .get("profile_synced")
                .and_then(toml::Value::as_bool)
                .unwrap_or(false);
            // `quick = "hub" | "hidden" | ["light.a", …]` (P8.11.2, ADR 0047)
            s.quick = match d.get("quick") {
                Some(toml::Value::Array(a)) => floorlight_ui::quick_bar::QuickChoice::parse(
                    &a.iter()
                        .filter_map(|v| v.as_str())
                        .collect::<Vec<_>>()
                        .join(","),
                ),
                Some(toml::Value::String(t)) if t == "hidden" => {
                    floorlight_ui::quick_bar::QuickChoice::Hidden
                }
                _ => floorlight_ui::quick_bar::QuickChoice::Hub,
            };
        }
        if let Some(k) = self.section("kiosk") {
            let secs = |key: &str, dflt: u32| {
                k.get(key)
                    .and_then(|v| v.as_integer())
                    .and_then(|i| u32::try_from(i).ok())
                    .unwrap_or(dflt)
            };
            s.kiosk.idle_home_s = secs("idle_home_s", s.kiosk.idle_home_s);
            s.kiosk.dim_s = secs("dim_s", s.kiosk.dim_s);
            if let Some(l) = k.get("dim_level").and_then(|v| v.as_float()) {
                s.kiosk.dim_level = l as f32;
            }
            // 0 or a missing key: no screensaver orbit (1.3)
            if let Some(o) = k.get("orbit_s").and_then(|v| v.as_integer()) {
                s.kiosk.orbit_s = u32::try_from(o)
                    .ok()
                    .filter(|o| floorlight_ui::features::screensaver::valid_orbit_s(*o));
            }
            if let Some(n) = k.get("night").and_then(|v| v.as_str()) {
                match parse_night(n) {
                    Ok(n) => s.kiosk.night = n,
                    Err(_) => tracing::warn!(night = %n, "ignoring an invalid [kiosk] night"),
                }
            }
        }
        if let Some(m) = self.section("media") {
            use floorlight_ui::app::settings::media_ref;
            // 1.2 always wrote `show = true`; 1.3 hides the pill by default (owner E7), so
            // only the new key counts (phase 11 review I3)
            s.media.show = m
                .get("visible")
                .and_then(toml::Value::as_bool)
                .unwrap_or(false);
            s.media.pin = text(m, "pin")
                .filter(|p| !p.is_empty())
                .map(|p| media_ref(&p));
            s.media.extra = m
                .get("extra")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|v| v.as_str()).map(media_ref).collect())
                .unwrap_or_default();
        }
        if s.validate().is_err() {
            tracing::warn!("ignoring invalid kiosk timings in config.toml");
            s.kiosk = Default::default();
        }
        s
    }

    /// Writes `s` into the table (call [`DeviceConfig::save`] after validating it).
    pub fn set_device_settings(&mut self, s: &floorlight_ui::app::settings::DeviceSettings) {
        use floorlight_ui::app::settings::format_night;
        self.set_prefs(&s.prefs);
        let put = |t: &mut toml::Table, k: &str, v: Option<&str>| match v {
            Some(v) => {
                t.insert(k.into(), toml::Value::String(v.into()));
            }
            None => {
                t.remove(k);
            }
        };
        let m = self.section_mut("media");
        m.remove("show");
        m.insert("visible".into(), toml::Value::Boolean(s.media.show));
        put(m, "pin", s.media.pin.as_ref().map(|p| p.id.as_str()));
        m.insert(
            "extra".into(),
            toml::Value::Array(
                s.media
                    .extra
                    .iter()
                    .map(|e| toml::Value::String(e.id.as_str().into()))
                    .collect(),
            ),
        );
        let d = self.section_mut("device");
        put(d, "language", s.language.as_deref());
        put(d, "default_view", s.default_view.as_deref());
        put(d, "location_room", s.location_room.as_deref());
        put(
            d,
            "alert_show",
            (s.alert_show != floorlight_ui::alerts_ui::AlertShow::default())
                .then(|| s.alert_show.as_str()),
        );
        for (k, ids) in [
            ("hidden_floors", &s.hidden_floors),
            ("hidden_rooms", &s.hidden_rooms),
        ] {
            let text = floorlight_ui::hidden::ids_text(ids);
            put(d, k, (!text.is_empty()).then_some(text.as_str()));
        }
        let announce = s.announce.stored();
        for (_, name) in floorlight_ui::app::settings::Announce::KEYS {
            let v = announce
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.as_str());
            put(d, name, v);
        }
        if s.ui_scale == floorlight_ui::app::settings::UiScale::default() {
            d.remove("ui_scale");
        } else {
            d.insert(
                "ui_scale".into(),
                toml::Value::Integer(i64::from(s.ui_scale.pct())),
            );
        }
        put(d, "role", s.startup_role.map(|r| r.as_str()));
        put(d, "hub", s.startup_hub.as_deref());
        put(d, "osk", Some(s.osk.as_str()));
        put(d, "theme_mode", s.theme.mode.map(|m| m.as_str()));
        put(d, "theme_dark", s.theme.dark.as_deref());
        put(d, "theme_light", s.theme.light.as_deref());
        match &s.quick {
            floorlight_ui::quick_bar::QuickChoice::Hub => {
                d.remove("quick");
            }
            floorlight_ui::quick_bar::QuickChoice::Hidden => {
                d.insert("quick".into(), toml::Value::String("hidden".into()));
            }
            floorlight_ui::quick_bar::QuickChoice::List(l) => {
                d.insert(
                    "quick".into(),
                    toml::Value::Array(
                        l.iter()
                            .map(|e| toml::Value::String(e.to_stored()))
                            .collect(),
                    ),
                );
            }
        }
        d.insert("keyring".into(), toml::Value::Boolean(s.keyring));
        if s.profile_synced {
            d.insert("profile_synced".into(), toml::Value::Boolean(true));
        } else {
            d.remove("profile_synced");
        }
        put(
            d,
            "name",
            s.device_name
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty()),
        );
        let k = self.section_mut("kiosk");
        k.insert(
            "idle_home_s".into(),
            toml::Value::Integer(i64::from(s.kiosk.idle_home_s)),
        );
        k.insert(
            "dim_s".into(),
            toml::Value::Integer(i64::from(s.kiosk.dim_s)),
        );
        k.insert(
            "dim_level".into(),
            toml::Value::Float(f64::from(s.kiosk.dim_level)),
        );
        k.insert(
            "orbit_s".into(),
            toml::Value::Integer(i64::from(s.kiosk.orbit_s.unwrap_or(0))),
        );
        put(
            k,
            "night",
            Some(&format_night(s.kiosk.night))
                .filter(|n| !n.is_empty())
                .map(|n| n.as_str()),
        );
    }

    pub fn set_touch_pin(&mut self, pin_hash: Option<&str>) {
        let section = self
            .table
            .entry("touch_editor")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        if let Some(t) = section.as_table_mut() {
            match pin_hash {
                Some(h) => {
                    t.insert("pin".into(), toml::Value::String(h.into()));
                }
                None => {
                    t.remove("pin");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Phase 6 plan, Task 6.1.1: every per-device setting is written and read back, and
    /// unknown keys survive.
    #[test]
    fn device_settings_round_trip() {
        use floorlight_ui::app::settings::{DeviceSettings, OskMode, ProcessRole};
        let dir =
            std::env::temp_dir().join(format!("floorlight-config-{}-devset", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "[custom]\nkeep = 1\n").unwrap();
        let mut s = DeviceSettings {
            language: Some("de".into()),
            osk: OskMode::Never,
            default_view: Some("Kitchen".into()),
            location_room: Some("hall".into()),
            ui_scale: floorlight_ui::app::settings::UiScale::new(120),
            hidden_rooms: vec!["r1".into()],
            startup_role: Some(ProcessRole::Client),
            startup_hub: Some("server212:7420".into()),
            ..Default::default()
        };
        s.kiosk.idle_home_s = 90;
        s.kiosk.dim_s = 400;
        s.kiosk.dim_level = 0.3;
        s.kiosk.night = Some((1320, 360));
        s.prefs.room_label_dist_m = 20.0;
        s.announce.on = true;
        s.announce.speaker = Some("media_player.hall".into());
        s.announce.quiet = Some((1380, 360));
        s.theme = floorlight_ui::app::theme::ThemeChoice {
            mode: Some(floorlight_protocol::theme::ThemeMode::Dark),
            dark: Some("Neon".into()),
            light: None,
        };
        let mut c = DeviceConfig::load(&path).unwrap();
        c.set_device_settings(&s);
        c.save(&path).unwrap();
        let back = DeviceConfig::load(&path).unwrap().device_settings();
        assert_eq!(back, s);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("keep = 1"), "{text}");
        assert!(text.contains("night = \"22:00-06:00\""), "{text}");
        assert!(text.contains("announce_mode = \"announce\""), "{text}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        assert!(!path.with_extension("toml.tmp").exists());
    }

    fn tempdir(name: &str) -> std::path::PathBuf {
        let d =
            std::env::temp_dir().join(format!("floorlight-config-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Phase 10 (ADR 0054): the 1.1 hub-wide theme becomes the admin default for every
    /// device, and the old keys are not written again.
    #[test]
    fn old_theme_keys_migrate_to_device_defaults() {
        let dir = tempdir("theme-migrate");
        let path = dir.join("hub.toml");
        std::fs::write(
            &path,
            "theme = \"dark\"\ntheme_dark = \"Ember\"\nport = 7421\n",
        )
        .unwrap();
        let hub = HubConfig::load(&path).unwrap();
        assert_eq!(hub.device_default(FieldKey::ThemeMode), Some("dark"));
        assert_eq!(hub.device_default(FieldKey::ThemeDark), Some("Ember"));
        assert_eq!(hub.device_default(FieldKey::ThemeLight), None);
        hub.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let table: toml::Table = text.parse().unwrap();
        assert!(!table.contains_key("theme_dark"), "{text}");
        assert!(!table.contains_key("theme"), "{text}");
        assert_eq!(
            table["device_defaults"]["theme_dark"].as_str(),
            Some("Ember")
        );
        assert_eq!(
            HubConfig::load(&path).unwrap(),
            hub,
            "stable after the move"
        );
    }

    /// P10.5.3: the announcements' TTS engine is a hub setting; anything but a `tts.*`
    /// entity id is refused, an empty pick follows the first engine HA has.
    #[test]
    fn tts_engine_round_trips_in_hub_toml() {
        let dir = tempdir("tts");
        let path = dir.join("hub.toml");
        let mut h = HubConfig::default();
        let mut s = h.settings(false, false);
        assert_eq!(s.tts_engine, None);
        s.tts_engine = Some("tts.google_translate_en_com".into());
        assert_eq!(h.apply(&s), Ok(()));
        h.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("tts_engine = \"tts.google_translate_en_com\""),
            "{text}"
        );
        let back = HubConfig::load(&path).unwrap();
        assert_eq!(
            back.settings(false, false).tts_engine.as_deref(),
            Some("tts.google_translate_en_com")
        );
        s.tts_engine = Some("media_player.kitchen".into());
        assert!(h.apply(&s).is_err(), "not a TTS engine");
        s.tts_engine = Some("  ".into());
        assert_eq!(h.apply(&s), Ok(()));
        assert_eq!(h.tts_engine, None, "blank: the first engine");
    }

    /// 1.2.1: the voice's language is a hub setting (a BCP 47 code such as `de-DE`);
    /// anything else is refused, blank means each device's language.
    #[test]
    fn tts_language_round_trips_in_hub_toml() {
        let dir = tempdir("tts-lang");
        let path = dir.join("hub.toml");
        let mut h = HubConfig::default();
        let mut s = h.settings(false, false);
        assert_eq!(s.tts_language, None);
        s.tts_language = Some("de-AT".into());
        assert_eq!(h.apply(&s), Ok(()));
        h.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("tts_language = \"de-AT\""), "{text}");
        let back = HubConfig::load(&path).unwrap();
        assert_eq!(
            back.settings(false, false).tts_language.as_deref(),
            Some("de-AT")
        );
        for bad in ["de AT", "de-DE; rm", "x".repeat(40).as_str(), "-de"] {
            s.tts_language = Some(bad.into());
            assert!(h.apply(&s).is_err(), "{bad}");
        }
        s.tts_language = Some(" ".into());
        assert_eq!(h.apply(&s), Ok(()));
        assert_eq!(h.tts_language, None, "blank: each device's language");
    }

    #[test]
    fn device_defaults_win_over_old_keys() {
        let dir = tempdir("theme-both");
        let path = dir.join("hub.toml");
        std::fs::write(
            &path,
            "theme_dark = \"Ember\"\n[device_defaults]\ntheme_dark = \"Neon\"\n",
        )
        .unwrap();
        let hub = HubConfig::load(&path).unwrap();
        assert_eq!(hub.device_default(FieldKey::ThemeDark), Some("Neon"));
    }

    #[test]
    fn hub_settings_roundtrip_and_validate() {
        let mut h = HubConfig::default();
        let mut s = h.settings(false, false);
        assert_eq!(s.port, 7420);
        assert!(s.web);
        h.ha_url = Some("ws://ha:8123/api/websocket".into());
        s.ha_url = h.ha_url.as_deref().map(Into::into);
        s.theme = Some("dark".into());
        s.theme_light = Some("Paper".into());
        assert_eq!(h.apply(&s), Ok(()));
        assert_eq!(h.device_default(FieldKey::ThemeMode), Some("dark"));
        assert_eq!(h.device_default(FieldKey::ThemeLight), Some("Paper"));
        assert_eq!(
            h.settings(false, false).theme_light.as_deref(),
            Some("Paper")
        );
        // review I1: the URL changes only together with the token (SetHaCredentials),
        // or the stored token would be sent to the new host
        s.ha_url = Some("ws://elsewhere:8123/api/websocket".into());
        s.theme = Some("light".into());
        assert!(h.apply(&s).unwrap_err().contains("token"));
        assert_eq!(h.ha_url.as_deref(), Some("ws://ha:8123/api/websocket"));
        assert_eq!(
            h.device_default(FieldKey::ThemeMode),
            Some("dark"),
            "nothing of a refused change"
        );
        assert!(h.settings(true, false).has_token);
    }

    /// P8.11.2: `[quick]` round-trips through the hub settings; a bad list is refused.
    #[test]
    fn quick_section_round_trips() {
        let mut hub: HubConfig =
            toml::from_str("[quick]\nentities = [\"light.a\", \"sensor.no\"]\n").unwrap();
        let s = hub.settings(false, false);
        assert_eq!(s.quick.len(), 1, "a hand-edited sensor is dropped");
        let mut change = s.clone();
        change.quick.push(floorlight_protocol::EntityRef::new(
            floorlight_protocol::SourceId(0),
            "scene.movie",
        ));
        hub.apply(&change).unwrap();
        assert_eq!(hub.quick.entities, ["light.a", "scene.movie"]);
        assert!(toml::to_string(&hub).unwrap().contains("[quick]"));
        change.quick.push(floorlight_protocol::EntityRef::new(
            floorlight_protocol::SourceId(0),
            "sensor.t",
        ));
        assert!(hub.apply(&change).is_err());
    }

    /// Review M1: an entry of a second Home Assistant (source 1) keeps its source through
    /// a save and a reload; old plain ids stay source 0.
    #[test]
    fn quick_keeps_the_source() {
        use floorlight_protocol::{EntityRef, SourceId};
        let mut hub: HubConfig = toml::from_str("[quick]\nentities = [\"light.a\"]\n").unwrap();
        let mut change = hub.settings(false, false);
        change
            .quick
            .push(EntityRef::new(SourceId(1), "switch.office_fan"));
        hub.apply(&change).unwrap();
        let text = toml::to_string(&hub).unwrap();
        let reloaded: HubConfig = toml::from_str(&text).unwrap();
        assert_eq!(
            reloaded.settings(false, false).quick,
            [
                EntityRef::new(SourceId(0), "light.a"),
                EntityRef::new(SourceId(1), "switch.office_fan"),
            ]
        );
    }

    /// Review M8: out-of-range values in a hand-edited `hub.toml` are clamped, so the
    /// settings the UI sends back are valid and a save goes through.
    #[test]
    fn hand_edited_alerts_are_clamped() {
        let mut hub: HubConfig =
            toml::from_str("[alerts]\nopen_min = 0\nbattery_pct = nan\n").unwrap();
        let s = hub.settings(false, true);
        assert!(s.alerts.is_valid(), "{:?}", s.alerts);
        assert!(hub.apply(&s).is_ok());
        let core = AlertsConfig {
            open_min: 0,
            unavailable_min: 5000,
            battery_pct: 250.0,
        }
        .to_core();
        assert_eq!(
            (core.open_min, core.unavailable_min, core.battery_pct),
            (1, 1440, 100.0)
        );
    }

    #[test]
    fn alerts_section_defaults_and_overrides() {
        let hub: HubConfig = toml::from_str("[alerts]\nopen_min = 5\n").unwrap();
        assert_eq!(hub.alerts.open_min, 5);
        assert_eq!(hub.alerts.unavailable_min, 2);
        assert_eq!(hub.alerts.battery_pct, 15.0);
        let none: HubConfig = toml::from_str("").unwrap();
        assert!(none.alerts.is_default());
        assert!(!toml::to_string(&none).unwrap().contains("[alerts]"));
    }

    #[test]
    fn missing_file_is_empty() {
        let c = DeviceConfig::load(&tempdir("missing").join("config.toml")).unwrap();
        assert_eq!(c.touch_pin(), None);
    }

    #[test]
    fn config_preserves_unknown_keys() {
        let path = tempdir("keys").join("config.toml");
        std::fs::write(&path, "theme = \"dark\"\n\n[kiosk]\ndim_after = 60\n").unwrap();
        let mut c = DeviceConfig::load(&path).unwrap();
        c.set_touch_pin(Some("sha256$00$11"));
        c.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("theme = \"dark\""), "{text}");
        assert!(text.contains("dim_after = 60"));
        let back = DeviceConfig::load(&path).unwrap();
        assert_eq!(back.touch_pin(), Some("sha256$00$11"));
        let mut c = back;
        c.set_touch_pin(None);
        assert_eq!(c.touch_pin(), None);
    }

    #[test]
    fn broken_file_is_an_error() {
        let path = tempdir("broken").join("config.toml");
        std::fs::write(&path, "this is [not toml").unwrap();
        assert!(DeviceConfig::load(&path).is_err());
    }

    /// Phase 2 review M2: config.toml holds the PIN hash, so only the owner may read it.
    #[cfg(unix)]
    #[test]
    fn config_is_written_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let path = tempdir("mode").join("config.toml");
        let mut c = DeviceConfig::default();
        c.set_touch_pin(Some("sha256$00$11"));
        c.save(&path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{mode:o}");
    }

    /// Phase 11 review I3: 1.2 always wrote `show = true`; 1.3 starts hidden (owner E7).
    #[test]
    fn media_pill_of_1_2_starts_hidden() {
        let path = tempdir("media-old").join("config.toml");
        std::fs::write(&path, "[media]\nshow = true\n").unwrap();
        let c = DeviceConfig::load(&path).unwrap();
        assert!(!c.device_settings().media.show);
    }

    /// P8.11.1: the media pill settings survive a save and a load.
    #[test]
    fn media_settings_round_trip() {
        use floorlight_ui::app::settings::{DeviceSettings, media_ref};
        let path = tempdir("media").join("config.toml");
        let mut c = DeviceConfig::load(&path).unwrap();
        assert!(
            !c.device_settings().media.show,
            "hidden by default (owner E7)"
        );
        let mut s = DeviceSettings::default();
        s.media.show = true;
        s.media.pin = Some(media_ref("media_player.sonos"));
        s.media.extra = vec![
            media_ref("media_player.phone"),
            media_ref("media_player.tv"),
        ];
        c.set_device_settings(&s);
        c.save(&path).unwrap();
        let back = DeviceConfig::load(&path).unwrap().device_settings();
        assert_eq!(back.media, s.media);
        for q in [
            floorlight_ui::quick_bar::QuickChoice::Hidden,
            floorlight_ui::quick_bar::QuickChoice::List(vec![media_ref("light.a")]),
            // review M1: a second Home Assistant's entry keeps its source
            floorlight_ui::quick_bar::QuickChoice::List(vec![
                media_ref("light.a"),
                floorlight_protocol::EntityRef::new(
                    floorlight_protocol::SourceId(1),
                    "switch.office_fan",
                ),
            ]),
            floorlight_ui::quick_bar::QuickChoice::Hub,
        ] {
            let mut s2 = s.clone();
            s2.quick = q;
            c.set_device_settings(&s2);
            c.save(&path).unwrap();
            assert_eq!(
                DeviceConfig::load(&path).unwrap().device_settings().quick,
                s2.quick
            );
            assert_eq!(DeviceSettings::parse_pairs(&s2.to_pairs()).quick, s2.quick);
        }
        // the web client's pairs too
        assert_eq!(DeviceSettings::parse_pairs(&s.to_pairs()).media, s.media);
    }

    #[test]
    fn viewer_prefs_round_trip() {
        use floorlight_ui::app::DevicePrefs;
        use floorlight_ui::overlay::MarkerDensity;
        let path = tempdir("viewer").join("config.toml");
        let mut c = DeviceConfig::load(&path).unwrap();
        assert_eq!(c.prefs(), DevicePrefs::default());
        let p = DevicePrefs {
            marker_density: MarkerDensity::None,
            room_label_dist_m: 7.5,
            heatmap: Some(floorlight_render::heat::HeatValue::Humidity),
            heat_extra: None,
            quality: floorlight_render::Quality::Low,
            roof: false,
            motion: floorlight_ui::ds::MotionMode::Reduced,
            auto_step: Some(floorlight_ui::app::quality::AutoStep {
                level: floorlight_render::Quality::Low,
                resolution: 0.85,
            }),
        };
        c.set_touch_pin(Some("sha256$00$11"));
        c.set_prefs(&p);
        c.save(&path).unwrap();
        let back = DeviceConfig::load(&path).unwrap();
        assert_eq!(back.prefs(), p);
        assert_eq!(back.touch_pin(), Some("sha256$00$11"));
        // owner E1: an extra heatmap source survives a restart in the same `heatmap` key
        let mut extra = p.clone();
        extra.heatmap = None;
        extra.heat_extra = Some(floorlight_ui::features::heat_sources::HeatSource::Sensor(
            "signal_strength".into(),
        ));
        c.set_prefs(&extra);
        c.save(&path).unwrap();
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("heatmap = \"sensor:signal_strength\"")
        );
        assert_eq!(DeviceConfig::load(&path).unwrap().prefs(), extra);
        std::fs::write(
            &path,
            "[viewer]\nmarker_density = 3\nroom_label_distance_m = 9\n",
        )
        .unwrap();
        let odd = DeviceConfig::load(&path).unwrap().prefs();
        assert_eq!(odd.marker_density, MarkerDensity::All);
        assert_eq!(odd.room_label_dist_m, 9.0);
    }

    /// Review N2: an admin save keeps `[device_defaults]` keys this version does not know
    /// (written by a newer hub), and still removes known keys that are no longer set.
    #[test]
    fn admin_defaults_save_keeps_unknown_keys() {
        let mut hub = HubConfig::default();
        hub.device_defaults
            .insert("future_field".into(), "x".into());
        hub.set_device_default(FieldKey::Motion, Some("reduced"));
        hub.set_device_default(FieldKey::Language, Some("de"));
        let values: Values = [(FieldKey::Language, "en".into())].into_iter().collect();
        hub.set_device_default_values(&values);
        assert_eq!(
            hub.device_defaults.get("future_field").map(String::as_str),
            Some("x")
        );
        assert_eq!(
            hub.device_defaults.get("language").map(String::as_str),
            Some("en")
        );
        assert!(!hub.device_defaults.contains_key("motion"));
    }
}
