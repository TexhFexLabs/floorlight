//! The demo source (P8.0.2, owner decision U19, plan decision D20): scripted Home
//! Assistant entities and Glances-like server metrics for the built-in demo house, so the
//! app shows the design mockups' content without any Home Assistant. Sans-io and
//! deterministic: every value is a function of the seed and the time passed in, so the
//! live values continue the 24 h backfill seamlessly.
//!
//! The host wires it in place of the primary Home Assistant (`SourceId(0)`): the snapshot
//! on start, [`DemoSource::tick`] once a second, [`DemoSource::command`] for service
//! calls and [`DemoSource::backfill`] for the history requests.

use floorlight_protocol::dash::{Dashboards, Metric, ServerDash, Tile};
use floorlight_protocol::{
    AttrValue, Attributes, CommandOutcome, EntityDiff, EntityInfo, EntityRef, EntityState,
    SourceId, msg::Command,
};

/// Live values change at most this often.
pub const TICK_MS: u64 = 15_000;

/// The demo house's location (Berlin) for the sun: latitude, longitude, elevation (m).
pub const LOCATION: (f64, f64, f64) = (52.52, 13.405, 34.0);

/// A numeric sensor: a daily wave, an hourly ripple and per-minute jitter around `base`.
struct Spec {
    id: &'static str,
    name: &'static str,
    unit: &'static str,
    class: Option<&'static str>,
    base: f64,
    /// Amplitude of the daily wave.
    day: f64,
    /// Amplitude of the hourly ripple.
    hour: f64,
    /// Amplitude of the per-minute jitter.
    jitter: f64,
    decimals: u8,
    lo: f64,
    hi: f64,
}

const fn spec(
    id: &'static str,
    name: &'static str,
    unit: &'static str,
    class: Option<&'static str>,
    (base, day, hour, jitter): (f64, f64, f64, f64),
    decimals: u8,
    (lo, hi): (f64, f64),
) -> Spec {
    Spec {
        id,
        name,
        unit,
        class,
        base,
        day,
        hour,
        jitter,
        decimals,
        lo,
        hi,
    }
}

const T: Option<&str> = Some("temperature");
const H: Option<&str> = Some("humidity");
const C: Option<&str> = Some("carbon_dioxide");
const PCT: (f64, f64) = (0.0, 100.0);
const ANY: (f64, f64) = (0.0, 1.0e9);

