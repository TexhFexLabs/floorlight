//! Per-device settings (phase 6 plan, Task 6.1.1; SPEC §8.6 "per device"): role and hub
//! address, language, quality and markers ([`DevicePrefs`]), kiosk idle/night values,
//! the default view and the on-screen keyboard. Native: `config.toml`; web: storage.

use super::host::DevicePrefs;
use floorlight_protocol::FieldKey;

/// How this process runs (SPEC §3). `Web` is the browser client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ProcessRole {
    #[default]
    Standalone,
    Hub,
    HubApp,
    Client,
    Web,
}

impl ProcessRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standalone => "standalone",
            Self::Hub => "hub",
            Self::HubApp => "hub+app",
            Self::Client => "client",
            Self::Web => "web",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "standalone" => Self::Standalone,
            "hub" => Self::Hub,
            "hub+app" => Self::HubApp,
            "client" => Self::Client,
            "web" => Self::Web,
            _ => return None,
        })
    }

    /// The Fluent key of its display name.
    pub fn key(self) -> &'static str {
        match self {
            Self::Standalone => "role-standalone",
            Self::Hub => "role-hub",
            Self::HubApp => "role-hub-app",
            Self::Client => "role-client",
            Self::Web => "role-web",
        }
    }
}

/// What the host tells the settings about the running process.
#[derive(Clone, Debug, PartialEq)]
pub struct ProcessInfo {
    pub role: ProcessRole,
    /// The hub this client talks to (`host:port`), for clients and the web client.
    pub hub: Option<String>,
    /// This app's version (`CARGO_PKG_VERSION`).
    pub version: &'static str,
    /// The host can restart itself with new startup settings (native only).
    pub restart_supported: bool,
    /// The language the system locale picks (shown for "System").
    pub system_language: &'static str,
    /// The build can keep secrets in a system keyring (P6.2.2).
    pub keyring: bool,
    /// Where a phone reaches the hub's pairing page (`http://host:port`, P6.6.3).
    pub pair_base: Option<String>,
    /// This machine's hostname fallback when `DeviceSettings.device_name` is `None` (D22).
    pub hostname: String,
}

impl Default for ProcessInfo {
    fn default() -> Self {
        Self {
            role: ProcessRole::Standalone,
            hub: None,
            version: env!("CARGO_PKG_VERSION"),
            restart_supported: false,
            system_language: "en",
            keyring: false,
            pair_base: None,
            hostname: "floorlight".into(),
        }
    }
}

/// The size of the UI in percent (P10.6.2): 90–130 in steps of 5, 100 by default. Only
/// the 2D chrome scales; the 3D scene keeps its resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UiScale(u16);

impl UiScale {
    pub const MIN: u16 = 90;
    pub const MAX: u16 = 130;
    pub const STEP: u16 = 5;

    /// `pct` rounded to the nearest step and clamped to the range.
    pub fn new(pct: u16) -> Self {
        let pct = pct.clamp(Self::MIN, Self::MAX);
        Self((pct + Self::STEP / 2) / Self::STEP * Self::STEP)
    }

    /// Every allowed size, smallest first.
    pub fn all() -> impl Iterator<Item = Self> {
        (Self::MIN..=Self::MAX)
            .step_by(usize::from(Self::STEP))
            .map(Self)
    }

    pub fn pct(self) -> u16 {
        self.0
    }

    /// The egui zoom factor.
    pub fn factor(self) -> f32 {
        f32::from(self.0) / 100.0
    }

    /// Reads a stored percentage; an out-of-range number is clamped, text is `None`.
    pub fn parse(text: &str) -> Option<Self> {
        let n: f32 = text.trim().trim_end_matches('%').trim().parse().ok()?;
        n.is_finite()
            .then(|| Self::new(n.round().clamp(0.0, f32::from(u16::MAX)) as u16))
    }
}

impl Default for UiScale {
    fn default() -> Self {
        Self(100)
    }
}

/// When the on-screen keyboard opens (decision D9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum OskMode {
    /// Kiosk, touch editor or a touch input: yes; mouse and keyboard: no.
    #[default]
    Auto,
    Always,
    Never,
}

impl OskMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Always => "always",
            Self::Never => "never",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "auto" => Self::Auto,
            "always" => Self::Always,
            "never" => Self::Never,
            _ => return None,
        })
    }
}

