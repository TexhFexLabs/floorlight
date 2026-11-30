//! Design tokens and shared widgets (P6.6.1, decision D11): one egui style for both themes,
//! built from the theme palette. Panels use these tokens and widgets instead of their own
//! sizes and colours, so a redesign changes values here, not call sites.

use egui::Color32;
use floorlight_protocol::theme::ThemePalette;

use crate::overlay::format::Status;

/// Spacing, type scale, shapes and colours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    /// 4, 8, 12, 16, 24 logical px.
    pub space: [f32; 5],
    /// Small, body, large, title, display (logical px).
    pub text: [f32; 5],
    pub radius_small: f32,
    pub radius: f32,
    /// The smallest touch target (logical px).
    pub touch_min: f32,
    pub dark: bool,
    /// The scene background.
    pub bg: Color32,
    /// Windows and side panels.
    pub panel: Color32,
    /// Cards and tiles on a panel or the scene.
    pub card: Color32,
    pub text_main: Color32,
    pub text_dim: Color32,
    pub accent: Color32,
    pub ok: Color32,
    pub info: Color32,
    pub warn: Color32,
    pub alert: Color32,
    /// Hairlines, grid lines, card borders.
    pub stroke: Color32,
}

/// A linear RGBA colour as egui's sRGB `Color32`.
pub fn color(c: [f32; 4]) -> Color32 {
    egui::Rgba::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]).into()
}

/// `a` mixed toward `b` by `t` (0 = a, 1 = b), in sRGB.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        m(a.r(), b.r()),
        m(a.g(), b.g()),
        m(a.b(), b.b()),
        m(a.a(), b.a()),
    )
}

/// WCAG relative luminance of an sRGB colour.
pub fn luminance(c: Color32) -> f32 {
    let ch = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
}

/// WCAG contrast ratio of two colours (1–21).
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

impl Tokens {
    pub fn from_palette(p: &ThemePalette) -> Self {
        let (bg, panel, text_main, accent) = (
            color(p.background),
            color(p.panel),
            color(p.text),
            color(p.accent),
        );
        let card = mix(panel, text_main, if p.dark { 0.06 } else { 0.04 });
        let mut text_dim = mix(text_main, panel, 0.35);
        // dimmed text stays readable (≥ 3:1 on the panel)
        let mut t: f32 = 0.35;
        while contrast(text_dim, panel) < 3.0 && t > 0.0 {
            t -= 0.05;
            text_dim = mix(text_main, panel, t.max(0.0));
        }
        let (ok, info, alert) = if p.dark {
            (
                Color32::from_rgb(80, 200, 120),
                Color32::from_rgb(96, 178, 224),
                Color32::from_rgb(235, 85, 75),
            )
        } else {
            (
                Color32::from_rgb(28, 128, 60),
                Color32::from_rgb(20, 104, 170),
                Color32::from_rgb(190, 40, 32),
            )
        };
        Self {
            space: [4.0, 8.0, 12.0, 16.0, 24.0],
            text: [12.0, 14.0, 16.0, 20.0, 28.0],
            radius_small: 6.0,
            radius: 10.0,
            touch_min: 44.0,
            dark: p.dark,
            bg,
            panel,
            card,
            text_main,
            text_dim,
            accent,
            ok,
            info,
            warn: color(p.warn),
            alert,
            stroke: mix(panel, text_main, 0.18),
        }
    }

    /// Until the core host sent the themes: Blueprint dark's values.
    pub fn fallback() -> Self {
        Self::from_palette(&ThemePalette {
            name: "fallback".into(),
            dark: true,
            background: [0.006, 0.012, 0.024, 1.0],
            wall: [0.4; 4],
            floor: [0.2; 4],
            block: [0.3; 4],
            edge: [0.6; 4],
            accent: [0.12, 0.45, 0.85, 1.0],
            text: [0.85, 0.88, 0.92, 1.0],
            panel: [0.012, 0.02, 0.035, 1.0],
            warn: [0.92, 0.55, 0.1, 1.0],
        })
    }

    /// The colour of a value's status.
    pub fn status(&self, s: Status) -> Color32 {
        match s {
            Status::Normal => self.ok,
            Status::Warn => self.warn,
            Status::Alert => self.alert,
            Status::Unknown => self.text_dim,
        }
    }
}

fn store_id() -> egui::Id {
    egui::Id::unique("floorlight-style-tokens")
}