/// Every numeric sensor of the demo, in a fixed order (the order seeds the phases).
const SENSORS: &[Spec] = &[
    // room climate (the mockup's rooms)
    spec(
        "sensor.wohnzimmer_temperatur",
        "Wohnzimmer Temperatur",
        "°C",
        T,
        (21.4, 0.8, 0.2, 0.05),
        1,
        ANY,
    ),
    spec(
        "sensor.wohnzimmer_luftfeuchte",
        "Wohnzimmer Luftfeuchte",
        "%",
        H,
        (48.0, 3.0, 1.0, 0.3),
        0,
        PCT,
    ),
    spec(
        "sensor.wohnzimmer_co2",
        "Wohnzimmer CO₂",
        "ppm",
        C,
        (620.0, 120.0, 40.0, 8.0),
        0,
        ANY,
    ),
    spec(
        "sensor.kueche_temperatur",
        "Küche Temperatur",
        "°C",
        T,
        (22.1, 0.9, 0.3, 0.05),
        1,
        ANY,
    ),
    spec(
        "sensor.kueche_luftfeuchte",
        "Küche Luftfeuchte",
        "%",
        H,
        (52.0, 4.0, 1.5, 0.3),
        0,
        PCT,
    ),
    spec(
        "sensor.kueche_co2",
        "Küche CO₂",
        "ppm",
        C,
        (780.0, 150.0, 50.0, 10.0),
        0,
        ANY,
    ),
    spec(
        "sensor.schlafzimmer_temperatur",
        "Schlafzimmer Temperatur",
        "°C",
        T,
        (18.6, 0.6, 0.2, 0.05),
        1,
        ANY,
    ),
    spec(
        "sensor.schlafzimmer_luftfeuchte",
        "Schlafzimmer Luftfeuchte",
        "%",
        H,
        (55.0, 3.0, 1.0, 0.3),
        0,
        PCT,
    ),
    spec(
        "sensor.schlafzimmer_co2",
        "Schlafzimmer CO₂",
        "ppm",
        C,
        (540.0, 160.0, 30.0, 8.0),
        0,
        ANY,
    ),
    spec(
        "sensor.bad_temperatur",
        "Bad Temperatur",
        "°C",
        T,
        (23.5, 0.7, 0.4, 0.05),
        1,
        ANY,
    ),
    spec(
        "sensor.bad_luftfeuchte",
        "Bad Luftfeuchte",
        "%",
        H,
        (68.0, 6.0, 3.0, 0.5),
        0,
        PCT,
    ),
    spec(
        "sensor.bad_co2",
        "Bad CO₂",
        "ppm",
        C,
        (500.0, 60.0, 20.0, 6.0),
        0,
        ANY,
    ),
    spec(
        "sensor.buero_temperatur",
        "Büro Temperatur",
        "°C",
        T,
        (20.2, 0.9, 0.3, 0.05),
        1,
        ANY,
    ),
    spec(
        "sensor.buero_luftfeuchte",
        "Büro Luftfeuchte",
        "%",
        H,
        (44.0, 3.0, 1.0, 0.3),
        0,
        PCT,
    ),
    spec(
        "sensor.buero_co2",
        "Büro CO₂",
        "ppm",
        C,
        (1240.0, 180.0, 60.0, 12.0),
        0,
        ANY,
    ),
    spec(
        "sensor.aussen_temperatur",
        "Außentemperatur",
        "°C",
        T,
        (14.8, 4.2, 0.5, 0.1),
        1,
        (-40.0, 50.0),
    ),
    spec(
        "sensor.aussen_luftfeuchte",
        "Außen Luftfeuchte",
        "%",
        H,
        (62.0, 6.0, 1.5, 0.4),
        0,
        PCT,
    ),
    spec(
        "sensor.aussen_luftdruck",
        "Luftdruck",
        "hPa",
        Some("atmospheric_pressure"),
        (1016.0, 3.0, 0.6, 0.1),
        0,
        (950.0, 1060.0),
    ),
    spec(
        "sensor.aussen_wind",
        "Windgeschwindigkeit",
        "km/h",
        Some("wind_speed"),
        (11.4, 3.5, 1.2, 0.6),
        1,
        (0.0, 120.0),
    ),
    spec(
        "sensor.geschirrspueler_leistung",
        "Geschirrspüler Leistung",
        "kW",
        Some("power"),
        (1.2, 0.3, 0.4, 0.05),
        2,
        ANY,
    ),
    // Homelab-Server (Proxmox, Büro — running hot under a transcode/backup job)
    spec(
        "sensor.homelab_cpu",
        "Homelab-Server CPU",
        "%",
        None,
        (84.0, 7.0, 5.0, 3.5),
        0,
        PCT,
    ),
    spec(
        "sensor.homelab_mem",
        "Homelab-Server RAM",
        "%",
        None,
        (78.0, 3.0, 1.5, 0.5),
        0,
        PCT,
    ),
    spec(
        "sensor.homelab_cpu_temperature",
        "Homelab-Server CPU-Temperatur",
        "°C",
        T,
        (79.0, 3.0, 1.5, 0.8),
        0,
        ANY,
    ),
    spec(
        "sensor.homelab_load_1m",
        "Homelab-Server Load",
        "",
        None,
        (5.40, 0.9, 0.6, 0.25),
        2,
        ANY,
    ),
    spec(
        "sensor.homelab_fs_root",
        "Homelab-Server /",
        "%",
        None,
        (42.0, 0.2, 0.0, 0.0),
        0,
        PCT,
    ),
    spec(
        "sensor.homelab_fs_var_lib_vz",
        "Homelab-Server /var/lib/vz",
        "%",
        None,
        (67.0, 0.4, 0.0, 0.0),
        0,
        PCT,
    ),
    spec(
        "sensor.homelab_network_rx",
        "Homelab-Server Netzwerk ein",
        "Mbit/s",
        Some("data_rate"),
        (38.0, 20.0, 12.0, 6.0),
        1,
        ANY,
    ),
    spec(
        "sensor.homelab_network_tx",
        "Homelab-Server Netzwerk aus",
        "Mbit/s",
        Some("data_rate"),
        (12.0, 8.0, 5.0, 3.0),
        1,
        ANY,
    ),
    // NAS (Unraid, Keller)
    spec(
        "sensor.nas_cpu",
        "NAS CPU",
        "%",
        None,
        (12.0, 5.0, 3.0, 2.0),
        0,
        PCT,
    ),
    spec(
        "sensor.nas_mem",
        "NAS RAM",
        "%",
        None,
        (38.0, 2.0, 1.0, 0.3),
        0,
        PCT,
    ),
    spec(
        "sensor.nas_cpu_temperature",
        "NAS CPU-Temperatur",
        "°C",
        T,
        (44.0, 2.0, 1.0, 0.3),
        0,
        ANY,
    ),
    spec(
        "sensor.nas_load_1m",
        "NAS Load",
        "",
        None,
        (0.41, 0.15, 0.1, 0.04),
        2,
        ANY,
    ),
    spec(
        "sensor.nas_fs_root",
        "NAS /",
        "%",
        None,
        (23.0, 0.1, 0.0, 0.0),
        0,
        PCT,
    ),
    spec(
        "sensor.nas_fs_mnt_user",
        "NAS /mnt/user",
        "%",
        None,
        (81.0, 0.3, 0.0, 0.0),
        0,
        PCT,
    ),
    spec(
        "sensor.nas_network_rx",
        "NAS Netzwerk ein",
        "Mbit/s",
        Some("data_rate"),
        (64.0, 40.0, 20.0, 8.0),
        1,
        ANY,
    ),
    spec(
        "sensor.nas_network_tx",
        "NAS Netzwerk aus",
        "Mbit/s",
        Some("data_rate"),
        (22.0, 15.0, 8.0, 4.0),
        1,
        ANY,
    ),
    // Raspberry Pi (hub with the app, Flur)
    spec(
        "sensor.raspberry_pi_cpu",
        "Raspberry Pi CPU",
        "%",
        None,
        (22.0, 6.0, 4.0, 2.0),
        0,
        PCT,
    ),
    spec(
        "sensor.raspberry_pi_mem",
        "Raspberry Pi RAM",
        "%",
        None,
        (47.0, 2.0, 1.0, 0.3),
        0,
        PCT,
    ),
    spec(
        "sensor.raspberry_pi_cpu_temperature",
        "Raspberry Pi CPU-Temperatur",
        "°C",
        T,
        (58.0, 3.0, 1.0, 0.4),
        0,
        ANY,
    ),
    spec(
        "sensor.raspberry_pi_load_1m",
        "Raspberry Pi Load",
        "",
        None,
        (0.93, 0.3, 0.2, 0.05),
        2,
        ANY,
    ),
    spec(
        "sensor.raspberry_pi_fs_root",
        "Raspberry Pi /",
        "%",
        None,
        (35.0, 0.1, 0.0, 0.0),
        0,
        PCT,
    ),
    spec(
        "sensor.raspberry_pi_network_rx",
        "Raspberry Pi Netzwerk ein",
        "Mbit/s",
        Some("data_rate"),
        (4.0, 2.0, 1.5, 0.8),
        1,
        ANY,
    ),
    spec(
        "sensor.raspberry_pi_network_tx",
        "Raspberry Pi Netzwerk aus",
        "Mbit/s",
        Some("data_rate"),
        (2.5, 1.5, 1.0, 0.5),
        1,
        ANY,
    ), // 1.3: the TV's power badge and three Wi-Fi measuring points for the heatmap
    spec(
        "sensor.fernseher_leistung",
        "Fernseher Leistung",
        "W",
        Some("power"),
        (85.0, 20.0, 10.0, 4.0),
        0,
        ANY,
    ),
    spec(
        "sensor.wlan_wohnzimmer",
        "WLAN Wohnzimmer",
        "dBm",
        Some("signal_strength"),
        (-46.0, 2.0, 2.0, 1.5),
        0,
        (-100.0, 0.0),
    ),
    spec(
        "sensor.wlan_schlafzimmer",
        "WLAN Schlafzimmer",
        "dBm",
        Some("signal_strength"),
        (-71.0, 2.0, 2.0, 1.5),
        0,
        (-100.0, 0.0),
    ),
    spec(
        "sensor.wlan_buero",
        "WLAN Büro",
        "dBm",
        Some("signal_strength"),
        (-62.0, 2.0, 2.0, 1.5),
        0,
        (-100.0, 0.0),
    ),
];

/// The demo lamps: id, name, on, brightness %, colour temperature, colour capable.
const LAMPS: &[(&str, &str, bool, f64, f64, bool)] = &[
    (
        "light.wohnzimmer_decke",
        "Deckenlampe Wohnzimmer",
        true,
        78.0,
        2700.0,
        true,
    ),
    (
        "light.wohnzimmer_steh",
        "Stehlampe",
        true,
        45.0,
        2400.0,
        false,
    ),
    (
        "light.kueche_pendel",
        "Pendelleuchte",
        true,
        100.0,
        3500.0,
        false,
    ),
    ("light.kueche_spots", "Spots", false, 60.0, 4000.0, false),
    ("light.nachttisch", "Nachttisch", false, 30.0, 2200.0, false),
    (
        "light.bad_decke",
        "Deckenlampe Bad",
        false,
        100.0,
        4000.0,
        false,
    ),
    (
        "light.buero_desk",
        "Schreibtisch",
        true,
        90.0,
        4500.0,
        false,
    ),
    ("light.bett_led", "LED-Streifen", false, 40.0, 2700.0, true),
    (
        "light.schlafzimmer_decke",
        "Deckenlampe Schlafzimmer",
        false,
        80.0,
        3000.0,
        false,
    ),
    (
        "light.terrasse_licht",
        "Terrassenlicht",
        true,
        65.0,
        2400.0,
        true,
    ),
];

