//! Design tokens and shared widgets (P6.6.1, decision D11): one egui style for both themes,
//! built from the theme palette. Panels use these tokens and widgets instead of their own
//! sizes and colours, so a redesign changes values here, not call sites.

use egui::Color32;

use crate::overlay::format::Status;

pub use crate::ds::tokens::{Density, MotionMode, TOUCH_MIN, Tokens};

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

/// A card: the card colour, the small radius, inner spacing.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let t = tokens(ui.ctx());
    egui::Frame::new()
        .fill(t.card)
        .stroke(egui::Stroke::new(1.0, t.line))
        .corner_radius(t.radius.section)
        .inner_margin(egui::Margin::symmetric(t.space[2] as i8, t.space[1] as i8))
        .show(ui, add)
        .inner
}

/// A section title inside a panel.
pub fn section(ui: &mut egui::Ui, title: &str) {
    let t = tokens(ui.ctx());
    ui.add_space(t.space[1]);
    ui.label(egui::RichText::new(title).size(t.size.title).strong());
}

/// A label and a value on one row, the value coloured by its status.
pub fn value_row(ui: &mut egui::Ui, label: &str, value: &str, status: Option<Status>) {
    let t = tokens(ui.ctx());
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).color(t.dim));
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
    ui.add(egui::Button::new(icon).min_size(egui::vec2(TOUCH_MIN, TOUCH_MIN)))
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