/// Sets egui's style for `t` (spacing, text sizes, corner radius, colours) and remembers
/// the tokens for [`tokens`].
pub fn apply(ctx: &egui::Context, t: &Tokens, visuals: egui::Visuals) {
    let theme = if t.dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_theme(theme);
    ctx.style_mut_of(theme, |s| {
        use egui::{FontFamily, FontId, TextStyle};
        s.visuals = visuals.clone();
        s.visuals.error_fg_color = t.alert;
        s.visuals.warn_fg_color = t.warn;
        s.visuals.window_corner_radius = egui::CornerRadius::same(t.radius as u8);
        s.visuals.menu_corner_radius = egui::CornerRadius::same(t.radius_small as u8);
        for w in [
            &mut s.visuals.widgets.noninteractive,
            &mut s.visuals.widgets.inactive,
            &mut s.visuals.widgets.hovered,
            &mut s.visuals.widgets.active,
            &mut s.visuals.widgets.open,
        ] {
            w.corner_radius = egui::CornerRadius::same(t.radius_small as u8);
        }
        s.visuals.widgets.noninteractive.bg_stroke.color = t.stroke;
        s.spacing.item_spacing = egui::vec2(t.space[1], t.space[1]);
        s.spacing.button_padding = egui::vec2(t.space[2], t.space[1]);
        s.spacing.window_margin = egui::Margin::same(t.space[3] as i8);
        s.spacing.interact_size.y = 32.0;
        s.text_styles = [
            (
                TextStyle::Small,
                FontId::new(t.text[0], FontFamily::Proportional),
            ),
            (
                TextStyle::Body,
                FontId::new(t.text[1], FontFamily::Proportional),
            ),
            (
                TextStyle::Button,
                FontId::new(t.text[1], FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(t.text[1] - 1.0, FontFamily::Monospace),
            ),
            (
                TextStyle::Heading,
                FontId::new(t.text[3], FontFamily::Proportional),
            ),
        ]
        .into();
    });
    ctx.data_mut(|d| d.insert_temp(store_id(), *t));
}

/// The tokens [`apply`] set last, or the fallback.
pub fn tokens(ctx: &egui::Context) -> Tokens {
    ctx.data(|d| d.get_temp(store_id()))
        .unwrap_or_else(Tokens::fallback)
}

/// A card: the card colour, the small radius, inner spacing.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let t = tokens(ui.ctx());
    egui::Frame::new()
        .fill(t.card)
        .stroke(egui::Stroke::new(1.0, t.stroke))
        .corner_radius(t.radius_small)
        .inner_margin(egui::Margin::symmetric(t.space[2] as i8, t.space[1] as i8))
        .show(ui, add)
        .inner
}

/// A section title inside a panel.
pub fn section(ui: &mut egui::Ui, title: &str) {
    let t = tokens(ui.ctx());
    ui.add_space(t.space[1]);
    ui.label(egui::RichText::new(title).size(t.text[2]).strong());
}

/// A label and a value on one row, the value coloured by its status.
pub fn value_row(ui: &mut egui::Ui, label: &str, value: &str, status: Option<Status>) {
    let t = tokens(ui.ctx());
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).color(t.text_dim));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut v = egui::RichText::new(value).strong();
            if let Some(s) = status {
                v = v.color(t.status(s));
            }
            ui.label(v);
        });
    });
}

/// A square icon button of at least the touch size.
pub fn icon_button(ui: &mut egui::Ui, icon: &str, hint: &str) -> egui::Response {
    let t = tokens(ui.ctx());
    ui.add(egui::Button::new(icon).min_size(egui::vec2(t.touch_min, t.touch_min)))
        .on_hover_text(hint)
}

/// A small dot in the status colour.
pub fn status_dot(ui: &mut egui::Ui, s: Status) {
    let t = tokens(ui.ctx());
    let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
    ui.painter().circle_filled(r.center(), 4.0, t.status(s));
}

/// An error line.
pub fn error_label(ui: &mut egui::Ui, text: impl Into<egui::RichText>) {
    let t = tokens(ui.ctx());
    ui.colored_label(t.alert, text);
}

/// A warning line.
pub fn warn_label(ui: &mut egui::Ui, text: impl Into<egui::RichText>) {
    let t = tokens(ui.ctx());
    ui.colored_label(t.warn, text);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn builtin(text: &str, dark: bool) -> ThemePalette {
        // the built-in theme files' values (crates/app/themes/*.toml), parsed by hand here
        let hex = |k: &str| {
            let line = text
                .lines()
                .find(|l| l.split('=').next().is_some_and(|x| x.trim() == k))
                .unwrap_or_else(|| panic!("{k}"));
            let s = line.split('"').nth(1).unwrap().trim_start_matches('#');
            let v = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).unwrap();
            let lin = |x: u8| egui::ecolor::linear_f32_from_gamma_u8(x);
            [lin(v(0)), lin(v(2)), lin(v(4)), 1.0]
        };
        ThemePalette {
            name: "t".into(),
            dark,
            background: hex("background"),
            wall: hex("wall"),
            floor: hex("floor"),
            block: hex("block"),
            edge: hex("edge"),
            accent: hex("accent"),
            text: hex("text"),
            panel: hex("panel"),
            warn: hex("warn"),
        }
    }

    #[test]
    fn tokens_from_both_builtin_themes_are_readable() {
        for (text, dark) in [
            (include_str!("../../app/themes/blueprint-dark.toml"), true),
            (include_str!("../../app/themes/blueprint-light.toml"), false),
        ] {
            let t = Tokens::from_palette(&builtin(text, dark));
            assert!(
                contrast(t.text_main, t.panel) >= 4.5,
                "text on panel {dark}"
            );
            assert!(contrast(t.text_main, t.card) >= 4.5, "text on card {dark}");
            assert!(contrast(t.text_dim, t.panel) >= 3.0, "dim text {dark}");
            assert!(contrast(t.alert, t.panel) >= 3.0, "alert {dark}");
        }
    }

    #[test]
    fn apply_sets_spacing_and_text_sizes() {
        let ctx = egui::Context::default();
        let t = Tokens::fallback();
        apply(&ctx, &t, egui::Visuals::dark());
        let s = ctx.style_of(egui::Theme::Dark);
        assert_eq!(s.spacing.item_spacing, egui::vec2(8.0, 8.0));
        assert_eq!(s.text_styles[&egui::TextStyle::Heading].size, 20.0);
        assert_eq!(tokens(&ctx), t);
    }
}
