//! The design system (phase 8, ADR 0040): tokens, colour helpers and, in later steps,
//! fonts, icons, motion, layout and the components every screen is built from. Screens
//! use `crate::ds::*` instead of their own sizes and colours.

pub mod color;
pub mod data;
pub mod gallery;
pub mod icon;
#[rustfmt::skip]
pub mod icons_gen;
pub mod layers;
pub mod layout;
pub mod motion;
pub mod nav;
pub mod object_view;
pub mod surfaces;
pub mod text;
pub mod tokens;
pub mod widgets;

pub use tokens::{
    ContentWidths, ControlHeights, Density, MotionMode, PillColors, Radii, Tokens, TypeScale,
};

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
    crate::ds::text::install_fonts(ctx, t.mono);
    ctx.style_mut_of(theme, |s| {
        use egui::{FontFamily, FontId, TextStyle};
        s.visuals = visuals.clone();
        s.visuals.error_fg_color = t.alert;
        s.visuals.warn_fg_color = t.warn;
        s.visuals.window_corner_radius = egui::CornerRadius::same(t.radius.panel as u8);
        s.visuals.menu_corner_radius = egui::CornerRadius::same(t.radius.input as u8);
        for w in [
            &mut s.visuals.widgets.noninteractive,
            &mut s.visuals.widgets.inactive,
            &mut s.visuals.widgets.hovered,
            &mut s.visuals.widgets.active,
            &mut s.visuals.widgets.open,
        ] {
            w.corner_radius = egui::CornerRadius::same(t.radius.button as u8);
        }
        s.visuals.widgets.noninteractive.bg_stroke.color = t.line2;
        s.spacing.item_spacing = egui::vec2(t.space[1], t.space[1]);
        s.spacing.button_padding = egui::vec2(t.space[2], t.space[1]);
        s.spacing.window_margin = egui::Margin::same(t.space[3] as i8);
        s.spacing.interact_size.y = 32.0;
        s.text_styles = [
            (
                TextStyle::Small,
                FontId::new(t.size.small, FontFamily::Proportional),
            ),
            (
                TextStyle::Body,
                FontId::new(t.size.body, FontFamily::Proportional),
            ),
            (
                TextStyle::Button,
                FontId::new(t.size.body, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(t.size.small, FontFamily::Monospace),
            ),
            (
                TextStyle::Heading,
                FontId::new(t.size.section, FontFamily::Proportional),
            ),
        ]
        .into();
    });
    ctx.data_mut(|d| d.insert_temp(store_id(), *t));
}

/// Changes the motion mode of the stored tokens (the device setting and the quality can
/// change without a theme change; P8.1.5).
pub fn set_motion(ctx: &egui::Context, motion: MotionMode) {
    let mut t = tokens(ctx);
    if t.motion != motion {
        t.motion = motion;
        ctx.data_mut(|d| d.insert_temp(store_id(), t));
    }
}

/// Changes the interaction density of the stored tokens (P8.1.6).
pub fn set_density(ctx: &egui::Context, density: Density) {
    let mut t = tokens(ctx);
    if t.density != density {
        t.density = density;
        ctx.data_mut(|d| d.insert_temp(store_id(), t));
    }
}

/// The tokens [`apply`] set last, or the fallback.
pub fn tokens(ctx: &egui::Context) -> Tokens {
    ctx.data(|d| d.get_temp(store_id()))
        .unwrap_or_else(Tokens::fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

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
