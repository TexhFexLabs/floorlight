//! What the shell needs from the platform it runs on (P3.3.1).
//!
//! The native binary (`floorlight-app`) and the browser client (`floorlight-web`) each
//! implement [`Host`]: window and surface, files, the PIN store and the clock's wall time.
//! The shell itself never touches the OS.

use floorlight_house::import::Import;

use crate::I18n;
use crate::overlay::MarkerDensity;

/// The default distance below which room labels show (plan Task 4.1.3).
pub const ROOM_LABEL_DIST_M: f32 = 12.0;
/// The range a device may choose for [`DevicePrefs::room_label_dist_m`].
pub const ROOM_LABEL_DIST_RANGE_M: (f32, f32) = (4.0, 40.0);

/// Viewer preferences of this device (native: `config.toml`; web: `localStorage`).
#[derive(Clone, PartialEq, Debug)]
pub struct DevicePrefs {
    pub marker_density: MarkerDensity,
    pub room_label_dist_m: f32,
    /// What the heatmap shows; `None` = off (P4.1.4).
    pub heatmap: Option<floorlight_render::heat::HeatValue>,
    /// An extra heatmap source (power, a sensor kind; ADR 0067) that replaces the built-in
    /// one. Stored in the same `heatmap` value (owner decision E1, 2026-12-13); never
    /// [`HeatSource::Builtin`](crate::features::heat_sources::HeatSource::Builtin).
    pub heat_extra: Option<crate::features::heat_sources::HeatSource>,
    /// Render quality of this device (P5.3.2).
    pub quality: floorlight_render::Quality,
    /// Show roofs when every wall is high (P7.6.1).
    pub roof: bool,
    /// How much the UI moves (P8.1.5); quality Low always moves Reduced.
    pub motion: crate::ds::MotionMode,
    /// Where quality Auto stepped to on this device, its next start (ADR 0065).
    pub auto_step: Option<super::quality::AutoStep>,
}

impl Default for DevicePrefs {
    fn default() -> Self {
        Self {
            marker_density: MarkerDensity::All,
            room_label_dist_m: ROOM_LABEL_DIST_M,
            heatmap: None,
            heat_extra: None,
            quality: floorlight_render::Quality::Auto,
            roof: true,
            motion: crate::ds::MotionMode::Subtle,
            auto_step: None,
        }
    }
}

impl DevicePrefs {
    /// Reads `k=v;k=v` (the web client's storage format); unknown keys and bad values keep
    /// their defaults.
    pub fn parse_pairs(text: &str) -> Self {
        let mut p = Self::default();
        for (k, v) in text.split(';').filter_map(|kv| kv.split_once('=')) {
            p.set(k.trim(), v.trim());
        }
        p
    }

    /// The inverse of [`DevicePrefs::parse_pairs`].
    pub fn to_pairs(&self) -> String {
        format!(
            "marker_density={};room_label_distance_m={};heatmap={};quality={};roof={};motion={};auto_step={}",
            self.marker_density.as_str(),
            self.room_label_dist_m,
            self.heatmap_value(),
            self.quality.as_str(),
            self.roof,
            self.motion.as_str(),
            self.auto_step
                .map_or_else(|| "none".to_owned(), |s| s.as_pair())
        )
    }