/// Containers per server: (server, container, running).
const CONTAINERS: &[(&str, &str, bool)] = &[
    ("homelab", "home_assistant", true),
    ("homelab", "jellyfin", true),
    ("homelab", "paperless", true),
    ("homelab", "immich", true),
    ("homelab", "nextcloud", true),
    ("homelab", "backup", false),
    ("nas", "plex", true),
    ("nas", "syncthing", true),
    ("raspberry_pi", "floorlight", true),
    ("raspberry_pi", "zigbee2mqtt", true),
];

/// The servers: id, name, uptime at "now" in seconds.
const SERVERS: &[(&str, &str, i64)] = &[
    ("homelab", "Homelab-Server", 12 * 86_400 + 4 * 3_600),
    ("nas", "NAS", 41 * 86_400 + 9 * 3_600),
    ("raspberry_pi", "Raspberry Pi", 3 * 86_400 + 2 * 3_600),
];

/// `media_player` features: pause, volume set, previous, next, select source, play.
const MEDIA_FEATURES: f64 = (1 + 4 + 16 + 32 + 2048 + 16_384) as f64;
/// The demo's quick access chips (P8.11.2): two lamps, a scene and a mode.
/// The demo's TTS engines and their names (1.2.1).
pub const TTS: [(&str, &str); 2] = [
    ("tts.google_translate_de_com", "Google Translate"),
    ("tts.home_assistant_cloud", "Home Assistant Cloud"),
];

/// The languages the demo's TTS engines speak, as Home Assistant lists them: Google
/// with bare codes, Home Assistant Cloud with regions (1.2.1).
pub fn tts_languages(engine: &str) -> &'static [&'static str] {
    match engine {
        "tts.google_translate_de_com" => &[
            "af", "ar", "bg", "bn", "bs", "ca", "cs", "da", "de", "el", "en", "en-au", "en-ca",
            "en-gb", "en-in", "en-us", "es", "es-es", "es-us", "et", "fi", "fr", "fr-ca", "fr-fr",
            "hi", "hr", "hu", "id", "is", "it", "ja", "ko", "lt", "lv", "nl", "no", "pl", "pt",
            "pt-br", "pt-pt", "ro", "ru", "sk", "sr", "sv", "sw", "ta", "th", "tr", "uk", "vi",
            "zh-CN", "zh-TW",
        ],
        "tts.home_assistant_cloud" => &[
            "ar-EG",
            "ar-SA",
            "bg-BG",
            "ca-ES",
            "cs-CZ",
            "da-DK",
            "de-AT",
            "de-CH",
            "de-DE",
            "el-GR",
            "en-AU",
            "en-CA",
            "en-GB",
            "en-IE",
            "en-IN",
            "en-US",
            "es-AR",
            "es-ES",
            "es-MX",
            "es-US",
            "fi-FI",
            "fr-BE",
            "fr-CA",
            "fr-CH",
            "fr-FR",
            "he-IL",
            "hi-IN",
            "hr-HR",
            "hu-HU",
            "id-ID",
            "it-IT",
            "ja-JP",
            "ko-KR",
            "nb-NO",
            "nl-BE",
            "nl-NL",
            "pl-PL",
            "pt-BR",
            "pt-PT",
            "ro-RO",
            "ru-RU",
            "sk-SK",
            "sl-SI",
            "sr-Latn-RS",
            "sv-SE",
            "th-TH",
            "tr-TR",
            "uk-UA",
            "vi-VN",
            "zh-CN",
            "zh-HK",
            "zh-TW",
        ],
        _ => &[],
    }
}

/// The demo's engines with their languages, as the hub sends them (1.2.1).
pub fn tts_voices() -> Vec<floorlight_protocol::TtsVoice> {
    TTS.iter()
        .map(|(id, _)| floorlight_protocol::TtsVoice {
            engine: (*id).into(),
            languages: tts_languages(id).iter().map(|&l| l.into()).collect(),
        })
        .collect()
}

pub const QUICK: [&str; 4] = [
    "light.wohnzimmer_decke",
    "light.kueche_pendel",
    "scene.kino",
    "input_select.hausmodus",
];

/// HA's `SEEK` bit (the music players).
const MEDIA_SEEK: f64 = 2.0;

/// The demo's entities and their current states.
#[derive(Debug, Clone)]
pub struct DemoSource {
    seed: u64,
    /// Sorted by entity id.
    states: Vec<(EntityRef, EntityState)>,
    /// The tick window last emitted (`now_ms / TICK_MS`).
    last_window: Option<u64>,
}

fn r(id: &str) -> EntityRef {
    EntityRef::new(SourceId(0), id)
}

fn s(v: &str) -> AttrValue {
    AttrValue::Str(v.into())
}

fn n(v: f64) -> AttrValue {
    AttrValue::Num(v)
}

fn sorted(mut a: Vec<(&str, AttrValue)>) -> Attributes {
    a.sort_by(|x, y| x.0.cmp(y.0));
    a.into_iter().map(|(k, v)| (k.into(), v)).collect()
}

fn state(v: &str, attributes: Attributes, t: f64) -> EntityState {
    EntityState {
        state: v.into(),
        attributes,
        last_changed: t,
        last_updated: t,
    }
}

/// SplitMix64: a fast, well-mixed hash for the deterministic jitter.
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A value in `-1..=1` from the hash of `k`.
fn unit(k: u64) -> f64 {
    (mix(k) >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
}

fn round_to(v: f64, decimals: u8) -> f64 {
    let p = 10f64.powi(i32::from(decimals));
    (v * p).round() / p
}

fn fmt(v: f64, decimals: u8) -> String {
    format!("{:.*}", usize::from(decimals), v)
}

/// Unix seconds → `YYYY-MM-DDTHH:MM:SS+00:00` (Howard Hinnant's `civil_from_days`).
fn iso8601(unix_s: i64) -> String {
    let days = unix_s.div_euclid(86_400);
    let secs = unix_s.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+00:00",
        secs / 3_600,
        secs % 3_600 / 60,
        secs % 60
    )
}

