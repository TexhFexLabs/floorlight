//! The active theme (P5.3.1, themes v3: ADR 0056): this device's mode and dark and light
//! theme, dark or light from the mode and the sun, and egui visuals that follow it. The
//! palettes come resolved from the core host (`ServerMsg::Theme`).

use floorlight_protocol::SunState;
use floorlight_protocol::theme::{ThemeMode, ThemePalette, ThemeSpec};

/// This device's theme choice (part of its profile); `None` follows the hub's default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThemeChoice {
    pub mode: Option<ThemeMode>,
    pub dark: Option<String>,
    pub light: Option<String>,
}

/// A stored theme mode that is not `auto`, `dark`, `light` or empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadThemeMode;

impl ThemeChoice {
    /// Parses a stored theme mode: `""` is `None` (follow the default).
    ///
    /// # Errors
    /// [`BadThemeMode`] for anything other than `auto`, `dark`, `light` or `""`.
    pub fn parse_mode(v: &str) -> Result<Option<ThemeMode>, BadThemeMode> {
        match v.trim() {
            "" => Ok(None),
            "auto" => Ok(Some(ThemeMode::Auto)),
            "dark" => Ok(Some(ThemeMode::Dark)),
            "light" => Ok(Some(ThemeMode::Light)),
            _ => Err(BadThemeMode),
        }
    }
}

/// The palette to show: the device's mode (else the hub's default mode) decides dark or
/// light, Auto by the sun (light by day, dark at night or without a sun); the device's
/// theme of that base, else the hub's default, else the built-in one (review focus 3).
/// `None` only for a spec without palettes.
pub fn active_palette<'a>(
    spec: &'a ThemeSpec,
    choice: &ThemeChoice,
    sun: Option<SunState>,
) -> Option<&'a ThemePalette> {
    let dark = match choice.mode.unwrap_or(spec.default_mode) {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::Auto => !sun.is_some_and(|s| s.day),
    };
    let own = if dark { &choice.dark } else { &choice.light };
    spec.pick(own.as_deref(), dark)
}

/// A linear RGBA colour as egui's sRGB `Color32`.
fn color(c: [f32; 4]) -> egui::Color32 {
    egui::Rgba::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]).into()
}

/// Pins egui to the theme's mode and sets its visuals there, so the OS switching between
/// light and dark (macOS/iOS at sunset) does not swap in egui's default style (review I1).
pub fn apply(ctx: &egui::Context, p: &ThemePalette) {
    let theme = if p.dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_theme(theme);
    ctx.set_visuals_of(theme, visuals(p));
}

