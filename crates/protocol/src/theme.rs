//! Themes on the wire (P5.3.1, Q2: A): the core host parses the theme files and sends the
//! two resolved palettes plus the mode; clients pick dark or light from the mode and the
//! sun.

use serde::{Deserialize, Serialize};

/// Which palette the clients show.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    /// Light by day, dark by night (sunrise/sunset from the sun); dark without a sun.
    #[default]
    Auto,
    Dark,
    Light,
}

impl ThemeMode {
    /// `"auto"`, `"dark"` or `"light"` (`HubSettings.theme`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    /// Parses `HubSettings.theme`; unknown or missing means `Auto`.
    pub fn parse(s: Option<&str>) -> Self {
        match s.map(str::trim) {
            Some("dark") => Self::Dark,
            Some("light") => Self::Light,
            _ => Self::Auto,
        }
    }
}

/// One resolved theme: linear RGBA colours.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ThemePalette {
    pub name: Box<str>,
    pub dark: bool,
    pub background: [f32; 4],
    pub wall: [f32; 4],
    pub floor: [f32; 4],
    pub block: [f32; 4],
    pub edge: [f32; 4],
    pub accent: [f32; 4],
    pub text: [f32; 4],
    pub panel: [f32; 4],
    pub warn: [f32; 4],
}

/// What the clients need: the mode, the dark and the light palette, and the names an
/// admin can pick from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ThemeSpec {
    pub mode: ThemeMode,
    pub dark: ThemePalette,
    pub light: ThemePalette,
    pub available: Vec<ThemeEntry>,
}

/// A theme an admin can pick, with its base (the dark picker lists only dark themes).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ThemeEntry {
    pub name: Box<str>,
    pub dark: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_text_round_trips() {
        for m in [ThemeMode::Auto, ThemeMode::Dark, ThemeMode::Light] {
            assert_eq!(ThemeMode::parse(Some(m.as_str())), m);
        }
        assert_eq!(ThemeMode::parse(None), ThemeMode::Auto);
        assert_eq!(ThemeMode::parse(Some("blueprint")), ThemeMode::Auto);
    }
}