impl DemoSource {
    /// The demo with every entity at its value for `now_unix_s`.
    pub fn new(seed: u64, now_unix_s: f64) -> Self {
        let t = now_unix_s;
        let mut states: Vec<(EntityRef, EntityState)> = Vec::new();
        for (i, sp) in SENSORS.iter().enumerate() {
            let mut attrs = vec![
                ("friendly_name", s(sp.name)),
                ("state_class", s("measurement")),
            ];
            if !sp.unit.is_empty() {
                attrs.push(("unit_of_measurement", s(sp.unit)));
            }
            if let Some(c) = sp.class {
                attrs.push(("device_class", s(c)));
            }
            let v = fmt(sensor_value(seed, i, t), sp.decimals);
            states.push((r(sp.id), state(&v, sorted(attrs), t)));
        }
        for &(id, name, on, pct, kelvin, color) in LAMPS {
            let modes = if color {
                vec![s("color_temp"), s("hs")]
            } else {
                vec![s("color_temp")]
            };
            let mut attrs = vec![
                ("friendly_name", s(name)),
                ("supported_color_modes", AttrValue::List(modes)),
                ("min_color_temp_kelvin", n(2000.0)),
                ("max_color_temp_kelvin", n(6500.0)),
            ];
            if on {
                attrs.push(("brightness", n((pct * 2.55).round())));
                attrs.push(("color_temp_kelvin", n(kelvin)));
                attrs.push(("color_mode", s("color_temp")));
            }
            let st = if on { "on" } else { "off" };
            // switched a while ago, at different times
            let since = t - 600.0 - 97.0 * (states.len() as f64);
            let mut e = state(st, sorted(attrs), since);
            e.last_updated = since;
            states.push((r(id), e));
        }
        states.push((
            r("media_player.wohnzimmer"),
            state(
                "playing",
                sorted(vec![
                    ("friendly_name", s("Fernseher")),
                    ("device_class", s("tv")),
                    ("media_title", s("Tagesschau")),
                    ("media_artist", s("Das Erste")),
                    ("app_name", s("Das Erste")),
                    ("source", s("Apple TV")),
                    (
                        "source_list",
                        AttrValue::List(vec![s("Apple TV"), s("HDMI 2"), s("TV")]),
                    ),
                    ("volume_level", n(0.34)),
                    ("supported_features", n(MEDIA_FEATURES)),
                ]),
                t - 20.0,
            ),
        ));
        // a music player in the living room and one in the kitchen that can group with
        // it (the media pill's seconds, seek and Group popover; P8.11.1)
        let group = |ids: &[&str]| AttrValue::List(ids.iter().map(|i| s(i)).collect());
        states.push((
            r("media_player.sonos_wohnzimmer"),
            state(
                "playing",
                sorted(vec![
                    ("friendly_name", s("Wohnzimmer Sonos")),
                    ("device_class", s("speaker")),
                    ("media_title", s("Night Drive")),
                    ("media_artist", s("Demo Ensemble")),
                    ("media_album_name", s("Floorplans")),
                    ("media_duration", n(214.0)),
                    ("media_position", n(37.0)),
                    ("media_position_updated_at", n(t - 5.0)),
                    ("source", s("Radio")),
                    (
                        "source_list",
                        AttrValue::List(vec![s("Radio"), s("Spotify"), s("TV")]),
                    ),
                    (
                        "group_members",
                        group(&["media_player.sonos_wohnzimmer", "media_player.sonos_kueche"]),
                    ),
                    ("volume_level", n(0.22)),
                    ("supported_features", n(MEDIA_FEATURES + MEDIA_SEEK)),
                ]),
                t - 42.0,
            ),
        ));
        states.push((
            r("media_player.sonos_kueche"),
            state(
                "playing",
                sorted(vec![
                    ("friendly_name", s("Küche Sonos")),
                    ("device_class", s("speaker")),
                    ("media_title", s("Night Drive")),
                    ("media_artist", s("Demo Ensemble")),
                    ("media_album_name", s("Floorplans")),
                    ("media_duration", n(214.0)),
                    ("media_position", n(37.0)),
                    ("media_position_updated_at", n(t - 5.0)),
                    ("source", s("Radio")),
                    (
                        "group_members",
                        group(&["media_player.sonos_wohnzimmer", "media_player.sonos_kueche"]),
                    ),
                    ("volume_level", n(0.28)),
                    ("supported_features", n(MEDIA_FEATURES + MEDIA_SEEK)),
                ]),
                t - 42.0,
            ),
        ));
        // a scene and a house mode for the quick access chips (P8.11.2)
        states.push((
            r("scene.kino"),
            state(
                "2026-12-01T18:00:00+00:00",
                sorted(vec![("friendly_name", s("Kino"))]),
                t - 7200.0,
            ),
        ));
        // 1.3 features: a camera, two people (one located by an area sensor), a robot
        // vacuum at its dock and a kitchen scene
        states.push((
            r("camera.haustuer"),
            state(
                "idle",
                sorted(vec![("friendly_name", s("Haustür Kamera"))]),
                t - 900.0,
            ),
        ));
        states.push((
            r("binary_sensor.haustuer_bewegung"),
            state(
                "off",
                sorted(vec![
                    ("friendly_name", s("Haustür Bewegung")),
                    ("device_class", s("motion")),
                ]),
                t - 1200.0,
            ),
        ));
        states.push((
            r("person.anna"),
            state(
                "home",
                sorted(vec![("friendly_name", s("Anna Berger"))]),
                t - 5400.0,
            ),
        ));
        states.push((
            r("sensor.anna_bereich"),
            state(
                "wohnzimmer",
                sorted(vec![("friendly_name", s("Anna Bereich"))]),
                t - 600.0,
            ),
        ));
        states.push((
            r("person.ben"),
            state(
                "not_home",
                sorted(vec![("friendly_name", s("Ben Berger"))]),
                t - 9000.0,
            ),
        ));
        states.push((
            r("vacuum.saugroboter"),
            state(
                "docked",
                sorted(vec![
                    ("friendly_name", s("Saugroboter")),
                    ("battery_level", n(100.0)),
                    ("fan_speed", s("balanced")),
                ]),
                t - 3600.0,
            ),
        ));
        states.push((
            r("scene.abendessen"),
            state(
                "2026-12-01T19:00:00+00:00",
                sorted(vec![("friendly_name", s("Abendessen"))]),
                t - 7200.0,
            ),
        ));
        states.push((
            r("input_select.hausmodus"),
            state(
                "Zuhause",
                sorted(vec![
                    ("friendly_name", s("Hausmodus")),
                    (
                        "options",
                        AttrValue::List(vec![s("Zuhause"), s("Abwesend"), s("Nacht")]),
                    ),
                ]),
                t - 3600.0,
            ),
        ));
        // two TTS engines for the announcements' voice (1.2.1)
        for (id, name) in TTS {
            states.push((
                r(id),
                state(
                    "unknown",
                    sorted(vec![("friendly_name", s(name))]),
                    t - 86_400.0,
                ),
            ));
        }
        // the Apple TV's remote (the panel's d-pad, P4.2.3)
        states.push((
            r("remote.wohnzimmer"),
            state(
                "on",
                sorted(vec![("friendly_name", s("Fernseher"))]),
                t - 20.0,
            ),
        ));
        let contact = |name: &str, class: &str| {
            sorted(vec![("friendly_name", s(name)), ("device_class", s(class))])
        };
        // Front door is closed; bedroom window and left terrace patio door leaf are open
        states.push((
            r("binary_sensor.haustuer"),
            state("off", contact("Haustür", "door"), t - 7_200.0),
        ));
        states.push((
            r("binary_sensor.schlafzimmer_fenster"),
            state("on", contact("Schlafzimmerfenster", "window"), t - 720.0),
        ));
        states.push((
            r("binary_sensor.terrasse_links"),
            state("on", contact("Terrassentür links", "window"), t - 360.0),
        ));
        states.push((
            r("binary_sensor.terrasse_rechts"),
            state("off", contact("Terrassentür rechts", "window"), t - 5_400.0),
        ));
        states.push((
            r("binary_sensor.kueche_fenster"),
            state("off", contact("Küchenfenster", "window"), t - 9_600.0),
        ));
        for &(srv, name, up_s) in SERVERS {
            let boot = t as i64 - up_s;
            states.push((
                r(&format!("sensor.{srv}_last_boot")),
                state(
                    &iso8601(boot),
                    sorted(vec![
                        ("friendly_name", s(&format!("{name} Letzter Start"))),
                        ("device_class", s("timestamp")),
                    ]),
                    boot as f64,
                ),
            ));
        }
        for &(srv, c, running) in CONTAINERS {
            states.push((
                r(&format!("binary_sensor.{srv}_{c}")),
                state(
                    if running { "on" } else { "off" },
                    sorted(vec![
                        ("friendly_name", s(c)),
                        ("device_class", s("running")),
                    ]),
                    t - 3_600.0,
                ),
            ));
        }
        states.sort_by(|a, b| a.0.id.as_str().cmp(b.0.id.as_str()));
        Self {
            seed,
            states,
            last_window: Some((t * 1000.0) as u64 / TICK_MS),
        }
    }