/// egui visuals for a theme: egui's dark or light base with the theme's panel, text,
/// accent and warning colours.
pub fn visuals(p: &ThemePalette) -> egui::Visuals {
    let mut v = if p.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    let (panel, accent) = (color(p.panel), color(p.accent));
    v.panel_fill = panel;
    v.window_fill = panel;
    v.extreme_bg_color = color(p.background);
    // text colour per widget state, not `override_text_color`: that would also paint
    // selected text, which must use `on_accent` (P8.1.4 preview check)
    let text = color(p.text);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.fg_stroke.color = text;
    }
    v.selection.bg_fill = accent;
    // text on the accent (Papier and Obsidian have a near-black / near-white accent)
    v.selection.stroke.color = color(p.on_accent);
    v.hyperlink_color = accent;
    v.warn_fg_color = color(p.warn);
    v
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn palette(name: &str, dark: bool) -> ThemePalette {
        ThemePalette {
            name: name.into(),
            dark,
            background: [0.0, 0.0, 0.0, 1.0],
            wall: [0.5; 4],
            floor: [0.5; 4],
            block: [0.5; 4],
            edge: [1.0; 4],
            accent: [0.0, 0.5, 1.0, 1.0],
            text: [0.9, 0.9, 0.9, 1.0],
            panel: [0.05, 0.05, 0.1, 1.0],
            warn: [1.0, 0.5, 0.0, 1.0],
            ..Default::default()
        }
    }

    pub fn spec(mode: ThemeMode) -> ThemeSpec {
        ThemeSpec {
            palettes: vec![palette("D", true), palette("L", false), palette("N", true)],
            default_mode: mode,
            default_dark: "D".into(),
            default_light: "L".into(),
        }
    }

    fn name<'a>(s: &'a ThemeSpec, c: &ThemeChoice, sun: Option<SunState>) -> &'a str {
        &active_palette(s, c, sun).unwrap().name
    }

    fn sun(day: bool) -> Option<SunState> {
        Some(SunState {
            azimuth_deg: 180.0,
            elevation_deg: if day { 30.0 } else { -10.0 },
            day,
        })
    }

    #[test]
    fn auto_follows_day() {
        let (s, c) = (spec(ThemeMode::Auto), ThemeChoice::default());
        assert_eq!(name(&s, &c, sun(true)), "L");
        assert_eq!(name(&s, &c, sun(false)), "D");
        assert_eq!(name(&s, &c, None), "D", "no sun: dark");
    }

    #[test]
    fn manual_mode_overrides_the_sun() {
        let c = ThemeChoice::default();
        assert_eq!(name(&spec(ThemeMode::Dark), &c, sun(true)), "D");
        assert_eq!(name(&spec(ThemeMode::Light), &c, sun(false)), "L");
    }

    /// Themes v3: the device's own mode and theme win over the hub's defaults; a name
    /// the spec does not have falls back to the default.
    #[test]
    fn device_choice_overrides_the_defaults() {
        let s = spec(ThemeMode::Light);
        let mut c = ThemeChoice {
            mode: Some(ThemeMode::Dark),
            dark: Some("N".into()),
            light: None,
        };
        assert_eq!(name(&s, &c, sun(true)), "N");
        c.dark = Some("Gone".into());
        assert_eq!(name(&s, &c, sun(true)), "D");
        c.mode = None;
        assert_eq!(name(&s, &c, sun(false)), "L", "the hub's mode");
        let empty = ThemeSpec {
            palettes: Vec::new(),
            ..spec(ThemeMode::Auto)
        };
        assert!(active_palette(&empty, &c, None).is_none());
    }

    #[test]
    fn stored_mode_parses_strictly() {
        assert_eq!(ThemeChoice::parse_mode(""), Ok(None));
        assert_eq!(ThemeChoice::parse_mode("dark"), Ok(Some(ThemeMode::Dark)));
        assert_eq!(ThemeChoice::parse_mode("blueprint"), Err(BadThemeMode));
    }

    /// Review I1: the OS switching light/dark must not take the theme's colours away.
    #[test]
    fn apply_pins_egui_to_the_theme() {
        let s = spec(ThemeMode::Auto);
        let ctx = egui::Context::default();
        for (p, before, after) in [
            (&s.palettes[1], egui::Theme::Light, egui::Theme::Dark),
            (&s.palettes[0], egui::Theme::Dark, egui::Theme::Light),
        ] {
            // applied while the OS matched, then the OS switches at sunset
            ctx.options_mut(|o| o.fallback_theme = before);
            apply(&ctx, p);
            ctx.options_mut(|o| o.fallback_theme = after);
            let v = ctx.global_style().visuals.clone();
            assert_eq!(v.dark_mode, p.dark);
            assert_eq!(v.panel_fill, color(p.panel));
        }
    }

    #[test]
    fn visuals_follow_the_theme() {
        let s = spec(ThemeMode::Auto);
        let (dark, light) = (&s.palettes[0], &s.palettes[1]);
        let v = visuals(light);
        assert!(!v.dark_mode);
        assert_eq!(v.panel_fill, color(light.panel));
        assert_eq!(v.selection.bg_fill, color(light.accent));
        assert_eq!(v.selection.stroke.color, color(light.on_accent));
        assert!(visuals(dark).dark_mode);
    }
}
