//! Theme files on the core host (P5.3.1, Q2: A; themes v2: ADR 0041; themes v3: ADR 0056):
//! the eleven built-in themes plus user themes in `<config>/themes/*.toml`, resolved into the
//! palettes sent to every client in `ServerMsg::Theme`. A broken user theme never stops
//! the hub.

use std::collections::BTreeMap;
use std::path::Path;

use floorlight_protocol::HubSettings;
use floorlight_protocol::theme::{ThemeMode, ThemePalette, ThemeSpec, srgb_to_linear};
use serde::Deserialize;

/// User theme files larger than this are skipped.
pub const THEME_MAX_BYTES: u64 = 64 * 1024;

/// The built-in themes (ADR 0041, ADR 0056, ADR 0060), defaults first: Mono Dark (dark),
/// Mono Light (light).
const BUILTINS: [&str; 11] = [
    include_str!("../themes/mono-dark.toml"),
    include_str!("../themes/mono-light.toml"),
    include_str!("../themes/obsidian.toml"),
    include_str!("../themes/papier.toml"),
    include_str!("../themes/graphit-lime.toml"),
    include_str!("../themes/terminal.toml"),
    include_str!("../themes/ember.toml"),
    include_str!("../themes/blueprint-nacht.toml"),
    include_str!("../themes/neon.toml"),
    include_str!("../themes/fjord.toml"),
    include_str!("../themes/sand.toml"),
];

/// The default dark and light theme.
pub const DEFAULT_DARK: &str = "Mono Dark";
pub const DEFAULT_LIGHT: &str = "Mono Light";

/// The themes before phase 8 and what they became (ADR 0041).
const RENAMED: [(&str, &str); 2] = [
    ("Blueprint dark", "Blueprint Nacht"),
    ("Blueprint light", "Papier"),
];

/// The current name of a theme a setting names: the removed Blueprint themes map to their
/// successors, everything else stays.
pub fn migrate_theme_name(name: &str) -> &str {
    RENAMED
        .iter()
        .find(|(old, _)| *old == name)
        .map_or(name, |(_, new)| new)
}

/// Optional colour keys that travel by name in `ThemePalette::extra`.
const EXTRA_KEYS: [&str; 1] = ["glass"];

#[derive(Deserialize)]
struct ThemeFile {
    name: Option<String>,
    dark: Option<bool>,
    /// `"sans"` (default) or `"mono"`.
    font: Option<String>,
    /// Glow on the edge lines, 0–1 (ADR 0056, 0077).
    edge_glow: Option<f32>,
    #[serde(default)]
    colors: BTreeMap<String, String>,
}

