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

/// One resolved theme: linear RGBA colours. The fields after `warn` were appended in
/// phase 8 (ADR 0041); a theme file without them gets them from [`ThemePalette::derive_missing`].
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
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
    pub surface: [f32; 4],
    pub card: [f32; 4],
    pub dim: [f32; 4],
    pub faint: [f32; 4],
    pub on_accent: [f32; 4],
    pub ok: [f32; 4],
    pub alert: [f32; 4],
    pub info: [f32; 4],
    pub glow: [f32; 4],
    /// The floor slab of outdoor rooms (P9.2, ADR 0051).
    pub outdoor_floor: [f32; 4],
    /// Every font family is the monospace one (the Terminal theme).
    pub mono: bool,
    /// Glow on the edge lines, 0–1 (themes v3, ADR 0056): the neon plan look at every
    /// level (ADR 0077), the wide glow at Ultra. Neon and Mono Dark set it.
    pub edge_glow: f32,
    /// Named colours added after 1.1 (protocol 3, ADR 0051): a later palette colour goes
    /// here instead of into a new field, so it needs no protocol bump. A client ignores
    /// names it does not know and derives the ones that are missing. Empty in 1.1.
    #[serde(default)]
    pub extra: Vec<(Box<str>, [f32; 4])>,
}

/// The optional colour keys of a theme file (ADR 0041), in file spelling.
pub const OPTIONAL_KEYS: [&str; 10] = [
    "surface",
    "card",
    "dim",
    "faint",
    "on_accent",
    "ok",
    "alert",
    "info",
    "glow",
    "outdoor_floor",
];

/// Minimum contrast of `dim` on `panel`, `card` and `surface` (ADR 0041, design spec §4.1).
pub const DIM_CONTRAST: f32 = 4.5;
/// Minimum contrast of `faint` on `panel`, `card` and `surface`.
pub const FAINT_CONTRAST: f32 = 3.0;