    /// Sets one preference from its stored spelling. Returns `false` if the key is unknown
    /// or the value is invalid (the preference is unchanged then).
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        match key {
            "marker_density" => match MarkerDensity::parse(value) {
                Some(d) => {
                    self.marker_density = d;
                    true
                }
                None => false,
            },
            "room_label_distance_m" => match value.parse::<f32>() {
                Ok(d) if d.is_finite() => {
                    let (lo, hi) = ROOM_LABEL_DIST_RANGE_M;
                    self.room_label_dist_m = d.clamp(lo, hi);
                    true
                }
                _ => false,
            },
            "quality" => match floorlight_render::Quality::parse(value) {
                Some(q) => {
                    self.quality = q;
                    true
                }
                None => false,
            },
            "auto_step" => match value {
                "none" => {
                    self.auto_step = None;
                    true
                }
                v => match super::quality::AutoStep::parse(v) {
                    Some(step) => {
                        self.auto_step = Some(step);
                        true
                    }
                    None => false,
                },
            },
            "motion" => match crate::ds::MotionMode::parse(value) {
                Some(m) => {
                    self.motion = m;
                    true
                }
                None => false,
            },
            "roof" => match value.parse::<bool>() {
                Ok(b) => {
                    self.roof = b;
                    true
                }
                Err(_) => false,
            },
            "heatmap" => self.set_heatmap(value),
            _ => false,
        }
    }

    /// The stored spelling of what the heatmap shows: `none`, a built-in value
    /// (`temperature`, `humidity`, `co2`) or an extra source (`power`, `sensor:<key>`).
    /// An extra source wins; one whose key cannot be stored reads `none`.
    pub fn heatmap_value(&self) -> std::borrow::Cow<'static, str> {
        match &self.heat_extra {
            Some(src) => src.as_pref().map_or("none".into(), Into::into),
            None => self.heatmap.map_or("none", |h| h.as_str()).into(),
        }
    }

    /// The inverse of [`DevicePrefs::heatmap_value`]. `false` (unchanged) for a value
    /// this version cannot read.
    pub fn set_heatmap(&mut self, value: &str) -> bool {
        use crate::features::heat_sources::HeatSource;
        if value == "none" {
            self.heatmap = None;
            self.heat_extra = None;
            return true;
        }
        if let Some(h) = floorlight_render::heat::HeatValue::parse(value) {
            self.heatmap = Some(h);
            self.heat_extra = None;
            return true;
        }
        match HeatSource::parse_pref(value) {
            Some(src) => {
                self.heatmap = None;
                self.heat_extra = Some(src);
                true
            }
            None => false,
        }
    }
}

/// What a picked file is for (P6.1.1, P6.1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilePurpose {
    Theme,
    Bundle,
    /// A floor-plan image for the editor's underlay (1.3): PNG or JPEG, ≤ 8 MiB.
    Underlay,
}

/// A file the user picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedFile {
    pub purpose: FilePurpose,
    pub name: String,
    pub bytes: Vec<u8>,
    /// The file was larger than the purpose allows; `bytes` is empty (phase 6 review I1).
    pub too_large: bool,
}

/// Why a new touch editor PIN was not stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetPinError {
    /// Not 4–8 digits.
    Format,
    /// Storing it failed (the text is shown in the editor bar).
    Failed(String),
}

/// Window-system chrome drawn inside the content area (P8.12.2, D38).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChromeInsets {
    /// The macOS window buttons (logical px from the window's top left), when they sit in
    /// the rail head. `None` elsewhere, in fullscreen and in the kiosk.
    pub traffic_lights: Option<egui::Rect>,
}

/// The platform side of the shell.
pub trait Host {
    /// Asks for one more frame (native: `Window::request_redraw`; web: one
    /// `requestAnimationFrame` through winit). Never called while idle.
    fn request_redraw(&mut self);

    /// The 2D layer's input since the last frame.
    fn egui_input(&mut self) -> egui::RawInput;

    /// What the 2D layer asks the platform for (cursor, clipboard, IME, links).
    fn egui_output(&mut self, output: egui::PlatformOutput);

    /// Just before a frame is presented (winit: `pre_present_notify`).
    fn pre_present(&mut self) {}