/// `#rrggbb` or `#rrggbbaa` (sRGB, alpha linear) → linear RGBA.
pub fn parse_hex(s: &str) -> Option<[f32; 4]> {
    let h = s.trim().strip_prefix('#')?;
    if !(h.len() == 6 || h.len() == 8) || !h.is_ascii() {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    let a = if h.len() == 8 {
        f32::from(byte(6)?) / 255.0
    } else {
        1.0
    };
    Some([
        srgb_to_linear(byte(0)?),
        srgb_to_linear(byte(2)?),
        srgb_to_linear(byte(4)?),
        a,
    ])
}

/// Parses a theme file. Missing colours come from `fallback(dark)` (the built-in theme of
/// the same base); a bad colour is reported (`key: …`) and falls back too. A file
/// without a `name` or that is not TOML is an error.
pub fn parse_theme(
    text: &str,
    fallback: impl Fn(bool) -> ThemePalette,
) -> Result<(ThemePalette, Vec<String>), String> {
    let file: ThemeFile = toml::from_str(text).map_err(|e| e.message().to_string())?;
    let name = file
        .name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .ok_or("the theme has no `name`")?;
    let dark = file.dark.unwrap_or(true);
    let mut p = fallback(dark);
    p.name = name.into();
    p.dark = dark;
    let mut warnings = Vec::new();
    p.mono = match file.font.as_deref().map(str::trim) {
        None | Some("sans") => false,
        Some("mono") => true,
        Some(other) => {
            warnings.push(format!("font: `{other}` is not sans or mono"));
            false
        }
    };
    p.edge_glow = match file.edge_glow {
        None => 0.0,
        Some(g) if g.is_finite() => g.clamp(0.0, 1.0),
        Some(_) => {
            warnings.push("edge_glow: not a number between 0 and 1".into());
            0.0
        }
    };
    let mut given: Vec<&str> = Vec::new();
    for (key, value) in &file.colors {
        // named colours after 1.1 travel in `extra` (ADR 0051): the blurred glass tint,
        // with its alpha (themes v3, ADR 0056)
        if EXTRA_KEYS.contains(&key.as_str()) {
            match parse_hex(value) {
                Some(c) => p.extra.push((key.as_str().into(), c)),
                None => warnings.push(format!("{key}: `{value}` is not #rrggbb or #rrggbbaa")),
            }
            continue;
        }
        let slot = match key.as_str() {
            "background" => &mut p.background,
            "wall" => &mut p.wall,
            "floor" => &mut p.floor,
            "block" => &mut p.block,
            "edge" => &mut p.edge,
            "accent" => &mut p.accent,
            "text" => &mut p.text,
            "panel" => &mut p.panel,
            "warn" => &mut p.warn,
            "surface" => &mut p.surface,
            "card" => &mut p.card,
            "dim" => &mut p.dim,
            "faint" => &mut p.faint,
            "on_accent" => &mut p.on_accent,
            "ok" => &mut p.ok,
            "alert" => &mut p.alert,
            "info" => &mut p.info,
            "glow" => &mut p.glow,
            "outdoor_floor" => &mut p.outdoor_floor,
            other => {
                warnings.push(format!("{other}: unknown colour key"));
                continue;
            }
        };
        match parse_hex(value) {
            Some(c) => {
                *slot = c;
                given.push(key.as_str());
            }
            None => warnings.push(format!("{key}: `{value}` is not #rrggbb")),
        }
    }
    // the optional colours follow this file's core colours, not the fallback's
    p.derive_missing(|k| given.contains(&k));
    Ok((p, warnings))
}

fn empty(name: &str, dark: bool) -> ThemePalette {
    ThemePalette {
        name: name.into(),
        dark,
        background: [0.0, 0.0, 0.0, 1.0],
        wall: [0.5; 4],
        floor: [0.5; 4],
        block: [0.5; 4],
        edge: [1.0; 4],
        accent: [1.0; 4],
        text: [1.0; 4],
        panel: [0.0, 0.0, 0.0, 1.0],
        warn: [1.0, 0.5, 0.0, 1.0],
        ..ThemePalette::default()
    }
}

/// Every built-in theme, parsed (defaults first).
fn builtins() -> Vec<ThemePalette> {
    BUILTINS
        .iter()
        .map(|text| {
            parse_theme(text, |d| empty("builtin", d))
                .map(|(p, _)| p)
                .expect("the built-in themes parse")
        })
        .collect()
}

/// The default built-in theme of a base (the fallback for missing keys).
fn builtin(dark: bool) -> ThemePalette {
    let text = if dark { BUILTINS[0] } else { BUILTINS[1] };
    parse_theme(text, |d| empty("builtin", d))
        .map(|(p, _)| p)
        .expect("the built-in themes parse")
}

/// Whether `name` is (or was) a built-in theme's name.
fn is_builtin_name(name: &str) -> bool {
    RENAMED.iter().any(|(old, _)| *old == name) || builtins().iter().any(|t| &*t.name == name)
}

/// A file name for a theme name: lowercase ASCII letters and digits, `-` between words.
pub fn theme_slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_owned();
    if out.is_empty() { "theme".into() } else { out }
}

/// Why a theme import was refused (phase 6 review I5: the client shows a translated
/// message; the details stay in the log).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemeImportError {
    TooLarge,
    /// The parser's message (names the bad key).
    Invalid(String),
    BuiltinName(String),
    Write(String),
    NoConfig,
}

impl ThemeImportError {
    pub fn notice(&self) -> floorlight_protocol::Notice {
        use floorlight_protocol::Notice;
        match self {
            Self::TooLarge => {
                Notice::new("theme-error-too-large").arg("kib", THEME_MAX_BYTES / 1024)
            }
            Self::Invalid(d) => Notice::new("theme-error-invalid").arg("detail", d),
            Self::BuiltinName(n) => Notice::new("theme-error-builtin").arg("name", n),
            Self::Write(_) => Notice::new("theme-error-write"),
            Self::NoConfig => Notice::new("theme-error-no-config"),
        }
    }
}