    /// Every entity as a full state: the session snapshot.
    pub fn snapshot(&self) -> Vec<EntityDiff> {
        self.states
            .iter()
            .map(|(id, state)| EntityDiff::Add {
                id: id.clone(),
                state: state.clone(),
            })
            .collect()
    }

    /// The entity list for the editor's picker.
    pub fn entity_list(&self) -> Vec<EntityInfo> {
        self.states
            .iter()
            .map(|(id, st)| {
                let raw = id.id.as_str();
                EntityInfo {
                    id: id.clone(),
                    name: match floorlight_protocol::attr(&st.attributes, "friendly_name") {
                        Some(AttrValue::Str(v)) => v.clone(),
                        _ => raw.into(),
                    },
                    device: None,
                    device_id: None,
                    platform: demo_platform(raw).map(Into::into),
                    category: None,
                    hidden: false,
                    area: demo_area(raw).map(Into::into),
                }
            })
            .collect()
    }

    pub fn state(&self, id: &EntityRef) -> Option<&EntityState> {
        self.find(id).map(|i| &self.states[i].1)
    }

    fn find(&self, id: &EntityRef) -> Option<usize> {
        self.states
            .binary_search_by(|(e, _)| e.id.as_str().cmp(id.id.as_str()))
            .ok()
            .filter(|_| id.source == SourceId(0))
    }

    /// The numeric sensors' new values, at most once per [`TICK_MS`]: only the ones whose
    /// shown value changed.
    pub fn tick(&mut self, now_unix_ms: u64) -> Vec<EntityDiff> {
        let window = now_unix_ms / TICK_MS;
        if self.last_window.is_some_and(|w| w >= window) {
            return Vec::new();
        }
        self.last_window = Some(window);
        let t = now_unix_ms as f64 / 1000.0;
        let mut out = Vec::new();
        for (i, sp) in SENSORS.iter().enumerate() {
            let v = fmt(sensor_value(self.seed, i, t), sp.decimals);
            let Some(k) = self.find(&r(sp.id)) else {
                continue;
            };
            let st = &mut self.states[k].1;
            if *st.state == *v {
                continue;
            }
            st.state = v.as_str().into();
            st.last_changed = t;
            st.last_updated = t;
            out.push(EntityDiff::Change {
                id: r(sp.id),
                state: Some(v.as_str().into()),
                set_attrs: Vec::new(),
                remove_attrs: Vec::new(),
                last_changed: Some(t),
                last_updated: Some(t),
            });
        }
        out
    }