/// Kiosk idle and night behaviour (ADR 0029, P6.3.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KioskSettings {
    pub idle_home_s: u32,
    pub dim_s: u32,
    /// Brightness while dimmed, 0.05–1.0.
    pub dim_level: f32,
    /// Screen off from–to, minutes after local midnight; `None`: no night.
    pub night: Option<(u16, u16)>,
    /// The screensaver orbit starts after this many idle seconds (1.3); `None`: off.
    pub orbit_s: Option<u32>,
}

impl Default for KioskSettings {
    fn default() -> Self {
        Self {
            idle_home_s: 120,
            dim_s: 300,
            dim_level: 0.2,
            night: None,
            orbit_s: None,
        }
    }
}

/// Parses `"22:00-06:00"`; empty → `Ok(None)`.
pub fn parse_night(s: &str) -> Result<Option<(u16, u16)>, SettingsError> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    let hm = |t: &str| -> Option<u16> {
        let (h, m) = t.trim().split_once(':')?;
        let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
        (h < 24 && m < 60).then_some(h * 60 + m)
    };
    let (a, b) = s.split_once('-').ok_or(SettingsError::NightWindow)?;
    match (hm(a), hm(b)) {
        (Some(a), Some(b)) if a != b => Ok(Some((a, b))),
        _ => Err(SettingsError::NightWindow),
    }
}

/// The inverse of [`parse_night`].
pub fn format_night(n: Option<(u16, u16)>) -> String {
    match n {
        Some((a, b)) => format!("{:02}:{:02}-{:02}:{:02}", a / 60, a % 60, b / 60, b % 60),
        None => String::new(),
    }
}

/// Why settings were not stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsError {
    /// Dimming must come after the return to the home view.
    DimBeforeHome,
    DimLevel,
    HubAddress,
    NightWindow,
    Language,
    /// The screensaver orbit's idle time is out of range (1.3).
    Orbit,
    /// The host could not write the file.
    Store,
}

impl SettingsError {
    /// The Fluent key of its message.
    pub fn key(self) -> &'static str {
        match self {
            Self::DimBeforeHome => "settings-err-dim-before-home",
            Self::DimLevel => "settings-err-dim-level",
            Self::HubAddress => "settings-err-hub-address",
            Self::NightWindow => "settings-err-night",
            Self::Language => "settings-err-language",
            Self::Orbit => "settings-err-orbit",
            Self::Store => "settings-err-store",
        }
    }
}

/// `host` or `host:port` (or `[v6]:port`), port 1–65535: the `--connect` rule.
pub fn valid_hub_address(s: &str) -> bool {
    let s = s.trim();
    let port_ok = |p: &str| p.parse::<u16>().is_ok_and(|p| p != 0);
    if let Some(rest) = s.strip_prefix('[') {
        return match rest.split_once(']') {
            Some((h, "")) => !h.is_empty(),
            Some((h, after)) => !h.is_empty() && after.strip_prefix(':').is_some_and(port_ok),
            None => false,
        };
    }
    if s.is_empty() || s.chars().any(char::is_whitespace) {
        return false;
    }
    match s.rsplit_once(':') {
        Some((h, p)) => !h.is_empty() && !h.contains(':') && port_ok(p),
        None => true,
    }
}

/// A media player id from the settings (HA's source).
pub fn media_ref(id: &str) -> floorlight_protocol::EntityRef {
    floorlight_protocol::EntityRef::new(floorlight_protocol::SourceId(0), id.trim())
}

/// The least severe alert a device announces (P10.6.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AnnounceMin {
    #[default]
    All,
    Warning,
    Critical,
}

impl AnnounceMin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Warning => "warning",
            Self::Critical => "critical",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "all" => Some(Self::All),
            "warning" => Some(Self::Warning),
            "critical" => Some(Self::Critical),
            _ => None,
        }
    }
}

/// Alert announcements through HA (P10.6.5): the core host reads them from the profile;
/// the device only edits them.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Announce {
    pub on: bool,
    /// A `media_player` id; `None`: automatic (the location room's player).
    pub speaker: Option<String>,
    pub min: AnnounceMin,
    /// Quiet hours as minutes after midnight; `None`: the kiosk night window.
    pub quiet: Option<(u16, u16)>,
}

