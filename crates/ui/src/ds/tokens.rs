//! Design tokens v2 (P8.1.2, design spec §4.1): colours from the theme palette, the type
//! scale, radii and spacing of the mockups, the density and the motion mode.

use egui::Color32;
use floorlight_protocol::theme::ThemePalette;

use super::color::{alpha, from_linear};
use crate::overlay::format::Status;

/// Pointer precision: Touch raises every tappable thing to 44 × 44 (spec §4.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Density {
    #[default]
    Mouse,
    Touch,
}

/// How much the UI moves (spec §4.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MotionMode {
    #[default]
    Subtle,
    Expressive,
    Reduced,
}

/// Font sizes in logical px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypeScale {
    /// Uppercase labels with wide tracking.
    pub eyebrow: f32,
    pub small: f32,
    pub body: f32,
    pub title: f32,
    pub section: f32,
    /// Big light numbers and names.
    pub display_s: f32,
    pub display_l: f32,
}

/// Corner radii in logical px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radii {
    pub chip: f32,
    pub button: f32,
    /// Inputs and tool buttons.
    pub input: f32,
    /// Sections and cards.
    pub section: f32,
    pub panel: f32,
    pub large: f32,
}

/// The colours of a status pill: fill 12 %, border 35 %, text 100 % of the status colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PillColors {
    pub fill: Color32,
    pub stroke: Color32,
    pub text: Color32,
}

/// Every token a component needs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub dark: bool,
    /// Every font family is the monospace one (the Terminal theme).
    pub mono: bool,
    pub density: Density,
    pub motion: MotionMode,
    // surfaces
    pub bg: Color32,
    pub surface: Color32,
    pub panel: Color32,
    pub card: Color32,
    // text
    pub text: Color32,
    pub dim: Color32,
    pub faint: Color32,
    // accent and status
    pub accent: Color32,
    pub on_accent: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub alert: Color32,
    pub info: Color32,
    // lines and overlays
    /// Hairlines: text at 7 % (dark) / 8 % (light).
    pub line: Color32,
    /// Stronger hairlines (floating surfaces): 13 % / 15 %.
    pub line2: Color32,
    /// Glass without blur: panel at 88 % / 90 %.
    pub glass: Color32,
    /// Glass over the blurred backdrop: panel at 55 %.
    pub glass_blur: Color32,
    /// Shadow colour: black at 55 % / 12 %.
    pub shade: Color32,
    pub glow: Color32,
    /// 4, 8, 12, 16, 20, 24, 28.
    pub space: [f32; 7],
    pub size: TypeScale,
    pub radius: Radii,
}

/// The smallest touch target (logical px).
pub const TOUCH_MIN: f32 = 44.0;

impl Tokens {
    pub fn from_palette(p: &ThemePalette, density: Density, motion: MotionMode) -> Self {
        let c = from_linear;
        let text = c(p.text);
        let panel = c(p.panel);
        let d = p.dark;
        Self {
            dark: d,
            mono: p.mono,
            density,
            motion,
            bg: c(p.background),
            surface: c(p.surface),
            panel,
            card: c(p.card),
            text,
            dim: c(p.dim),
            faint: c(p.faint),
            accent: c(p.accent),
            on_accent: c(p.on_accent),
            ok: c(p.ok),
            warn: c(p.warn),
            alert: c(p.alert),
            info: c(p.info),
            line: alpha(text, if d { 0.07 } else { 0.08 }),
            line2: alpha(text, if d { 0.13 } else { 0.15 }),
            glass: alpha(panel, if d { 0.88 } else { 0.90 }),
            glass_blur: alpha(panel, 0.55),
            shade: alpha(Color32::BLACK, if d { 0.55 } else { 0.12 }),
            glow: c(p.glow),
            space: [4.0, 8.0, 12.0, 16.0, 20.0, 24.0, 28.0],
            size: TypeScale {
                eyebrow: 11.0,
                small: 12.0,
                body: 13.5,
                title: 15.0,
                section: 22.0,
                display_s: 28.0,
                display_l: 36.0,
            },
            radius: Radii {
                chip: 6.0,
                button: 8.0,
                input: 10.0,
                section: 14.0,
                panel: 16.0,
                large: 18.0,
            },
        }
    }