    /// Carries out a service call like Home Assistant would. Returns the outcome and the
    /// changed entities (full states).
    pub fn command(&mut self, cmd: &Command, now_unix_s: f64) -> (CommandOutcome, Vec<EntityDiff>) {
        let Command::CallService {
            domain,
            service,
            target,
            data,
            ..
        } = cmd;
        let err = |code: &str, message: String| {
            (
                CommandOutcome::Err {
                    code: code.into(),
                    message: message.into(),
                },
                Vec::new(),
            )
        };
        let Some(k) = self.find(target) else {
            return err(
                "not_found",
                format!("no demo entity {}", target.id.as_str()),
            );
        };
        let num = |key: &str| match floorlight_protocol::attr(data, key) {
            Some(AttrValue::Num(v)) if v.is_finite() => Some(*v),
            _ => None,
        };
        let before = self.states[k].1.clone();
        let mut st = before.clone();
        let set = |st: &mut EntityState, key: &str, v: AttrValue| match st
            .attributes
            .binary_search_by(|(k, _)| (**k).cmp(key))
        {
            Ok(i) => st.attributes[i].1 = v,
            Err(i) => st.attributes.insert(i, (key.into(), v)),
        };
        let unset = |st: &mut EntityState, key: &str| {
            st.attributes.retain(|(k, _)| &**k != key);
        };
        let switch_off = &**service == "turn_off" || (&**service == "toggle" && &*st.state == "on");
        // a player with a position keeps it right across pause and play
        let freeze = |st: &mut EntityState| {
            let pos = |k: &str| match floorlight_protocol::attr(&st.attributes, k) {
                Some(AttrValue::Num(v)) => Some(*v),
                _ => None,
            };
            if let (Some(p), Some(at), Some(d)) = (
                pos("media_position"),
                pos("media_position_updated_at"),
                pos("media_duration"),
            ) {
                let now = if &*st.state == "playing" {
                    (p + now_unix_s - at).min(d)
                } else {
                    p
                };
                set(st, "media_position", n(now.round()));
                set(st, "media_position_updated_at", n(now_unix_s));
            }
        };
        match (&**domain, &**service) {
            ("media_player", "media_play_pause") => {
                freeze(&mut st);
                st.state = if &*st.state == "playing" {
                    "paused"
                } else {
                    "playing"
                }
                .into();
            }
            ("scene" | "script", "turn_on") | ("button", "press") => {}
            ("select" | "input_select", "select_option") => {
                match floorlight_protocol::attr(data, "option") {
                    Some(AttrValue::Str(o)) => st.state = (&**o).into(),
                    _ => return err("invalid", "select_option needs option".into()),
                }
            }
            ("media_player", "media_seek") => match num("seek_position") {
                Some(p) => {
                    set(&mut st, "media_position", n(p.max(0.0)));
                    set(&mut st, "media_position_updated_at", n(now_unix_s));
                }
                None => return err("invalid", "media_seek needs seek_position".into()),
            },
            ("media_player", "join") => {
                let mut members = vec![s(target.id.as_str())];
                if let Some(AttrValue::List(l)) = floorlight_protocol::attr(data, "group_members") {
                    members.extend(l.iter().cloned());
                }
                set(&mut st, "group_members", AttrValue::List(members));
            }
            ("media_player", "unjoin") => {
                set(
                    &mut st,
                    "group_members",
                    AttrValue::List(vec![s(target.id.as_str())]),
                );
            }
            ("media_player", "media_play") => st.state = "playing".into(),
            ("media_player", "media_pause") => st.state = "paused".into(),
            ("media_player", "media_next_track" | "media_previous_track")
            | ("remote", "send_command") => {}
            ("media_player", "turn_off") => st.state = "off".into(),
            ("media_player", "turn_on") => st.state = "idle".into(),
            ("media_player", "volume_set") => match num("volume_level") {
                Some(v) => set(&mut st, "volume_level", n(v.clamp(0.0, 1.0))),
                None => return err("invalid", "volume_set needs volume_level".into()),
            },
            ("media_player", "select_source") => match floorlight_protocol::attr(data, "source") {
                Some(AttrValue::Str(v)) => set(&mut st, "source", s(v)),
                _ => return err("invalid", "select_source needs source".into()),
            },
            ("light" | "switch" | "fan" | "input_boolean", "turn_on" | "turn_off" | "toggle")
                if switch_off =>
            {
                st.state = "off".into();
                if &**domain == "light" {
                    for key in ["brightness", "color_temp_kelvin", "hs_color", "color_mode"] {
                        unset(&mut st, key);
                    }
                }
            }
            ("light" | "switch" | "fan" | "input_boolean", "turn_on" | "toggle") => {
                st.state = "on".into();
                if &**domain == "light" {
                    let lamp = LAMPS.iter().find(|l| l.0 == target.id.as_str());
                    let pct = num("brightness_pct").or_else(|| {
                        let cur = match floorlight_protocol::attr(&before.attributes, "brightness")
                        {
                            Some(AttrValue::Num(b)) => Some(b / 2.55),
                            _ => None,
                        };
                        cur.or(lamp.map(|l| l.3))
                    });
                    set(
                        &mut st,
                        "brightness",
                        n((pct.unwrap_or(100.0).clamp(1.0, 100.0) * 2.55).round()),
                    );
                    if let Some(hs) = floorlight_protocol::attr(data, "hs_color") {
                        set(&mut st, "hs_color", hs.clone());
                        set(&mut st, "color_mode", s("hs"));
                        unset(&mut st, "color_temp_kelvin");
                    } else {
                        let k = num("color_temp_kelvin")
                            .or_else(|| {
                                match floorlight_protocol::attr(
                                    &before.attributes,
                                    "color_temp_kelvin",
                                ) {
                                    Some(AttrValue::Num(k)) => Some(*k),
                                    _ => None,
                                }
                            })
                            .or(lamp.map(|l| l.4))
                            .unwrap_or(3000.0);
                        if floorlight_protocol::attr(&before.attributes, "hs_color").is_none()
                            || num("color_temp_kelvin").is_some()
                        {
                            set(&mut st, "color_temp_kelvin", n(k.clamp(2000.0, 6500.0)));
                            set(&mut st, "color_mode", s("color_temp"));
                            unset(&mut st, "hs_color");
                        }
                    }
                }
            }
            _ => {
                return err(
                    "not_supported",
                    format!("the demo does not do {domain}.{service}"),
                );
            }
        }
        if st.state != before.state {
            st.last_changed = now_unix_s;
        }
        st.last_updated = now_unix_s;
        self.states[k].1 = st.clone();
        (
            CommandOutcome::Ok,
            vec![EntityDiff::Add {
                id: target.clone(),
                state: st,
            }],
        )
    }

    /// The recorder history of `entities` between the two times: two points per minute
    /// for the numeric sensors, none for the others.
    pub fn backfill(
        &self,
        entities: &[EntityRef],
        start_unix_s: i64,
        end_unix_s: i64,
    ) -> Vec<(EntityRef, Vec<(f64, f32)>)> {
        let last = (end_unix_s - 1).div_euclid(60);
        let first = last - (end_unix_s - start_unix_s).div_euclid(60) + 1;
        entities
            .iter()
            .filter(|e| e.source == SourceId(0))
            .filter_map(|e| {
                let i = SENSORS.iter().position(|sp| sp.id == e.id.as_str())?;
                let decimals = SENSORS[i].decimals;
                let mut points = Vec::with_capacity(((last - first + 1).max(0) * 2) as usize);
                for m in first..=last {
                    for off in [5.0, 35.0] {
                        let t = (m * 60) as f64 + off;
                        if t <= end_unix_s as f64 {
                            let v = round_to(sensor_value(self.seed, i, t), decimals);
                            points.push((t, v as f32));
                        }
                    }
                }
                Some((e.clone(), points))
            })
            .collect()
    }
}

/// Sensor `i`'s value at `t` (unix seconds).
fn sensor_value(seed: u64, i: usize, t: f64) -> f64 {
    let sp = &SENSORS[i];
    let k = seed ^ ((i as u64) << 40);
    let p1 = unit(k ^ 0xA5) * std::f64::consts::PI;
    let p2 = unit(k ^ 0x5A) * std::f64::consts::PI;
    let day = (t / 86_400.0 * std::f64::consts::TAU + p1).sin();
    let hour = (t / 3_600.0 * std::f64::consts::TAU * 1.3 + p2).sin();
    let minute = (t / 60.0).floor() as u64;
    let a = unit(k ^ minute);
    let b = unit(k ^ (minute + 1));
    let f = (t / 60.0).fract();
    let jitter = a + (b - a) * f;
    (sp.base + sp.day * day + sp.hour * hour + sp.jitter * jitter).clamp(sp.lo, sp.hi)
}

/// Demo area name for the entity picker so the 1.1.0 room/integration line looks authentic.
fn demo_area(id: &str) -> Option<&'static str> {
    if id.contains("wohnzimmer") {
        Some("Wohnzimmer")
    } else if id.contains("kueche") || id.contains("geschirrspueler") {
        Some("Küche")
    } else if id.contains("schlafzimmer") || id.contains("nachttisch") || id.contains("bett_") {
        Some("Schlafzimmer")
    } else if id.contains("bad") || id.contains("haustuer") {
        Some("Bad")
    } else if id.contains("buero")
        || id.contains("homelab")
        || id.contains("nas_")
        || id.contains("raspberry_pi")
    {
        Some("Büro")
    } else if id.contains("terrasse") || id.contains("aussen_") {
        Some("Terrasse")
    } else {
        None
    }
}