/// The checks of [`import_theme`] without writing: size, every key valid, no built-in name.
pub fn check_theme(text: &str) -> Result<(), ThemeImportError> {
    if text.len() as u64 > THEME_MAX_BYTES {
        return Err(ThemeImportError::TooLarge);
    }
    let (p, warnings) = parse_theme(text, builtin).map_err(ThemeImportError::Invalid)?;
    if let Some(w) = warnings.first() {
        return Err(ThemeImportError::Invalid(w.clone()));
    }
    if is_builtin_name(&p.name) {
        return Err(ThemeImportError::BuiltinName(p.name.to_string()));
    }
    Ok(())
}

/// Adds a user theme from the settings (P6.1.1): at most [`THEME_MAX_BYTES`], valid TOML
/// with a name that is not a built-in one, every colour key and value valid. Written
/// atomically to `<dir>/<slug>.toml` (an existing file of that name is replaced).
pub fn import_theme(dir: &Path, text: &str) -> Result<std::path::PathBuf, ThemeImportError> {
    check_theme(text)?;
    let (p, _) = parse_theme(text, builtin).map_err(ThemeImportError::Invalid)?;
    let io = |e: std::io::Error| ThemeImportError::Write(e.to_string());
    std::fs::create_dir_all(dir).map_err(io)?;
    let path = dir.join(format!("{}.toml", theme_slug(&p.name)));
    let tmp = dir.join(format!(".{}.tmp", theme_slug(&p.name)));
    std::fs::write(&tmp, text).map_err(io)?;
    std::fs::rename(&tmp, &path).map_err(io)?;
    Ok(path)
}

