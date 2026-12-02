//! The active theme (P5.3.1): dark or light from the mode and the sun, and egui visuals
//! that follow it. The palettes come resolved from the core host (`ServerMsg::Theme`).

use floorlight_protocol::SunState;
use floorlight_protocol::theme::{ThemeMode, ThemePalette, ThemeSpec};

/// The palette to show: a manual mode wins; Auto is light by day and dark at night or
/// without a sun.
pub fn active_palette(spec: &ThemeSpec, sun: Option<SunState>) -> &ThemePalette {
    match spec.mode {
        ThemeMode::Dark => &spec.dark,
        ThemeMode::Light => &spec.light,
        ThemeMode::Auto if sun.is_some_and(|s| s.day) => &spec.light,
        ThemeMode::Auto => &spec.dark,
    }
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
            mode,
            dark: palette("D", true),
            light: palette("L", false),
            available: vec![
                floorlight_protocol::theme::ThemeEntry {
                    name: "D".into(),
                    dark: true,
                },
                floorlight_protocol::theme::ThemeEntry {
                    name: "L".into(),
                    dark: false,
                },
            ],
        }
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
        let s = spec(ThemeMode::Auto);
        assert_eq!(&*active_palette(&s, sun(true)).name, "L");
        assert_eq!(&*active_palette(&s, sun(false)).name, "D");
        assert_eq!(&*active_palette(&s, None).name, "D", "no sun: dark");
    }

    #[test]
    fn manual_mode_overrides_the_sun() {
        assert_eq!(
            &*active_palette(&spec(ThemeMode::Dark), sun(true)).name,
            "D"
        );
        assert_eq!(
            &*active_palette(&spec(ThemeMode::Light), sun(false)).name,
            "L"
        );
    }

    /// Review I1: the OS switching light/dark must not take the theme's colours away.
    #[test]
    fn apply_pins_egui_to_the_theme() {
        let s = spec(ThemeMode::Auto);
        let ctx = egui::Context::default();
        for (p, before, after) in [
            (&s.light, egui::Theme::Light, egui::Theme::Dark),
            (&s.dark, egui::Theme::Dark, egui::Theme::Light),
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
        let v = visuals(&s.light);
        assert!(!v.dark_mode);
        assert_eq!(v.panel_fill, color(s.light.panel));
        assert_eq!(v.selection.bg_fill, color(s.light.accent));
        assert_eq!(v.selection.stroke.color, color(s.light.on_accent));
        assert!(visuals(&s.dark).dark_mode);
    }
}