/// Demo integration label for the entity picker.
fn demo_platform(id: &str) -> Option<&'static str> {
    if id.starts_with("light.") {
        Some("hue")
    } else if id.starts_with("media_player.sonos_") {
        Some("sonos")
    } else if id.starts_with("media_player.") || id.starts_with("remote.") {
        Some("apple_tv")
    } else if id.starts_with("binary_sensor.homelab_")
        || id.starts_with("binary_sensor.nas_")
        || id.starts_with("binary_sensor.raspberry_pi_")
        || id.starts_with("sensor.homelab_")
        || id.starts_with("sensor.nas_")
        || id.starts_with("sensor.raspberry_pi_")
    {
        Some("glances")
    } else if id.starts_with("binary_sensor.") {
        Some("matter")
    } else if id.starts_with("sensor.aussen_") {
        Some("weatherflow")
    } else if id.starts_with("sensor.") {
        Some("homematic")
    } else {
        None
    }
}

/// The demo's three server dashboards (Homelab-Server, NAS, Raspberry Pi).
pub fn dashboards() -> Dashboards {
    let tile = |m: Metric, ids: &[String]| Tile::new(m, ids.iter().map(|i| r(i)).collect());
    let disk = |id: String, label: &str| {
        let mut t = Tile::new(Metric::Disk, vec![r(&id)]);
        t.label = Some(label.into());
        t
    };
    let servers = SERVERS
        .iter()
        .map(|&(srv, name, _)| {
            let mut tiles = vec![
                tile(Metric::CpuPercent, &[format!("sensor.{srv}_cpu")]),
                tile(Metric::RamPercent, &[format!("sensor.{srv}_mem")]),
                tile(
                    Metric::Temperature,
                    &[format!("sensor.{srv}_cpu_temperature")],
                ),
                tile(Metric::Load, &[format!("sensor.{srv}_load_1m")]),
                tile(Metric::Uptime, &[format!("sensor.{srv}_last_boot")]),
            ];
            let prefix = format!("sensor.{srv}_fs_");
            for sp in SENSORS.iter().filter(|sp| sp.id.starts_with(&prefix)) {
                let mount = sp.name.rsplit(' ').next().unwrap_or("/");
                tiles.push(disk(sp.id.to_owned(), &format!("Disk {mount}")));
            }
            tiles.push(tile(Metric::NetRx, &[format!("sensor.{srv}_network_rx")]));
            tiles.push(tile(Metric::NetTx, &[format!("sensor.{srv}_network_tx")]));
            let services: Vec<String> = CONTAINERS
                .iter()
                .filter(|c| c.0 == srv)
                .map(|c| format!("binary_sensor.{srv}_{}", c.1))
                .collect();
            if !services.is_empty() {
                tiles.push(tile(Metric::Services, &services));
            }
            ServerDash {
                id: srv.into(),
                name: name.into(),
                tiles,
            }
        })
        .collect();
    Dashboards { servers }
}

/// The demo camera's picture size (1.3).
pub const CAMERA_PICTURE: (u16, u16) = (480, 270);

/// A synthetic camera picture for the demo (1.3): a hallway at dusk seen from above the
/// door, with a little grain that changes with `unix_ms`, so every refresh looks live.
/// RGB8, [`CAMERA_PICTURE`] pixels. Deterministic and allocation-light (one buffer).
pub fn camera_picture(unix_ms: u64) -> ((u16, u16), Vec<u8>) {
    let (w, h) = (usize::from(CAMERA_PICTURE.0), usize::from(CAMERA_PICTURE.1));
    let mut out = Vec::with_capacity(w * h * 3);
    let frame = unix_ms / 10_000;
    let horizon = h as f32 * 0.42;
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 / w as f32, y as f32);
            // wall above the horizon, floor below with converging boards
            let mut c = if fy < horizon {
                let t = fy / horizon;
                [52.0 + 30.0 * t, 58.0 + 30.0 * t, 70.0 + 26.0 * t]
            } else {
                let depth = (fy - horizon) / (h as f32 - horizon);
                let lane = ((fx - 0.5) / (0.05 + depth)).abs() * 6.0;
                let board = if lane.fract() < 0.06 { 0.75 } else { 1.0 };
                let v = (70.0 + 60.0 * depth) * board;
                [v * 0.95, v * 0.85, v * 0.7]
            };
            // a lit doorway in the back wall
            if (0.42..0.58).contains(&fx) && fy > horizon * 0.25 && fy < horizon {
                c = [200.0, 180.0, 140.0];
            }
            // grain from a cheap hash of the pixel and the frame
            let mut n = (x as u64).wrapping_mul(0x9E37_79B9)
                ^ (y as u64).wrapping_mul(0x85EB_CA6B)
                ^ frame.wrapping_mul(0xC2B2_AE35);
            n ^= n >> 15;
            let grain = (n % 17) as f32 - 8.0;
            out.extend(c.iter().map(|v| (v + grain).clamp(0.0, 255.0) as u8));
        }
    }
    // the recording dot, top left
    for y in 10..20 {
        for x in 10..20 {
            let i = (y * w + x) * 3;
            out[i..i + 3].copy_from_slice(&[220, 40, 40]);
        }
    }
    (CAMERA_PICTURE, out)
}

#[cfg(test)]
mod tests {
    /// 1.3: the demo camera's picture has the announced size and changes between
    /// refreshes (10 s apart), so the panel looks live.
    #[test]
    fn camera_picture_is_rgb_and_changes_over_time() {
        let ((w, h), a) = super::camera_picture(0);
        assert_eq!((w, h), super::CAMERA_PICTURE);
        assert_eq!(a.len(), usize::from(w) * usize::from(h) * 3);
        assert_eq!(super::camera_picture(5_000).1, a, "same frame within 10 s");
        assert_ne!(super::camera_picture(10_000).1, a);
    }

    use super::*;
    use floorlight_core::history::HistoryStore;
    use floorlight_protocol::attr;

    const NOW: f64 = 1_795_953_600.0;

    fn call(domain: &str, service: &str, id: &str, data: Attributes) -> Command {
        Command::CallService {
            domain: domain.into(),
            service: service.into(),
            target: r(id),
            data,
            optimistic: None,
        }
    }

    #[test]
    fn demo_is_deterministic() {
        let mut a = DemoSource::new(7, NOW);
        let mut b = DemoSource::new(7, NOW);
        assert_eq!(a.snapshot(), b.snapshot());
        let t = (NOW * 1000.0) as u64 + 3 * TICK_MS;
        let da = a.tick(t);
        assert!(!da.is_empty(), "values move between ticks");
        assert_eq!(da, b.tick(t));
        let c = DemoSource::new(8, NOW);
        assert_ne!(a.snapshot(), c.snapshot(), "another seed, other values");
    }