    /// A new surface after the old one was lost. `None`: try again later.
    fn recreate_surface(&mut self, instance: &wgpu::Instance) -> Option<wgpu::Surface<'static>> {
        let _ = instance;
        None
    }

    /// The current page changed (ADR 0061): the web client mirrors it in the address bar
    /// (`query` is like `page=dashboard`). Native hosts ignore it.
    fn page_changed(&mut self, query: &str) {
        let _ = query;
    }

    /// Wall-clock time in Unix milliseconds (pairing code expiry in the devices panel).
    fn unix_ms(&self) -> u64;

    /// The process's resident memory for the debug HUD, if the platform can tell.
    fn rss_bytes(&mut self) -> Option<u64> {
        None
    }

    /// "Import …" was clicked: start picking a file. The result arrives through
    /// [`Host::take_import`], at once (a modal dialog) or later (a picker drawn in
    /// [`Host::host_ui`]).
    fn pick_import(&mut self) {}

    /// A finished import, if one is waiting.
    fn take_import(&mut self) -> Option<Result<Import, String>> {
        None
    }

    /// Keeps a document whose save conflicted (P3.1.4). Returns where it went (a path or
    /// a download name) for the notice.
    fn save_conflict(&mut self, doc: &str) -> Result<String, String>;

    /// Whether a touch editor PIN is stored.
    fn has_pin(&mut self) -> bool {
        false
    }

    /// Whether `pin` is the stored touch editor PIN.
    fn check_pin(&mut self, pin: &str) -> bool {
        let _ = pin;
        false
    }

    /// Stores a new touch editor PIN.
    fn set_pin(&mut self, pin: &str) -> Result<(), SetPinError> {
        let _ = pin;
        Err(SetPinError::Failed("touch-pin-unsupported".into()))
    }

    /// Whether this device gets the Mobile quality tier (ADR 0065): a phone or small
    /// tablet ([`floorlight_render::touch_tier`]). The default (desktops) is `false`.
    fn touch_device(&self) -> bool {
        false
    }

    /// This device's viewer preferences.
    fn prefs(&mut self) -> DevicePrefs {
        DevicePrefs::default()
    }

    /// Stores this device's viewer preferences. The default keeps them in memory only.
    fn set_prefs(&mut self, prefs: &DevicePrefs) {
        let _ = prefs;
    }

    /// Dialogs the host owns (the client role's pairing, the kiosk file browser), drawn
    /// in the shell's 2D pass.
    /// The running process: role, hub, version (P6.1.1).
    fn process_info(&self) -> super::settings::ProcessInfo {
        super::settings::ProcessInfo::default()
    }

    /// Every per-device setting (P6.1.1); the default keeps only the viewer prefs.
    fn device_settings(&mut self) -> super::settings::DeviceSettings {
        super::settings::DeviceSettings {
            prefs: self.prefs(),
            ..Default::default()
        }
    }

    /// Stores validated device settings atomically. `Err` leaves the old ones in place.
    fn set_device_settings(&mut self, s: &super::settings::DeviceSettings) -> Result<(), String> {
        self.set_prefs(&s.prefs);
        Ok(())
    }

    /// Sets the screen's power in kiosk mode (P6.3.2). `true`: the host did it (a
    /// backlight); `false`: the shell dims with a black overlay instead.
    fn set_power(&mut self, _power: crate::kiosk::Power, _dim_level: f32) -> bool {
        false
    }

    /// Milliseconds after local midnight (the kiosk's night window). Default: UTC.
    fn local_day_ms(&self) -> u64 {
        self.unix_ms() % 86_400_000
    }

    /// Opens a file picker; the result arrives through [`Host::take_file`].
    fn pick_file(&mut self, _purpose: FilePurpose) {}

    /// The file picked since the last call.
    fn take_file(&mut self) -> Option<PickedFile> {
        None
    }

    /// Offers `bytes` as a download / save dialog named `name` (P6.1.2).
    fn save_file(&mut self, _name: &str, _bytes: Vec<u8>) -> Result<(), String> {
        Err("this platform cannot save files".into())
    }

    /// Restarts with the stored startup settings (native; only if `restart_supported`).
    fn restart(&mut self) {}

    /// Reloads the page (a browser; an admin's Reload in Settings → Devices, P10.5.4).
    /// `false` where there is no page: the shell asks the core for its state again.
    fn reload_page(&mut self) -> bool {
        false
    }

    /// A settings form has unsaved edits (`true`) or not any more (P10.5.1); called on
    /// change only. The web client asks before the page unloads while it is `true`.
    fn set_unsaved(&mut self, _dirty: bool) {}

    fn host_ui(&mut self, ctx: &egui::Context, i18n: &I18n) {
        let _ = (ctx, i18n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_round_trip_and_clamp() {
        let p = DevicePrefs {
            marker_density: MarkerDensity::Important,
            room_label_dist_m: 8.5,
            heatmap: Some(floorlight_render::heat::HeatValue::Co2),
            heat_extra: None,
            quality: floorlight_render::Quality::Medium,
            roof: false,
            motion: crate::ds::MotionMode::Expressive,
            auto_step: Some(super::super::quality::AutoStep {
                level: floorlight_render::Quality::Low,
                resolution: 0.7,
            }),
        };
        assert_eq!(DevicePrefs::parse_pairs(&p.to_pairs()), p);
        // P7.6.1: roofs default to on; a bad value keeps it
        assert!(DevicePrefs::default().roof);
        assert!(DevicePrefs::parse_pairs("roof=maybe").roof);
        assert!(!DevicePrefs::parse_pairs("roof=false").roof);
        // P5.3.2: an unknown level keeps Auto; "ultra" is known since P8.9.6
        assert_eq!(
            DevicePrefs::parse_pairs("quality=extreme").quality,
            floorlight_render::Quality::Auto
        );
        assert_eq!(
            DevicePrefs::parse_pairs("quality=ultra").quality,
            floorlight_render::Quality::Ultra
        );
        let off = DevicePrefs::default();
        assert_eq!(DevicePrefs::parse_pairs(&off.to_pairs()), off);
        let q = DevicePrefs::parse_pairs("room_label_distance_m=100;marker_density=bogus;x=1");
        assert_eq!(q.room_label_dist_m, 40.0);
        assert_eq!(q.marker_density, MarkerDensity::All);
        assert_eq!(DevicePrefs::parse_pairs(""), DevicePrefs::default());
        assert_eq!(
            DevicePrefs::parse_pairs("room_label_distance_m=NaN").room_label_dist_m,
            ROOM_LABEL_DIST_M
        );
    }

    /// Owner decision E1 (2026-12-13): the picked extra heatmap source survives a restart,
    /// stored in the existing `heatmap` value; old values read as before.
    #[test]
    fn the_extra_heat_source_is_kept_in_the_heatmap_value() {
        use crate::features::heat_sources::HeatSource;
        let mut p = DevicePrefs {
            heat_extra: Some(HeatSource::Power),
            ..DevicePrefs::default()
        };
        assert_eq!(p.heatmap_value(), "power");
        assert_eq!(DevicePrefs::parse_pairs(&p.to_pairs()), p);
        p.heat_extra = Some(HeatSource::Sensor("unit:lx".into()));
        assert_eq!(p.heatmap_value(), "sensor:unit:lx");
        assert_eq!(DevicePrefs::parse_pairs(&p.to_pairs()), p);
        p.heat_extra = Some(HeatSource::Sensor("signal_strength".into()));
        assert_eq!(DevicePrefs::parse_pairs(&p.to_pairs()), p);
        // an extra source replaces the built-in value and the other way round
        let mut q = DevicePrefs::parse_pairs("heatmap=co2");
        assert_eq!(
            (q.heatmap, &q.heat_extra),
            (Some(floorlight_render::heat::HeatValue::Co2), &None)
        );
        assert!(q.set_heatmap("power"));
        assert_eq!((q.heatmap, &q.heat_extra), (None, &Some(HeatSource::Power)));
        assert!(q.set_heatmap("humidity"));
        assert_eq!(q.heat_extra, None);
        // junk keeps what was there
        assert!(!q.set_heatmap("sensor:"));
        assert!(!q.set_heatmap("lava"));
        assert_eq!(
            q.heatmap,
            Some(floorlight_render::heat::HeatValue::Humidity)
        );
        // a key the pair format cannot carry is not stored
        q.heat_extra = Some(HeatSource::Sensor("a;b".into()));
        assert_eq!(q.heatmap_value(), "none");
    }
}