/// One sRGB channel (0–255) → linear.
pub fn srgb_to_linear(c: u8) -> f32 {
    let c = f32::from(c) / 255.0;
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// `0xrrggbb` (sRGB) → linear RGBA.
pub fn rgb(hex: u32) -> [f32; 4] {
    let b = |shift: u32| srgb_to_linear(((hex >> shift) & 0xff) as u8);
    [b(16), b(8), b(0), 1.0]
}

fn to_oklab(c: [f32; 4]) -> [f32; 3] {
    let [r, g, b, _] = c;
    let l = 0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_99 * b;
    let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b;
    let s = 0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b;
    let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn from_oklab(c: [f32; 3], alpha: f32) -> [f32; 4] {
    let [l, a, b] = c;
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l, m, s) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    [
        (4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s).clamp(0.0, 1.0),
        (-1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s).clamp(0.0, 1.0),
        (-0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s).clamp(0.0, 1.0),
        alpha,
    ]
}

/// `a` mixed toward `b` by `t` (0 = a, 1 = b) in OKLab, like CSS
/// `color-mix(in oklab, a, b t)`. Linear RGBA in and out; alpha mixes linearly.
pub fn mix_oklab(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let (x, y) = (to_oklab(a), to_oklab(b));
    let m = |i: usize| x[i] + (y[i] - x[i]) * t;
    from_oklab([m(0), m(1), m(2)], a[3] + (b[3] - a[3]) * t)
}

/// WCAG contrast ratio (1–21) of two linear colours.
pub fn contrast(a: [f32; 4], b: [f32; 4]) -> f32 {
    let lum = |c: [f32; 4]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// `c` moved toward `toward` in small steps until it has `min` contrast on every one of
/// `on` (or reaches `toward`).
fn nudge(c: [f32; 4], toward: [f32; 4], on: &[[f32; 4]], min: f32) -> [f32; 4] {
    let ok = |c: [f32; 4]| on.iter().all(|&b| contrast(c, b) >= min);
    let mut t: f32 = 0.0;
    let mut out = c;
    while !ok(out) && t < 1.0 {
        t += 0.02;
        out = mix_oklab(c, toward, t.min(1.0));
    }
    out
}

impl ThemePalette {
    /// The extra colour `name`, if the theme carries one.
    pub fn extra_colour(&self, name: &str) -> Option<[f32; 4]> {
        self.extra
            .iter()
            .find(|(n, _)| &**n == name)
            .map(|&(_, c)| c)
    }

    /// Fills every optional colour `given` says is missing from the nine core colours
    /// (ADR 0041), then makes `dim` and `faint` meet their contrast rules.
    pub fn derive_missing(&mut self, given: impl Fn(&str) -> bool) {
        let d = self.dark;
        if !given("surface") {
            self.surface = mix_oklab(self.background, self.panel, 0.5);
        }
        if !given("card") {
            self.card = mix_oklab(self.panel, self.text, if d { 0.06 } else { 0.04 });
        }
        if !given("dim") {
            self.dim = mix_oklab(self.text, self.panel, 0.35);
        }
        if !given("faint") {
            self.faint = mix_oklab(self.text, self.panel, 0.55);
        }
        if !given("on_accent") {
            self.on_accent =
                if contrast(self.background, self.accent) >= contrast(self.text, self.accent) {
                    self.background
                } else {
                    self.text
                };
        }
        let (ok, info, alert) = if d {
            (0x50c878, 0x60b2e0, 0xeb554b)
        } else {
            (0x1c803c, 0x1468aa, 0xbe2820)
        };
        if !given("ok") {
            self.ok = rgb(ok);
        }
        if !given("info") {
            self.info = rgb(info);
        }
        if !given("alert") {
            self.alert = rgb(alert);
        }
        if !given("glow") {
            self.glow = rgb(if d { 0xffd59a } else { 0xffb54d });
        }
        if !given("outdoor_floor") {
            // a muted ground tone: lighter and greener on dark themes, greener-grey and a
            // little darker on light ones, so the terrace stands apart from the background
            self.outdoor_floor = if d {
                mix_oklab(self.floor, rgb(0x56704c), 0.22)
            } else {
                mix_oklab(self.floor, rgb(0xa3b394), 0.3)
            };
        }
        // text sits on panels, cards and surfaces alike (the theme audit, P8.8.4)
        let on = [self.panel, self.card, self.surface];
        self.dim = nudge(self.dim, self.text, &on, DIM_CONTRAST);
        self.faint = nudge(self.faint, self.text, &on, FAINT_CONTRAST);
    }

    /// The palette with every optional colour derived from the core colours (tests and
    /// fallbacks).
    pub fn derived(mut self) -> Self {
        self.derive_missing(|_| false);
        self
    }
}

/// What the clients need (themes v3, ADR 0056): every theme the core host knows, so each
/// device picks its own, and the admin defaults a device without its own choice follows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ThemeSpec {
    /// Every built-in and user theme, the built-in defaults (Obsidian, Papier) first.
    pub palettes: Vec<ThemePalette>,
    /// The admin default mode.
    pub default_mode: ThemeMode,
    /// The admin default dark theme (a name in `palettes`).
    pub default_dark: Box<str>,
    /// The admin default light theme (a name in `palettes`).
    pub default_light: Box<str>,
}

impl ThemeSpec {
    /// The palette named `name` with the base `dark`, if the spec has one.
    pub fn palette(&self, name: &str, dark: bool) -> Option<&ThemePalette> {
        self.palettes
            .iter()
            .find(|p| p.dark == dark && &*p.name == name)
    }

    /// The palette of base `dark` to show for a device's choice `own`: the device's
    /// theme, else the admin default, else the first theme of that base (the built-in
    /// default), else any theme (review focus 3: a removed theme never leaves a device
    /// without a palette). `None` only for an empty spec.
    pub fn pick(&self, own: Option<&str>, dark: bool) -> Option<&ThemePalette> {
        let default = if dark {
            &self.default_dark
        } else {
            &self.default_light
        };
        own.and_then(|n| self.palette(n, dark))
            .or_else(|| self.palette(default, dark))
            .or_else(|| self.palettes.iter().find(|p| p.dark == dark))
            .or_else(|| self.palettes.first())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str, dark: bool) -> ThemePalette {
        ThemePalette {
            name: name.into(),
            dark,
            ..Default::default()
        }
    }

    fn spec() -> ThemeSpec {
        ThemeSpec {
            palettes: vec![
                named("Obsidian", true),
                named("Papier", false),
                named("Ember", true),
                named("Neon", true),
                named("Sand", false),
            ],
            default_mode: ThemeMode::Auto,
            default_dark: "Ember".into(),
            default_light: "Papier".into(),
        }
    }

    /// Review focus 3: a device naming a theme that no longer exists falls back to the
    /// admin default, then to the built-in default of that base.
    #[test]
    fn unknown_theme_name_falls_back_to_default_then_builtin() {
        let mut s = spec();
        assert_eq!(&*s.pick(Some("Neon"), true).unwrap().name, "Neon");
        assert_eq!(&*s.pick(Some("Gone"), true).unwrap().name, "Ember");
        assert_eq!(&*s.pick(None, true).unwrap().name, "Ember");
        // a dark name asked for the light base is not taken
        assert_eq!(&*s.pick(Some("Neon"), false).unwrap().name, "Papier");
        s.default_dark = "Removed".into();
        assert_eq!(&*s.pick(Some("Gone"), true).unwrap().name, "Obsidian");
        s.palettes.retain(|p| !p.dark);
        assert_eq!(&*s.pick(None, true).unwrap().name, "Papier", "any palette");
        s.palettes.clear();
        assert!(s.pick(None, true).is_none());
    }

    #[test]
    fn mode_text_round_trips() {
        for m in [ThemeMode::Auto, ThemeMode::Dark, ThemeMode::Light] {
            assert_eq!(ThemeMode::parse(Some(m.as_str())), m);
        }
        assert_eq!(ThemeMode::parse(None), ThemeMode::Auto);
        assert_eq!(ThemeMode::parse(Some("blueprint")), ThemeMode::Auto);
    }

    /// CSS `color-mix(in oklab, #050506, #ededef 50%)` is `#6c6c6e` (to ±1 per channel).
    #[test]
    fn oklab_mix_endpoints_and_midpoint() {
        let (a, b) = (rgb(0x050506), rgb(0xededef));
        assert_eq!(
            mix_oklab(a, b, 0.0).map(|v| (v * 1e4).round()),
            a.map(|v| (v * 1e4).round())
        );
        assert_eq!(
            mix_oklab(a, b, 1.0).map(|v| (v * 1e4).round()),
            b.map(|v| (v * 1e4).round())
        );
        let m = mix_oklab(a, b, 0.5);
        let want = rgb(0x6c6c6e);
        let to8 = |v: f32| {
            let s = if v <= 0.003_130_8 {
                v * 12.92
            } else {
                1.055 * v.powf(1.0 / 2.4) - 0.055
            };
            (s * 255.0).round()
        };
        for c in 0..3 {
            assert!((to8(m[c]) - to8(want[c])).abs() <= 1.0, "{m:?} vs {want:?}");
        }
    }

    /// A given `faint` that passes on `panel` is still nudged until it passes on `card`
    /// and `surface` too (the theme audit, P8.8.4; Papier's values).
    #[test]
    fn given_faint_is_nudged_for_every_surface() {
        let mut p = ThemePalette {
            dark: false,
            background: rgb(0xefefeb),
            text: rgb(0x141416),
            panel: rgb(0xffffff),
            accent: rgb(0x141416),
            surface: rgb(0xf8f8f5),
            card: rgb(0xf4f4f0),
            dim: rgb(0x5c5d65),
            faint: rgb(0x97989f),
            ..Default::default()
        };
        p.derive_missing(|k| matches!(k, "surface" | "card" | "dim" | "faint"));
        for on in [p.panel, p.card, p.surface] {
            assert!(
                contrast(p.faint, on) >= FAINT_CONTRAST,
                "{}",
                contrast(p.faint, on)
            );
            assert!(contrast(p.dim, on) >= DIM_CONTRAST);
        }
    }

    #[test]
    fn derived_colours_meet_contrast() {
        let p = ThemePalette {
            dark: true,
            background: rgb(0x162235),
            text: rgb(0xe6eef8),
            panel: rgb(0x0b1424),
            accent: rgb(0x5cc8ff),
            ..Default::default()
        }
        .derived();
        assert!(contrast(p.dim, p.panel) >= DIM_CONTRAST);
        assert!(contrast(p.dim, p.card) >= DIM_CONTRAST);
        for on in [p.panel, p.card, p.surface] {
            assert!(contrast(p.faint, on) >= FAINT_CONTRAST);
            assert!(contrast(p.dim, on) >= DIM_CONTRAST);
        }
        assert_eq!(p.on_accent, p.background, "dark text on the light accent");
    }
    /// P9.2 (ADR 0051): a theme without `outdoor_floor` gets a ground tone next to its
    /// `floor`: greener, lighter on dark themes, and still apart from the floor.
    #[test]
    fn outdoor_floor_is_derived_from_the_floor() {
        let lum = |c: [f32; 4]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        for (dark, floor) in [(true, 0x141518), (true, 0x0f1d33), (false, 0xe4e4de)] {
            let p = ThemePalette {
                dark,
                floor: rgb(floor),
                ..Default::default()
            }
            .derived();
            let (f, o) = (p.floor, p.outdoor_floor);
            // greener than the floor
            let green = |c: [f32; 4]| c[1] / (c[0] + c[2]).max(1e-6);
            assert!(green(o) > green(f), "{floor:06x}");
            if dark {
                assert!(lum(o) > lum(f), "{floor:06x}: lighter on dark themes");
            }
            assert!(contrast(o, f) > 1.05, "{floor:06x}: {}", contrast(o, f));
        }
        // a given value is kept
        let mut p = ThemePalette {
            outdoor_floor: rgb(0x123456),
            ..Default::default()
        };
        p.derive_missing(|k| k == "outdoor_floor");
        assert_eq!(p.outdoor_floor, rgb(0x123456));
    }
    /// Protocol 3 (ADR 0051): named extra colours at the end of the palette, for colours
    /// after 1.1 without another protocol bump. A name the client does not know is
    /// ignored; a missing one is derived as before.
    #[test]
    fn extra_colours_travel_by_name() {
        let p = ThemePalette {
            extra: vec![
                ("pool".into(), rgb(0x2288cc)),
                ("lawn".into(), rgb(0x336622)),
            ],
            ..Default::default()
        };
        assert_eq!(p.extra_colour("lawn"), Some(rgb(0x336622)));
        assert_eq!(p.extra_colour("roof"), None);
        let bytes = postcard::to_allocvec(&p).unwrap();
        let back: ThemePalette = postcard::from_bytes(&bytes).unwrap();
        assert_eq!(back, p);
        // the list is the last field: everything before it reads as before
        let empty = postcard::to_allocvec(&ThemePalette::default()).unwrap();
        assert_eq!(bytes[..empty.len() - 1], empty[..empty.len() - 1]);
    }
}