/// Reads a regular file of at most [`THEME_MAX_BYTES`] (review M4): special files (a
/// FIFO, `/dev/zero` behind a symlink, a directory) are refused before reading, and the
/// read itself is bounded, so a file that grows meanwhile cannot make it unbounded.
fn read_bounded(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("not a regular file; skipped".into());
    }
    if meta.len() > THEME_MAX_BYTES {
        return Err("larger than 64 KiB; skipped".into());
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(THEME_MAX_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    if text.len() as u64 > THEME_MAX_BYTES {
        return Err("larger than 64 KiB; skipped".into());
    }
    Ok(text)
}

/// Every theme the core host knows: the built-ins first (the two defaults leading), then
/// user themes by file name.
#[derive(Clone, Debug)]
pub struct ThemeLibrary {
    themes: Vec<ThemePalette>,
}

impl ThemeLibrary {
    /// The built-ins plus the `*.toml` files in `dir` (if given). Returns the warnings to
    /// log; never fails.
    pub fn load(dir: Option<&Path>) -> (Self, Vec<String>) {
        let mut themes = builtins();
        let mut warnings = Vec::new();
        let entries = match dir.map(std::fs::read_dir) {
            None => None,
            Some(Ok(e)) => Some(e),
            Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => None,
            Some(Err(e)) => {
                warnings.push(format!("{}: {e}", dir.unwrap_or(Path::new("")).display()));
                None
            }
        };
        let mut files: Vec<_> = entries
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .collect();
        files.sort();
        for path in files {
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            let text = match read_bounded(&path) {
                Ok(t) => t,
                Err(e) => {
                    warnings.push(format!("{file}: {e}"));
                    continue;
                }
            };
            match parse_theme(&text, builtin) {
                Ok((p, w)) => {
                    warnings.extend(w.into_iter().map(|w| format!("{file}: {w}")));
                    if themes.iter().any(|t| t.name == p.name) {
                        warnings.push(format!(
                            "{file}: a theme named `{}` exists already; skipped",
                            p.name
                        ));
                    } else {
                        themes.push(p);
                    }
                }
                Err(e) => warnings.push(format!("{file}: {e}")),
            }
        }
        (Self { themes }, warnings)
    }

    /// The current name of the theme `name` names for base `dark`: a known theme of
    /// that base keeps its name; an unknown one (with a warning) and `None` give the
    /// built-in default of the base.
    fn resolve_name(&self, name: Option<&str>, dark: bool, warnings: &mut Vec<String>) -> Box<str> {
        let fallback = &self.themes[if dark { 0 } else { 1 }];
        let Some(n) = name.map(migrate_theme_name) else {
            return fallback.name.clone();
        };
        match self.themes.iter().find(|t| t.dark == dark && &*t.name == n) {
            Some(t) => t.name.clone(),
            None => {
                warnings.push(format!("theme `{n}` not found; using `{}`", fallback.name));
                fallback.name.clone()
            }
        }
    }

    /// The spec for the clients (themes v3, ADR 0056): every palette, and the admin
    /// defaults from the hub settings (unknown names fall back to the built-in theme of
    /// that base, with a warning). Each device picks its own theme from the palettes.
    pub fn spec(&self, settings: &HubSettings) -> (ThemeSpec, Vec<String>) {
        let mut warnings = Vec::new();
        let spec = ThemeSpec {
            palettes: self.themes.clone(),
            default_mode: ThemeMode::parse(settings.theme.as_deref()),
            default_dark: self.resolve_name(settings.theme_dark.as_deref(), true, &mut warnings),
            default_light: self.resolve_name(settings.theme_light.as_deref(), false, &mut warnings),
        };
        (spec, warnings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> HubSettings {
        HubSettings {
            addon: false,
            tts_engine: None,
            tts_language: None,
            tts_voices: Vec::new(),
            quick: Vec::new(),
            ha_url: None,
            theme: None,
            theme_dark: None,
            theme_light: None,
            port: 7420,
            web: true,
            has_token: false,
            credentials_allowed: false,
            house: None,
            houses: Vec::new(),
            alerts: Default::default(),
        }
    }

    fn hex(h: u32) -> [f32; 4] {
        floorlight_protocol::theme::rgb(h)
    }

    #[test]
    fn builtin_themes_parse_with_mockup_values() {
        let all = builtins();
        let names: Vec<&str> = all.iter().map(|t| &*t.name).collect();
        assert_eq!(
            names,
            [
                "Mono Dark",
                "Mono Light",
                "Obsidian",
                "Papier",
                "Graphit Lime",
                "Terminal",
                "Ember",
                "Blueprint Nacht",
                "Neon",
                "Fjord",
                "Sand"
            ]
        );
        let m = &all[0];
        assert!(m.dark && !all[1].dark);
        assert_eq!(m.background, hex(0x000000));
        assert_eq!(all[1].panel, hex(0xffffff));
        let o = &all[2];
        assert_eq!(o.background, hex(0x050506));
        assert_eq!(o.glow, hex(0xffd59a));
        assert_eq!(o.on_accent, hex(0x0a0a0b));
        assert_eq!(all[3].card, hex(0xf4f4f0));
        assert!(
            all.iter()
                .filter(|t| !t.dark)
                .map(|t| &*t.name)
                .eq(["Mono Light", "Papier", "Sand"]),
            "Mono Light, Papier and Sand are the light ones"
        );
    }

    /// Themes v3 (ADR 0056): Neon, Fjord and Sand join the six themes of ADR 0041, with
    /// the candidate values (`outdoor_floor` per ADR 0051).
    #[test]
    fn builtin_themes_are_eleven() {
        let all = builtins();
        assert_eq!(all.len(), 11);
        let by = |n: &str| all.iter().find(|t| &*t.name == n).unwrap();
        assert_eq!(by("Neon").accent, hex(0xff3dc8));
        assert_eq!(by("Neon").edge, hex(0x3de4ff));
        assert_eq!(by("Fjord").background, hex(0x0e1217));
        assert_eq!(by("Sand").accent, hex(0xc2562f));
        assert!(by("Neon").dark && by("Fjord").dark && !by("Sand").dark);
    }

    /// Themes v3: every palette travels, so each device picks its own; the admin
    /// defaults name existing themes.
    #[test]
    fn theme_spec_carries_every_palette() {
        let (lib, _) = ThemeLibrary::load(None);
        let mut s = settings();
        s.theme_dark = Some("Neon".into());
        s.theme_light = Some("Sand".into());
        let (spec, w) = lib.spec(&s);
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(spec.palettes.len(), 11);
        assert_eq!(spec.palettes, builtins());
        assert_eq!(
            (&*spec.default_dark, &*spec.default_light),
            ("Neon", "Sand")
        );
        // a light theme named as the dark default is not taken
        s.theme_dark = Some("Sand".into());
        let (spec, w) = lib.spec(&s);
        assert_eq!(&*spec.default_dark, DEFAULT_DARK);
        assert_eq!(w.len(), 1, "{w:?}");
    }

    #[test]
    fn defaults_are_the_mono_themes() {
        let (lib, _) = ThemeLibrary::load(None);
        let (spec, w) = lib.spec(&settings());
        assert!(w.is_empty());
        assert_eq!(&*spec.default_dark, DEFAULT_DARK);
        assert_eq!(&*spec.default_light, DEFAULT_LIGHT);
    }

    #[test]
    fn terminal_is_mono() {
        let all = builtins();
        for t in &all {
            assert_eq!(t.mono, &*t.name == "Terminal", "{}", t.name);
        }
        let (_, w) = parse_theme("name = \"X\"\nfont = \"serif\"\n", builtin).unwrap();
        assert!(w.iter().any(|w| w.contains("font")), "{w:?}");
    }

    /// A theme file from before phase 8 still loads; its new colours come from its own core
    /// colours (ADR 0041).
    #[test]
    fn missing_optional_keys_are_derived() {
        let old = "name = \"Old\"\ndark = true\n[colors]\nbackground = \"#162235\"\n\
                   wall = \"#95adcb\"\nfloor = \"#3f5069\"\nblock = \"#7c95b3\"\n\
                   edge = \"#daedff\"\naccent = \"#5cc8ff\"\ntext = \"#e6eef8\"\n\
                   panel = \"#0b1424\"\nwarn = \"#ffb84d\"\n";
        let (p, w) = parse_theme(old, builtin).unwrap();
        assert!(w.is_empty(), "{w:?}");
        let card = floorlight_protocol::theme::mix_oklab(hex(0x0b1424), hex(0xe6eef8), 0.06);
        assert_eq!(p.card, card);
        assert_eq!(p.glow, hex(0xffd59a));
        assert_ne!(p.card, builtin(true).card, "not Obsidian's card");
        // P9.2: the outdoor floor follows this file's floor, not Obsidian's
        let floor = hex(0x3f5069);
        let derived = ThemePalette {
            dark: true,
            floor,
            ..ThemePalette::default()
        }
        .derived();
        assert_eq!(p.outdoor_floor, derived.outdoor_floor);
        assert_ne!(p.outdoor_floor, builtin(true).outdoor_floor);
    }

    /// P9.2 (ADR 0051): every built-in theme sets its own `outdoor_floor`.
    #[test]
    fn builtin_themes_set_outdoor_floor() {
        for text in BUILTINS {
            assert!(text.contains("\noutdoor_floor = \"#"), "{text}");
        }
        // every built-in's value is its own floor's derivation, to 1/255 (review M7)
        for t in builtins() {
            let derived = ThemePalette {
                dark: t.dark,
                floor: t.floor,
                ..ThemePalette::default()
            }
            .derived();
            let srgb = |l: f32| {
                let s = if l <= 0.003_130_8 {
                    l * 12.92
                } else {
                    1.055 * l.powf(1.0 / 2.4) - 0.055
                };
                (s * 255.0).round()
            };
            for c in 0..3 {
                assert!(
                    (srgb(t.outdoor_floor[c]) - srgb(derived.outdoor_floor[c])).abs() <= 1.0,
                    "{}: {:?} vs {:?}",
                    t.name,
                    t.outdoor_floor,
                    derived.outdoor_floor
                );
            }
        }
        assert_eq!(builtins()[0].outdoor_floor, hex(0x1f241d));
        assert_eq!(builtins()[2].outdoor_floor, hex(0x212723));
        let (p, w) = parse_theme(
            "name = \"X\"\n[colors]\noutdoor_floor = \"#102030\"\n",
            builtin,
        )
        .unwrap();
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(p.outdoor_floor, hex(0x102030));
    }

    #[test]
    fn old_blueprint_setting_migrates() {
        assert_eq!(migrate_theme_name("Blueprint dark"), "Blueprint Nacht");
        assert_eq!(migrate_theme_name("Blueprint light"), "Papier");
        assert_eq!(migrate_theme_name("Ember"), "Ember");
        let (lib, _) = ThemeLibrary::load(None);
        let mut s = settings();
        s.theme_dark = Some("Blueprint dark".into());
        s.theme_light = Some("Blueprint light".into());
        let (spec, w) = lib.spec(&s);
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(&*spec.default_dark, "Blueprint Nacht");
        assert_eq!(&*spec.default_light, "Papier");
    }

    /// Themes v3 (P10.4.3): `edge_glow` is read and kept within 0–1; Neon and, softer,
    /// Mono Dark set it (the neon plan look, ADR 0077).
    #[test]
    fn edge_glow_is_read_and_clamped() {
        let glow = |text: &str| parse_theme(text, builtin).unwrap().0.edge_glow;
        assert_eq!(glow("name = \"A\"\n"), 0.0);
        assert_eq!(glow("name = \"A\"\nedge_glow = 0.4\n"), 0.4);
        assert_eq!(glow("name = \"A\"\nedge_glow = 3.0\n"), 1.0);
        assert_eq!(glow("name = \"A\"\nedge_glow = -1.0\n"), 0.0);
        let all = builtins();
        assert!(
            all.iter()
                .all(|t| (t.edge_glow > 0.0) == matches!(&*t.name, "Neon" | "Mono Dark"))
        );
        let glow_of = |name: &str| all.iter().find(|t| &*t.name == name).unwrap().edge_glow;
        assert_eq!(glow_of("Neon"), 0.6);
        assert_eq!(glow_of("Mono Dark"), 0.4);
    }

    /// Themes v3: `glass` (with alpha) is a named extra colour, not a protocol field.
    #[test]
    fn glass_key_is_an_extra_colour() {
        let (p, w) =
            parse_theme("name = \"G\"\n[colors]\nglass = \"#ffffff80\"\n", builtin).unwrap();
        assert!(w.is_empty(), "{w:?}");
        let g = p.extra_colour("glass").unwrap();
        assert_eq!(g[..3], [1.0, 1.0, 1.0]);
        assert!((g[3] - 128.0 / 255.0).abs() < 1e-6);
        let sand = builtins().into_iter().find(|t| &*t.name == "Sand").unwrap();
        assert!(sand.extra_colour("glass").is_some_and(|g| g[3] > 0.8));
        let neon = builtins().into_iter().find(|t| &*t.name == "Neon").unwrap();
        assert_eq!(neon.wall, hex(0x4a3d9c), "owner, preview P10.4.2");
    }

    #[test]
    fn missing_keys_fall_back_to_the_builtin_base() {
        let text = "name = \"Mine\"\ndark = false\n[colors]\naccent = \"#ff0000\"\n";
        let (p, w) = parse_theme(text, builtin).unwrap();
        assert!(w.is_empty(), "missing keys are allowed: {w:?}");
        let light = builtin(false);
        assert_eq!(p.wall, light.wall);
        assert_eq!(p.background, light.background);
        assert_eq!(p.accent, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(&*p.name, "Mine");
    }

    #[test]
    fn bad_hex_is_reported_with_key() {
        let dir = tempdir();
        std::fs::write(
            dir.join("red.toml"),
            "name = \"Red\"\n[colors]\nwall = \"#zz0000\"\n",
        )
        .unwrap();
        let (lib, w) = ThemeLibrary::load(Some(&dir));
        assert!(
            w.iter()
                .any(|w| w.contains("red.toml") && w.contains("wall")),
            "{w:?}"
        );
        let red = lib.themes.iter().find(|t| &*t.name == "Red").unwrap();
        assert_eq!(red.wall, builtin(true).wall);
    }

    #[test]
    fn oversize_file_is_skipped() {
        let dir = tempdir();
        let big = format!("name = \"Big\"\n# {}\n", "x".repeat(70 * 1024));
        std::fs::write(dir.join("big.toml"), big).unwrap();
        let (lib, w) = ThemeLibrary::load(Some(&dir));
        assert!(
            w.iter()
                .any(|w| w.contains("big.toml") && w.contains("64 KiB"))
        );
        assert_eq!(lib.themes.len(), 11);
    }

    /// Review M4: a symlink to something that is not a regular file is refused.
    #[cfg(unix)]
    #[test]
    fn special_files_are_skipped() {
        let dir = tempdir();
        std::os::unix::fs::symlink("/dev/zero", dir.join("zero.toml")).unwrap();
        std::fs::create_dir(dir.join("adir.toml")).unwrap();
        let (lib, w) = ThemeLibrary::load(Some(&dir));
        assert_eq!(lib.themes.len(), 11);
        assert!(
            w.iter()
                .any(|w| w.contains("zero.toml") && w.contains("regular")),
            "{w:?}"
        );
    }

    /// Phase 6 plan, Task 6.1.1: themes imported from the settings.
    #[test]
    fn import_theme_validates_and_writes() {
        let dir = std::env::temp_dir().join(format!("fl-theme-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ok = "name = \"Ocean Night\"\ndark = true\n[colors]\naccent = \"#00aaff\"\n";
        let path = import_theme(&dir, ok).unwrap();
        assert_eq!(path, dir.join("ocean-night.toml"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), ok);
        let (lib, _) = ThemeLibrary::load(Some(&dir));
        assert!(lib.themes.iter().any(|t| &*t.name == "Ocean Night"));
        // bad colour: refused with the key named
        let bad = "name = \"Bad\"\n[colors]\nwall = \"#zz0000\"\n";
        let e = import_theme(&dir, bad).unwrap_err();
        assert!(
            matches!(&e, ThemeImportError::Invalid(d) if d.contains("wall")),
            "{e:?}"
        );
        assert_eq!(&*e.notice().key, "theme-error-invalid");
        assert!(!dir.join("bad.toml").exists());
        // a built-in name and an oversized file are refused
        assert_eq!(
            import_theme(&dir, "name = \"Blueprint dark\"\n"),
            Err(ThemeImportError::BuiltinName("Blueprint dark".into()))
        );
        let big = format!("name = \"Big\"\n# {}\n", "x".repeat(70 * 1024));
        assert!(import_theme(&dir, &big).is_err());
        assert!(import_theme(&dir, "not toml = = =").is_err());
    }

    #[test]
    fn builtin_wins_name_clash() {
        let dir = tempdir();
        std::fs::write(
            dir.join("fake.toml"),
            "name = \"Obsidian\"\n[colors]\nwall = \"#ff0000\"\n",
        )
        .unwrap();
        let (lib, w) = ThemeLibrary::load(Some(&dir));
        assert!(w.iter().any(|w| w.contains("exists already")), "{w:?}");
        assert_eq!(lib.themes[0].wall, builtin(true).wall);
        assert_eq!(lib.themes.len(), 11);
    }

    #[test]
    fn unreadable_dir_gives_builtins_only() {
        let dir = tempdir();
        let file = dir.join("not-a-dir");
        std::fs::write(&file, "x").unwrap();
        let (lib, w) = ThemeLibrary::load(Some(&file));
        assert_eq!(lib.themes.len(), 11);
        assert_eq!(w.len(), 1, "{w:?}");
        let (lib, w) = ThemeLibrary::load(Some(&dir.join("missing")));
        assert_eq!(
            (lib.themes.len(), w.len()),
            (11, 0),
            "a missing dir is fine"
        );
        // broken TOML is reported, the hub carries on
        std::fs::write(dir.join("broken.toml"), "name = ").unwrap();
        let (lib, w) = ThemeLibrary::load(Some(&dir));
        assert_eq!(lib.themes.len(), 11);
        assert!(w.iter().any(|w| w.contains("broken.toml")));
    }

    #[test]
    fn spec_follows_hub_settings() {
        let (lib, _) = ThemeLibrary::load(None);
        let mut s = settings();
        let (spec, w) = lib.spec(&s);
        assert_eq!(spec.default_mode, ThemeMode::Auto);
        assert!(w.is_empty());
        assert_eq!(spec.palettes.len(), 11);
        assert!(spec.palettes[0].dark && !spec.palettes[1].dark, "review N5");
        s.theme = Some("light".into());
        s.theme_dark = Some("nope".into());
        let (spec, w) = lib.spec(&s);
        assert_eq!(spec.default_mode, ThemeMode::Light);
        assert_eq!(&*spec.default_dark, DEFAULT_DARK);
        assert_eq!(&*spec.default_light, DEFAULT_LIGHT);
        assert!(w.iter().any(|w| w.contains("nope")), "{w:?}");
    }

    /// A fresh directory under the system temp dir (no `tempfile` dependency).
    fn tempdir() -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!(
            "floorlight-themes-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
}