impl Announce {
    /// The four profile fields with their stored names.
    pub const KEYS: [(FieldKey, &'static str); 4] = [
        (FieldKey::AnnounceMode, "announce_mode"),
        (FieldKey::AnnounceSpeaker, "announce_speaker"),
        (FieldKey::AnnounceMin, "announce_min"),
        (FieldKey::AnnounceQuiet, "announce_quiet"),
    ];

    /// The text of one field (`""` for an unset optional value); `None` for other keys.
    pub fn text(&self, key: FieldKey) -> Option<String> {
        Some(match key {
            FieldKey::AnnounceMode => if self.on { "announce" } else { "off" }.into(),
            FieldKey::AnnounceSpeaker => self.speaker.clone().unwrap_or_default(),
            FieldKey::AnnounceMin => self.min.as_str().into(),
            FieldKey::AnnounceQuiet => format_night(self.quiet),
            _ => return None,
        })
    }

    /// Sets one field from its text; `false` when it does not parse.
    pub fn set(&mut self, key: FieldKey, v: &str) -> bool {
        let v = v.trim();
        match key {
            FieldKey::AnnounceMode => match v {
                "announce" => self.on = true,
                "off" => self.on = false,
                _ => return false,
            },
            FieldKey::AnnounceSpeaker => {
                self.speaker = (!v.is_empty() && v != "auto").then(|| v.to_owned());
            }
            FieldKey::AnnounceMin => match AnnounceMin::parse(v) {
                Some(m) => self.min = m,
                None => return false,
            },
            FieldKey::AnnounceQuiet => match parse_night(v) {
                Ok(q) => self.quiet = q,
                Err(_) => return false,
            },
            _ => return false,
        }
        true
    }

    /// The fields that differ from the built-in values, as `(stored name, text)`.
    pub fn stored(&self) -> Vec<(&'static str, String)> {
        let builtin = Self::default();
        Self::KEYS
            .iter()
            .filter_map(|&(k, name)| {
                let t = self.text(k)?;
                (Some(&t) != builtin.text(k).as_ref()).then_some((name, t))
            })
            .collect()
    }

    /// Reads one stored field by name; unknown names and bad values change nothing.
    pub fn load(&mut self, name: &str, v: &str) {
        if let Some(&(k, _)) = Self::KEYS.iter().find(|(_, n)| *n == name) {
            self.set(k, v);
        }
    }
}

/// Everything this device stores about itself.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DeviceSettings {
    pub prefs: DevicePrefs,
    /// `None`: follow the system locale.
    pub language: Option<String>,
    pub kiosk: KioskSettings,
    /// A saved view's name; `None`: the house's home view.
    pub default_view: Option<String>,
    /// The room this device is in (a room id of the current house, P10.6.1): the start
    /// camera and the kiosk's return frame it, its entities lead the quick pill.
    pub location_room: Option<String>,
    /// The size of the 2D UI (P10.6.2).
    pub ui_scale: UiScale,
    /// Floor and room ids of the current house this device does not show (P10.6.3).
    pub hidden_floors: Vec<String>,
    pub hidden_rooms: Vec<String>,
    /// Which alerts this device shows (P10.6.4).
    pub alert_show: crate::alerts_ui::AlertShow,
    /// Alert announcements on a speaker (P10.6.5).
    pub announce: Announce,
    /// The role to start with (native; CLI flags win). `None`: standalone.
    pub startup_role: Option<ProcessRole>,
    /// The hub to connect to as a client (native).
    pub startup_hub: Option<String>,
    pub osk: OskMode,
    /// Keep HA secrets in the system keyring (P6.2.2).
    pub keyring: bool,
    /// Custom device display name for standalone/hub (`None` = system hostname, P8.3.3 D22).
    pub device_name: Option<String>,
    /// The media pill (P8.11.1): shown, pinned player, extra players.
    pub media: crate::media_bar::MediaBarSettings,
    /// The quick access pill (P8.11.2): the hub's list, hidden, or an own list.
    pub quick: crate::quick_bar::QuickChoice,
    /// Theme mode and dark and light theme (themes v3, ADR 0056); `None` follows the hub.
    pub theme: super::theme::ThemeChoice,
    /// This device got its profile from a 1.2 hub at least once (local only): a device
    /// without the mark uploads its 1.1 settings once (ADR 0054).
    pub profile_synced: bool,
}

/// Resolves the device name shown in the header (P8.3.3, U13, D22):
/// - remote clients (native client / web) use the hub's paired `DeviceInfo.name` from `Welcome`;
/// - standalone and hub use `DeviceSettings.device_name`, falling back to `ProcessInfo.hostname`.
pub fn effective_device_name<'a>(
    settings: &'a DeviceSettings,
    info: &'a ProcessInfo,
    replica: &'a floorlight_core::Replica,
) -> &'a str {
    if matches!(info.role, ProcessRole::Client | ProcessRole::Web)
        && let Some(d) = replica.this_device()
        && !d.name.trim().is_empty()
    {
        return d.name.trim();
    }
    if let Some(name) = settings
        .device_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return name;
    }
    if !info.hostname.trim().is_empty() {
        return info.hostname.trim();
    }
    "floorlight"
}

