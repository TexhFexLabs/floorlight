//! Theme files on the core host (P5.3.1, Q2: A): the built-in Blueprint dark and light
//! themes plus user themes in `<config>/themes/*.toml`, resolved into the palettes sent to
//! every client in `ServerMsg::Theme`. A broken user theme never stops the hub.

use std::collections::BTreeMap;
use std::path::Path;

use floorlight_protocol::HubSettings;
use floorlight_protocol::theme::{ThemeMode, ThemePalette, ThemeSpec};
use serde::Deserialize;

/// User theme files larger than this are skipped.
pub const THEME_MAX_BYTES: u64 = 64 * 1024;

const BUILTIN_DARK: &str = include_str!("../themes/blueprint-dark.toml");
const BUILTIN_LIGHT: &str = include_str!("../themes/blueprint-light.toml");

#[derive(Deserialize)]
struct ThemeFile {
    name: Option<String>,
    dark: Option<bool>,
    #[serde(default)]
    colors: BTreeMap<String, String>,
}

/// One sRGB channel (0–255) → linear.
fn srgb_to_linear(c: u8) -> f32 {
    let c = f32::from(c) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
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
    for (key, value) in &file.colors {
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
            other => {
                warnings.push(format!("{other}: unknown colour key"));
                continue;
            }
        };
        match parse_hex(value) {
            Some(c) => *slot = c,
            None => warnings.push(format!("{key}: `{value}` is not #rrggbb")),
        }
    }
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
    }
}

/// The built-in theme of a base.
fn builtin(dark: bool) -> ThemePalette {
    let (text, name) = if dark {
        (BUILTIN_DARK, "Blueprint dark")
    } else {
        (BUILTIN_LIGHT, "Blueprint light")
    };
    parse_theme(text, |d| empty(name, d))
        .map(|(p, _)| p)
        .expect("the built-in themes parse")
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
    if ["Blueprint dark", "Blueprint light"].contains(&&*p.name) {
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

/// Every theme the core host knows: the two built-ins first, then user themes by file
/// name.
#[derive(Clone, Debug)]
pub struct ThemeLibrary {
    themes: Vec<ThemePalette>,
}

impl ThemeLibrary {
    /// The built-ins plus the `*.toml` files in `dir` (if given). Returns the warnings to
    /// log; never fails.
    pub fn load(dir: Option<&Path>) -> (Self, Vec<String>) {
        let mut themes = vec![builtin(true), builtin(false)];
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

    fn by_name(&self, name: Option<&str>, dark: bool, warnings: &mut Vec<String>) -> ThemePalette {
        let fallback = &self.themes[if dark { 0 } else { 1 }];
        match name {
            None => fallback.clone(),
            Some(n) => match self.themes.iter().find(|t| &*t.name == n) {
                Some(t) => t.clone(),
                None => {
                    warnings.push(format!("theme `{n}` not found; using `{}`", fallback.name));
                    fallback.clone()
                }
            },
        }
    }

    /// The spec for the clients from the hub settings (unknown names fall back to the
    /// built-in theme of that base, with a warning).
    pub fn spec(&self, settings: &HubSettings) -> (ThemeSpec, Vec<String>) {
        let mut warnings = Vec::new();
        let spec = ThemeSpec {
            mode: ThemeMode::parse(settings.theme.as_deref()),
            dark: self.by_name(settings.theme_dark.as_deref(), true, &mut warnings),
            light: self.by_name(settings.theme_light.as_deref(), false, &mut warnings),
            available: self
                .themes
                .iter()
                .map(|t| floorlight_protocol::theme::ThemeEntry {
                    name: t.name.clone(),
                    dark: t.dark,
                })
                .collect(),
        };
        (spec, warnings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phase 1–4 placeholder palette (linear).
    const PLACEHOLDER: [[f32; 3]; 5] = [
        [0.008, 0.016, 0.035],
        [0.30, 0.42, 0.60],
        [0.05, 0.08, 0.14],
        [0.20, 0.30, 0.45],
        [0.70, 0.85, 1.00],
    ];

    fn settings() -> HubSettings {
        HubSettings {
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
        }
    }

    #[test]
    fn builtin_dark_matches_the_placeholder() {
        let p = builtin(true);
        for (got, want) in [p.background, p.wall, p.floor, p.block, p.edge]
            .iter()
            .zip(PLACEHOLDER)
        {
            for c in 0..3 {
                // ± 1/255 in sRGB is about this much in linear at these values
                assert!((got[c] - want[c]).abs() < 0.006, "{got:?} vs {want:?}");
            }
        }
        assert!(p.dark);
        assert!(!builtin(false).dark);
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
        assert_eq!(lib.themes.len(), 2);
    }

    /// Review M4: a symlink to something that is not a regular file is refused.
    #[cfg(unix)]
    #[test]
    fn special_files_are_skipped() {
        let dir = tempdir();
        std::os::unix::fs::symlink("/dev/zero", dir.join("zero.toml")).unwrap();
        std::fs::create_dir(dir.join("adir.toml")).unwrap();
        let (lib, w) = ThemeLibrary::load(Some(&dir));
        assert_eq!(lib.themes.len(), 2);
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
            "name = \"Blueprint dark\"\n[colors]\nwall = \"#ff0000\"\n",
        )
        .unwrap();
        let (lib, w) = ThemeLibrary::load(Some(&dir));
        assert!(w.iter().any(|w| w.contains("exists already")), "{w:?}");
        assert_eq!(lib.themes[0].wall, builtin(true).wall);
        assert_eq!(lib.themes.len(), 2);
    }

    #[test]
    fn unreadable_dir_gives_builtins_only() {
        let dir = tempdir();
        let file = dir.join("not-a-dir");
        std::fs::write(&file, "x").unwrap();
        let (lib, w) = ThemeLibrary::load(Some(&file));
        assert_eq!(lib.themes.len(), 2);
        assert_eq!(w.len(), 1, "{w:?}");
        let (lib, w) = ThemeLibrary::load(Some(&dir.join("missing")));
        assert_eq!((lib.themes.len(), w.len()), (2, 0), "a missing dir is fine");
        // broken TOML is reported, the hub carries on
        std::fs::write(dir.join("broken.toml"), "name = ").unwrap();
        let (lib, w) = ThemeLibrary::load(Some(&dir));
        assert_eq!(lib.themes.len(), 2);
        assert!(w.iter().any(|w| w.contains("broken.toml")));
    }

    #[test]
    fn spec_follows_hub_settings() {
        let (lib, _) = ThemeLibrary::load(None);
        let mut s = settings();
        let (spec, w) = lib.spec(&s);
        assert_eq!(spec.mode, ThemeMode::Auto);
        assert!(w.is_empty());
        assert_eq!(spec.available.len(), 2);
        assert!(
            spec.available[0].dark && !spec.available[1].dark,
            "review N5"
        );
        s.theme = Some("light".into());
        s.theme_dark = Some("nope".into());
        let (spec, w) = lib.spec(&s);
        assert_eq!(spec.mode, ThemeMode::Light);
        assert_eq!(&*spec.dark.name, "Blueprint dark");
        assert_eq!(&*spec.light.name, "Blueprint light");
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