    /// Until the core host sent the themes: a dark palette close to Obsidian.
    pub fn fallback() -> Self {
        let rgb = floorlight_protocol::theme::rgb;
        let p = ThemePalette {
            name: "fallback".into(),
            dark: true,
            background: rgb(0x050506),
            wall: rgb(0xd9dce3),
            floor: rgb(0x141518),
            block: rgb(0x8b8f99),
            edge: rgb(0xe9ecf2),
            accent: rgb(0xf4f4f5),
            text: rgb(0xededef),
            panel: rgb(0x111113),
            warn: rgb(0xf5a524),
            ..ThemePalette::default()
        }
        .derived();
        Self::from_palette(&p, Density::Mouse, MotionMode::Subtle)
    }

    /// The pill colours of a status colour.
    pub fn pill(&self, status: Color32) -> PillColors {
        PillColors {
            fill: alpha(status, 0.12),
            stroke: alpha(status, 0.35),
            text: status,
        }
    }

    /// The colour of a value's status.
    pub fn status(&self, s: Status) -> Color32 {
        match s {
            Status::Normal => self.ok,
            Status::Warn => self.warn,
            Status::Alert => self.alert,
            Status::Unknown => self.dim,
        }
    }

    /// A control height at this density: at least [`TOUCH_MIN`] at Touch.
    pub fn touch(&self, h: f32) -> f32 {
        match self.density {
            Density::Mouse => h,
            Density::Touch => h.max(TOUCH_MIN),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ds::color::contrast;

    /// The built-in theme files, parsed like the core host does (core keys, given optional
    /// keys, then the derivation).
    pub(crate) fn builtin_palettes() -> Vec<ThemePalette> {
        [
            include_str!("../../../app/themes/obsidian.toml"),
            include_str!("../../../app/themes/papier.toml"),
            include_str!("../../../app/themes/graphit-lime.toml"),
            include_str!("../../../app/themes/terminal.toml"),
            include_str!("../../../app/themes/ember.toml"),
            include_str!("../../../app/themes/blueprint-nacht.toml"),
        ]
        .iter()
        .map(|text| {
            let get = |k: &str| {
                text.lines()
                    .find(|l| l.split('=').next().is_some_and(|x| x.trim() == k))
                    .and_then(|l| l.split('"').nth(1))
            };
            let hex = |k: &str| {
                let s = get(k).unwrap_or("#000000").trim_start_matches('#');
                floorlight_protocol::theme::rgb(u32::from_str_radix(s, 16).unwrap())
            };
            let mut p = ThemePalette {
                name: get("name").unwrap().into(),
                dark: !text.contains("dark = false"),
                mono: get("font") == Some("mono"),
                background: hex("background"),
                wall: hex("wall"),
                floor: hex("floor"),
                block: hex("block"),
                edge: hex("edge"),
                accent: hex("accent"),
                text: hex("text"),
                panel: hex("panel"),
                warn: hex("warn"),
                surface: hex("surface"),
                card: hex("card"),
                dim: hex("dim"),
                faint: hex("faint"),
                on_accent: hex("on_accent"),
                ok: hex("ok"),
                alert: hex("alert"),
                info: hex("info"),
                glow: hex("glow"),
            };
            p.derive_missing(|k| get(k).is_some());
            p
        })
        .collect()
    }

    #[test]
    fn all_builtin_themes_meet_contrast() {
        let all = builtin_palettes();
        assert_eq!(all.len(), 6);
        for p in &all {
            let t = Tokens::from_palette(p, Density::Mouse, MotionMode::Subtle);
            let n = &p.name;
            assert!(contrast(t.text, t.panel) >= 7.0, "{n}: text on panel");
            assert!(contrast(t.dim, t.panel) >= 4.5, "{n}: dim on panel");
            assert!(contrast(t.dim, t.card) >= 4.5, "{n}: dim on card");
            assert!(contrast(t.faint, t.panel) >= 3.0, "{n}: faint on panel");
        }
    }

    #[test]
    fn pill_colors_are_12_and_35_percent() {
        let t = Tokens::fallback();
        let p = t.pill(t.warn);
        assert_eq!(p.text, t.warn);
        let a = |c: Color32| f32::from(c.a()) / 255.0;
        assert!((a(p.fill) - 0.12).abs() < 0.01, "{p:?}");
        assert!((a(p.stroke) - 0.35).abs() < 0.01, "{p:?}");
    }

    #[test]
    fn touch_density_raises_targets() {
        let mut t = Tokens::fallback();
        assert_eq!(t.touch(32.0), 32.0);
        t.density = Density::Touch;
        assert_eq!(t.touch(32.0), TOUCH_MIN);
        assert_eq!(t.touch(56.0), 56.0);
    }
}