/// One or two uppercase initials for the header avatar (e.g. "Wanddisplay Flur" → "WF").
pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().filter(|w| !w.is_empty()).collect();
    match words.as_slice() {
        [] => "FL".into(),
        [one] => one
            .chars()
            .take(2)
            .flat_map(char::to_uppercase)
            .collect::<String>(),
        [first, second, ..] => first
            .chars()
            .take(1)
            .chain(second.chars().take(1))
            .flat_map(char::to_uppercase)
            .collect::<String>(),
    }
}

impl DeviceSettings {
    pub fn validate(&self) -> Result<(), SettingsError> {
        let k = &self.kiosk;
        if k.dim_s <= k.idle_home_s {
            return Err(SettingsError::DimBeforeHome);
        }
        if !(0.05..=1.0).contains(&k.dim_level) {
            return Err(SettingsError::DimLevel);
        }
        if k.orbit_s
            .is_some_and(|s| !crate::features::screensaver::valid_orbit_s(s))
        {
            return Err(SettingsError::Orbit);
        }
        if k.night
            .is_some_and(|(a, b)| a == b || a >= 1440 || b >= 1440)
        {
            return Err(SettingsError::NightWindow);
        }
        if let Some(l) = &self.language
            && !crate::i18n::LANGUAGES.contains(&l.as_str())
        {
            return Err(SettingsError::Language);
        }
        let needs_hub = self.startup_role == Some(ProcessRole::Client);
        match &self.startup_hub {
            Some(h) if !valid_hub_address(h) => return Err(SettingsError::HubAddress),
            None if needs_hub => return Err(SettingsError::HubAddress),
            _ => {}
        }
        Ok(())
    }

    /// The language to use: the override, else the system's.
    pub fn effective_language(&self, info: &ProcessInfo) -> &str {
        self.language.as_deref().unwrap_or(info.system_language)
    }

    /// Reads the web client's `k=v;k=v` storage (prefs keys plus `language`, `osk`,
    /// `default_view`, kiosk keys); bad values keep their defaults.
    pub fn parse_pairs(text: &str) -> Self {
        let mut s = Self {
            prefs: DevicePrefs::parse_pairs(text),
            ..Self::default()
        };
        for (k, v) in text.split(';').filter_map(|kv| kv.split_once('=')) {
            let v = v.trim();
            match k.trim() {
                "language" if crate::i18n::LANGUAGES.contains(&v) => s.language = Some(v.into()),
                "osk" => s.osk = OskMode::parse(v).unwrap_or_default(),
                "default_view" if !v.is_empty() => s.default_view = Some(v.into()),
                "location_room" if !v.is_empty() => s.location_room = Some(v.into()),
                "ui_scale" => s.ui_scale = UiScale::parse(v).unwrap_or_default(),
                "hidden_floors" => s.hidden_floors = crate::hidden::parse_ids(v),
                "hidden_rooms" => s.hidden_rooms = crate::hidden::parse_ids(v),
                "alert_show" => {
                    s.alert_show = crate::alerts_ui::AlertShow::parse(v).unwrap_or_default();
                }
                k if k.starts_with("announce_") => s.announce.load(k, v),
                // 1.2 always wrote `media_bar=true`; 1.3 hides the pill by default (owner
                // E7), so only the new key counts (phase 11 review I3)
                "media_pill" => s.media.show = v == "true",
                "quick" => s.quick = crate::quick_bar::QuickChoice::parse(v),
                "profile_synced" => s.profile_synced = v == "true",
                "theme_mode" => {
                    s.theme.mode = super::theme::ThemeChoice::parse_mode(v).unwrap_or_default();
                }
                "theme_dark" if !v.is_empty() => s.theme.dark = Some(v.into()),
                "theme_light" if !v.is_empty() => s.theme.light = Some(v.into()),
                "media_pin" if !v.is_empty() => s.media.pin = Some(media_ref(v)),
                "media_extra" => {
                    s.media.extra = v
                        .split(',')
                        .filter(|e| !e.is_empty())
                        .map(media_ref)
                        .collect();
                }
                _ => {}
            }
        }
        s
    }