    #[test]
    fn tick_emits_at_most_once_per_window() {
        let mut d = DemoSource::new(1, NOW);
        let t = (NOW * 1000.0) as u64;
        assert!(d.tick(t).is_empty(), "the snapshot's own window");
        assert!(!d.tick(t + TICK_MS).is_empty());
        assert!(d.tick(t + TICK_MS + 1_000).is_empty());
    }

    #[test]
    fn demo_has_the_mockup_content() {
        let d = DemoSource::new(1, NOW);
        let lamps = d
            .snapshot()
            .iter()
            .filter(|e| e.id().id.as_str().starts_with("light."))
            .count();
        assert_eq!(
            lamps, 10,
            "the ground floor's lamps (1.1.1: no upper floor)"
        );
        let on = LAMPS.iter().filter(|l| l.2).count();
        assert_eq!(on, 5, "5 of 10 lamps on in the showcase demo");
        let door = d.state(&r("binary_sensor.haustuer")).unwrap();
        assert_eq!(&*door.state, "off", "front door closed");
        let bedroom_win = d.state(&r("binary_sensor.schlafzimmer_fenster")).unwrap();
        assert_eq!(&*bedroom_win.state, "on", "bedroom window open");
        let patio_left = d.state(&r("binary_sensor.terrasse_links")).unwrap();
        assert_eq!(&*patio_left.state, "on", "left terrace door open");
        let patio_right = d.state(&r("binary_sensor.terrasse_rechts")).unwrap();
        assert_eq!(&*patio_right.state, "off", "right terrace door closed");
        let tv = d.state(&r("media_player.wohnzimmer")).unwrap();
        assert_eq!(&*tv.state, "playing");
        let sonos_k = d.state(&r("media_player.sonos_kueche")).unwrap();
        assert_eq!(&*sonos_k.state, "playing");
    }

    #[test]
    fn demo_toggle_confirms() {
        let mut d = DemoSource::new(1, NOW);
        let (out, diffs) = d.command(
            &call("light", "turn_on", "light.kueche_spots", vec![]),
            NOW + 1.0,
        );
        assert_eq!(out, CommandOutcome::Ok);
        let EntityDiff::Add { state, .. } = &diffs[0] else {
            panic!("a full state")
        };
        assert_eq!(&*state.state, "on");
        assert_eq!(
            attr(&state.attributes, "brightness"),
            Some(&n(153.0)),
            "60 %"
        );
        assert_eq!(state.last_changed, NOW + 1.0);
        let (_, diffs) = d.command(
            &call("light", "toggle", "light.kueche_spots", vec![]),
            NOW + 2.0,
        );
        let EntityDiff::Add { state, .. } = &diffs[0] else {
            panic!("a full state")
        };
        assert_eq!(&*state.state, "off");
        assert_eq!(attr(&state.attributes, "brightness"), None);
        // brightness and colour temperature as the light panel sends them
        let data = sorted(vec![
            ("brightness_pct", n(20.0)),
            ("color_temp_kelvin", n(5000.0)),
        ]);
        let (_, diffs) = d.command(
            &call("light", "turn_on", "light.kueche_spots", data),
            NOW + 3.0,
        );
        let EntityDiff::Add { state, .. } = &diffs[0] else {
            panic!("a full state")
        };
        assert_eq!(attr(&state.attributes, "brightness"), Some(&n(51.0)));
        assert_eq!(
            attr(&state.attributes, "color_temp_kelvin"),
            Some(&n(5000.0))
        );
    }

    /// P8.4.3: the TV has a remote (the panel's d-pad ring) that accepts commands.
    #[test]
    fn demo_tv_has_a_remote() {
        let mut d = DemoSource::new(1, NOW);
        let tv = d.state(&r("media_player.wohnzimmer")).unwrap();
        assert_eq!(attr(&tv.attributes, "device_class"), Some(&s("tv")));
        assert!(d.state(&r("remote.wohnzimmer")).is_some());
        let (out, _) = d.command(
            &call(
                "remote",
                "send_command",
                "remote.wohnzimmer",
                sorted(vec![("command", s("up"))]),
            ),
            NOW,
        );
        assert_eq!(out, CommandOutcome::Ok);
    }

    #[test]
    fn media_and_unknown_commands() {
        let mut d = DemoSource::new(1, NOW);
        let tv = "media_player.wohnzimmer";
        let (out, _) = d.command(&call("media_player", "media_play_pause", tv, vec![]), NOW);
        assert_eq!(out, CommandOutcome::Ok);
        assert_eq!(&*d.state(&r(tv)).unwrap().state, "paused");
        d.command(
            &call(
                "media_player",
                "volume_set",
                tv,
                sorted(vec![("volume_level", n(0.5))]),
            ),
            NOW,
        );
        assert_eq!(
            attr(&d.state(&r(tv)).unwrap().attributes, "volume_level"),
            Some(&n(0.5))
        );
        let (out, diffs) = d.command(&call("light", "turn_on", "light.nope", vec![]), NOW);
        assert!(matches!(out, CommandOutcome::Err { .. }) && diffs.is_empty());
        let (out, _) = d.command(
            &call("lock", "unlock", "binary_sensor.haustuer", vec![]),
            NOW,
        );
        assert!(matches!(out, CommandOutcome::Err { .. }));
    }

    #[test]
    fn demo_backfill_fills_1440_buckets() {
        let d = DemoSource::new(1, NOW);
        let end = NOW as i64;
        let cpu = r("sensor.homelab_cpu");
        let rows = d.backfill(&[cpu.clone(), r("light.bad_decke")], end - 86_400, end);
        assert_eq!(rows.len(), 1, "only numeric sensors have history");
        let mut store = HistoryStore::new();
        store.set_now(NOW);
        let s = store.bind(&cpu).unwrap();
        store.backfill(s, &rows[0].1);
        let filled = store.buckets(s).1.filter(|b| !b.is_empty()).count();
        assert_eq!(filled, 1_440);
        // the live value continues the history
        let last = rows[0].1.last().unwrap();
        let live = d.state(&cpu).unwrap().state.parse::<f32>().unwrap();
        assert!((last.1 - live).abs() <= 6.0, "{} vs {live}", last.1);
    }

    #[test]
    fn dashboards_bind_demo_entities() {
        let d = DemoSource::new(1, NOW);
        let dash = dashboards();
        assert_eq!(dash.servers.len(), 3);
        for e in dash.entities() {
            assert!(d.state(&e).is_some(), "{} is a demo entity", e.id.as_str());
        }
        let homelab = dash.server("homelab").unwrap();
        assert!(
            homelab
                .tiles
                .iter()
                .any(|t| t.metric == Metric::Services && t.entities.len() == 6)
        );
    }

    #[test]
    fn iso8601_matches_known_dates() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00+00:00");
        assert_eq!(iso8601(1_795_953_600), "2026-11-29T12:00:00+00:00");
    }
}