    /// The inverse of [`DeviceSettings::parse_pairs`] (startup role and kiosk are native).
    pub fn to_pairs(&self) -> String {
        let mut out = self.prefs.to_pairs();
        if let Some(l) = &self.language {
            out.push_str(";language=");
            out.push_str(l);
        }
        out.push_str(";osk=");
        out.push_str(self.osk.as_str());
        if let Some(v) = &self.default_view {
            // `;` and `=` would break the format
            out.push_str(";default_view=");
            out.extend(v.chars().filter(|c| !matches!(c, ';' | '=')));
        }
        for (k, ids) in [
            ("hidden_floors", &self.hidden_floors),
            ("hidden_rooms", &self.hidden_rooms),
        ] {
            if !ids.is_empty() {
                out.push_str(&format!(";{k}="));
                out.extend(
                    crate::hidden::ids_text(ids)
                        .chars()
                        .filter(|c| !matches!(c, ';' | '=')),
                );
            }
        }
        for (k, v) in self.announce.stored() {
            out.push_str(&format!(";{k}="));
            out.extend(v.chars().filter(|c| !matches!(c, ';' | '=')));
        }
        if self.alert_show != crate::alerts_ui::AlertShow::default() {
            out.push_str(";alert_show=");
            out.push_str(self.alert_show.as_str());
        }
        if self.ui_scale != UiScale::default() {
            out.push_str(&format!(";ui_scale={}", self.ui_scale.pct()));
        }
        if let Some(r) = &self.location_room {
            out.push_str(";location_room=");
            out.extend(r.chars().filter(|c| !matches!(c, ';' | '=')));
        }
        if self.media.show {
            out.push_str(";media_pill=true");
        }
        out.push_str(";quick=");
        out.push_str(&self.quick.to_text());
        if self.profile_synced {
            out.push_str(";profile_synced=true");
        }
        if let Some(m) = self.theme.mode {
            out.push_str(";theme_mode=");
            out.push_str(m.as_str());
        }
        for (key, name) in [
            (";theme_dark=", &self.theme.dark),
            (";theme_light=", &self.theme.light),
        ] {
            if let Some(n) = name {
                out.push_str(key);
                out.extend(n.chars().filter(|c| !matches!(c, ';' | '=')));
            }
        }
        if let Some(p) = &self.media.pin {
            out.push_str(";media_pin=");
            out.push_str(p.id.as_str());
        }
        if !self.media.extra.is_empty() {
            let list: Vec<&str> = self.media.extra.iter().map(|e| e.id.as_str()).collect();
            out.push_str(";media_extra=");
            out.push_str(&list.join(","));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok() -> DeviceSettings {
        DeviceSettings::default()
    }

    #[test]
    fn defaults_are_valid() {
        assert_eq!(ok().validate(), Ok(()));
    }

    #[test]
    fn every_error_is_found() {
        let mut s = ok();
        s.kiosk.dim_s = 100;
        assert_eq!(s.validate(), Err(SettingsError::DimBeforeHome));
        let mut s = ok();
        s.kiosk.dim_level = 0.0;
        assert_eq!(s.validate(), Err(SettingsError::DimLevel));
        let mut s = ok();
        s.kiosk.night = Some((600, 600));
        assert_eq!(s.validate(), Err(SettingsError::NightWindow));
        let mut s = ok();
        s.language = Some("fr".into());
        assert_eq!(s.validate(), Err(SettingsError::Language));
        let mut s = ok();
        s.startup_role = Some(ProcessRole::Client);
        assert_eq!(
            s.validate(),
            Err(SettingsError::HubAddress),
            "a client needs a hub"
        );
        s.startup_hub = Some("hub box".into());
        assert_eq!(s.validate(), Err(SettingsError::HubAddress));
        s.startup_hub = Some("server212:7420".into());
        assert_eq!(s.validate(), Ok(()));
    }

    #[test]
    fn hub_addresses() {
        for good in ["h", "h:1", "192.168.1.2:7420", "[::1]:7420", "[fe80::1]"] {
            assert!(valid_hub_address(good), "{good}");
        }
        for bad in ["", "h:0", "h:99999", ":7420", "a:b:c", "[::1]x", "h :1"] {
            assert!(!valid_hub_address(bad), "{bad}");
        }
    }

    /// P10.6.2: sizes snap to 5 % steps inside 90–130 %.
    #[test]
    fn ui_scale_out_of_range_is_clamped() {
        assert_eq!(UiScale::new(50).pct(), 90);
        assert_eq!(UiScale::new(200).pct(), 130);
        assert_eq!(UiScale::new(112).pct(), 110);
        assert_eq!(UiScale::new(113).pct(), 115);
        assert_eq!(UiScale::parse("125").map(UiScale::pct), Some(125));
        assert_eq!(UiScale::parse(" 300 % ").map(UiScale::pct), Some(130));
        assert_eq!(UiScale::parse("-4").map(UiScale::pct), Some(90));
        assert_eq!(UiScale::parse("big"), None);
        assert_eq!(UiScale::parse("NaN"), None);
        assert_eq!(UiScale::all().count(), 9);
        assert_eq!(UiScale::default().factor(), 1.0);
    }

    #[test]
    fn night_parses_and_formats() {
        assert_eq!(parse_night("22:00-06:00"), Ok(Some((1320, 360))));
        assert_eq!(parse_night(""), Ok(None));
        assert_eq!(parse_night("22:00-22:00"), Err(SettingsError::NightWindow));
        assert_eq!(parse_night("25:00-06:00"), Err(SettingsError::NightWindow));
        assert_eq!(format_night(Some((1320, 360))), "22:00-06:00");
    }

    #[test]
    fn pairs_round_trip() {
        let mut s = ok();
        s.language = Some("de".into());
        s.osk = OskMode::Always;
        s.default_view = Some("Kitchen;x".into());
        s.location_room = Some("hall".into());
        s.ui_scale = UiScale::new(115);
        s.hidden_floors = vec!["og".into()];
        s.alert_show = crate::alerts_ui::AlertShow::WarningUp;
        s.hidden_rooms = vec!["r1".into(), "r2".into()];
        s.announce = Announce {
            on: true,
            speaker: Some("media_player.hall".into()),
            min: AnnounceMin::Warning,
            quiet: Some((1320, 420)),
        };
        let back = DeviceSettings::parse_pairs(&s.to_pairs());
        assert_eq!(back.announce, s.announce);
        assert_eq!(back.hidden_floors, s.hidden_floors);
        assert_eq!(back.alert_show, s.alert_show);
        assert_eq!(back.hidden_rooms, s.hidden_rooms);
        assert_eq!(back.location_room.as_deref(), Some("hall"));
        assert_eq!(back.ui_scale.pct(), 115);
        assert_eq!(back.language.as_deref(), Some("de"));
        assert_eq!(back.osk, OskMode::Always);
        assert_eq!(back.default_view.as_deref(), Some("Kitchenx"));
        assert_eq!(back.prefs, s.prefs);
    }

    /// Themes v3: the theme choice is kept in the browser's settings (the start cache).
    #[test]
    fn pairs_keep_the_theme_choice() {
        let mut s = ok();
        s.theme = crate::app::theme::ThemeChoice {
            mode: Some(floorlight_protocol::theme::ThemeMode::Light),
            dark: None,
            light: Some("Sand".into()),
        };
        assert_eq!(DeviceSettings::parse_pairs(&s.to_pairs()).theme, s.theme);
        assert_eq!(
            DeviceSettings::parse_pairs("theme_mode=weird").theme,
            crate::app::theme::ThemeChoice::default()
        );
    }

    #[test]
    fn effective_device_name_follows_role_and_fallback() {
        use floorlight_protocol::{DeviceId, DeviceInfo, Role, ServerMsg};

        let mut settings = ok();
        let mut info = ProcessInfo {
            role: ProcessRole::Standalone,
            hostname: "MacBook Pro".into(),
            ..ProcessInfo::default()
        };
        let mut replica = floorlight_core::Replica::new();
        assert_eq!(
            effective_device_name(&settings, &info, &replica),
            "MacBook Pro"
        );

        settings.device_name = Some("Wohnzimmer Hub".into());
        assert_eq!(
            effective_device_name(&settings, &info, &replica),
            "Wohnzimmer Hub"
        );

        info.role = ProcessRole::Client;
        replica.apply(
            &ServerMsg::Welcome {
                role: Role::Admin,
                house_rev: 1,
                device: Some(DeviceInfo {
                    id: DeviceId(1),
                    name: "Wanddisplay Flur".into(),
                    role: Role::Admin,
                    paired_ms: 0,
                    last_seen_ms: 0,
                }),
            },
            0,
        );
        assert_eq!(
            effective_device_name(&settings, &info, &replica),
            "Wanddisplay Flur"
        );
    }

    #[test]
    fn initials_extracts_up_to_two_letters() {
        assert_eq!(initials("Wanddisplay Flur"), "WF");
        assert_eq!(initials("MacBook"), "MA");
        assert_eq!(initials("   "), "FL");
    }
}
