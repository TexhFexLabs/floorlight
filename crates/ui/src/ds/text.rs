//! Typography (P8.1.3, design spec §4.2): Geist and Geist Mono as named egui families (egui
//! has no weights, so a family stands in for each weight; plan decision D3), the text
//! styles of the mockups, and the eyebrow with its letter spacing.
//!
//! egui's own fonts (Ubuntu, Hack, the emoji fonts) are not built in: every glyph comes
//! from these files.

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{FontData, FontDefinitions, FontFamily, FontId, RichText};

use super::Tokens;

const GEIST_300: &[u8] = include_bytes!("../../assets/fonts/Geist-Light.ttf");
const GEIST_400: &[u8] = include_bytes!("../../assets/fonts/Geist-Regular.ttf");
const GEIST_500: &[u8] = include_bytes!("../../assets/fonts/Geist-Medium.ttf");
const GEIST_600: &[u8] = include_bytes!("../../assets/fonts/Geist-SemiBold.ttf");
const MONO_400: &[u8] = include_bytes!("../../assets/fonts/GeistMono-Regular.ttf");
const MONO_500: &[u8] = include_bytes!("../../assets/fonts/GeistMono-Medium.ttf");

/// A font weight (one named family each).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Light,
    Regular,
    Medium,
    SemiBold,
    Mono,
    MonoMedium,
}

impl Weight {
    pub const ALL: [Self; 6] = [
        Self::Light,
        Self::Regular,
        Self::Medium,
        Self::SemiBold,
        Self::Mono,
        Self::MonoMedium,
    ];

    /// The family name (plan decision D3).
    pub fn family_name(self) -> &'static str {
        match self {
            Self::Light => "geist-300",
            Self::Regular => "geist-400",
            Self::Medium => "geist-500",
            Self::SemiBold => "geist-600",
            Self::Mono => "mono-400",
            Self::MonoMedium => "mono-500",
        }
    }

    pub fn family(self) -> FontFamily {
        FontFamily::Name(self.family_name().into())
    }

    /// The font file of this weight; with `mono` every weight uses a Geist Mono file.
    fn data_name(self, mono: bool) -> &'static str {
        match (self, mono) {
            (Self::Light, false) => "Geist-Light",
            (Self::Regular, false) => "Geist-Regular",
            (Self::Medium, false) => "Geist-Medium",
            (Self::SemiBold, false) => "Geist-SemiBold",
            (Self::Mono, _) | (Self::Light | Self::Regular, true) => "GeistMono-Regular",
            (Self::MonoMedium, _) | (Self::Medium | Self::SemiBold, true) => "GeistMono-Medium",
        }
    }
}

/// The font definitions: the six families plus egui's `Proportional` (Geist Regular) and
/// `Monospace` (Geist Mono Regular). With `mono` every family maps to Geist Mono (the
/// Terminal theme).
pub fn definitions(mono: bool) -> FontDefinitions {
    let mut d = FontDefinitions::empty();
    for (name, bytes) in [
        ("Geist-Light", GEIST_300),
        ("Geist-Regular", GEIST_400),
        ("Geist-Medium", GEIST_500),
        ("Geist-SemiBold", GEIST_600),
        ("GeistMono-Regular", MONO_400),
        ("GeistMono-Medium", MONO_500),
    ] {
        d.font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    for w in Weight::ALL {
        d.families
            .insert(w.family(), vec![w.data_name(mono).into()]);
    }
    d.families.insert(
        FontFamily::Proportional,
        vec![Weight::Regular.data_name(mono).into()],
    );
    d.families.insert(
        FontFamily::Monospace,
        vec![Weight::Mono.data_name(mono).into()],
    );
    d
}

fn installed_id() -> egui::Id {
    egui::Id::unique("floorlight-ds-fonts-mono")
}

/// Installs the fonts unless the same set is installed already (a theme switch only
/// reinstalls when `mono` changes).
pub fn install_fonts(ctx: &egui::Context, mono: bool) {
    if ctx.data(|d| d.get_temp::<bool>(installed_id())) == Some(mono) {
        return;
    }
    ctx.set_fonts(definitions(mono));
    ctx.data_mut(|d| d.insert_temp(installed_id(), mono));
}

/// A font of `weight` at `size` logical px.
pub fn font(weight: Weight, size: f32) -> FontId {
    FontId::new(size, weight.family())
}

/// A caption label (design system v2 §3.2): 12 px medium in `dim`, sentence case, a
/// hair of tracking. v1's uppercase eyebrows are gone.
pub fn eyebrow(text: &str, t: &Tokens) -> LayoutJob {
    let size = t.size.eyebrow;
    let mut job = LayoutJob::default();
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: font(Weight::Medium, size),
            color: t.dim,
            extra_letter_spacing: 0.01 * size,
            ..TextFormat::default()
        },
    );
    job
}

/// Big semibold text with tight tracking (page titles, big values): 32 px, or 24 px with
/// `small`.
pub fn display(text: impl Into<String>, t: &Tokens, small: bool) -> RichText {
    let size = if small {
        t.size.display_s
    } else {
        t.size.display_l
    };
    RichText::new(text)
        .font(font(Weight::SemiBold, size))
        .extra_letter_spacing(-0.025 * size)
        .color(t.text)
}

/// Card and panel titles: 16 px semibold.
pub fn title(text: impl Into<String>, t: &Tokens) -> RichText {
    RichText::new(text)
        .font(font(Weight::SemiBold, t.size.title))
        .color(t.text)
}

/// Section and modal headings: 20 px semibold, slightly tight.
pub fn heading(text: impl Into<String>, t: &Tokens) -> RichText {
    RichText::new(text)
        .font(font(Weight::SemiBold, t.size.section))
        .extra_letter_spacing(-0.015 * t.size.section)
        .color(t.text)
}

pub fn body(text: impl Into<String>, t: &Tokens) -> RichText {
    RichText::new(text)
        .font(font(Weight::Regular, t.size.body))
        .color(t.text)
}

pub fn small(text: impl Into<String>, t: &Tokens) -> RichText {
    RichText::new(text)
        .font(font(Weight::Regular, t.size.small))
        .color(t.dim)
}

/// A wrapped small text label (review N8: keeps wrapping inside the design system).
pub fn wrapped_small(ui: &mut egui::Ui, text: impl Into<String>, t: &Tokens) -> egui::Response {
    ui.add(egui::Label::new(small(text, t)).wrap())
}

/// Numbers, codes and ids that must line up.
pub fn mono(text: impl Into<String>, t: &Tokens) -> RichText {
    RichText::new(text)
        .font(font(Weight::Mono, t.size.small))
        .color(t.text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_install_all_six_families() {
        let d = definitions(false);
        assert_eq!(d.font_data.len(), 6);
        for w in Weight::ALL {
            assert!(d.families.contains_key(&w.family()), "{w:?}");
        }
        assert_eq!(d.families[&FontFamily::Proportional], ["Geist-Regular"]);
        assert_eq!(d.families[&FontFamily::Monospace], ["GeistMono-Regular"]);
        let ctx = egui::Context::default();
        install_fonts(&ctx, false);
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        ctx.fonts_mut(|f| {
            for w in Weight::ALL {
                assert!(f.has_glyph(&font(w, 14.0), 'ä'), "{w:?}");
            }
        });
    }

    #[test]
    fn mono_theme_maps_every_family_to_mono() {
        let d = definitions(true);
        for w in Weight::ALL {
            assert!(d.families[&w.family()][0].starts_with("GeistMono"), "{w:?}");
        }
        assert_eq!(d.families[&FontFamily::Proportional], ["GeistMono-Regular"]);
    }

    #[test]
    fn eyebrow_is_a_sentence_case_caption() {
        let t = Tokens::fallback();
        let job = eyebrow("Erdgeschoss · 5 Räume", &t);
        assert_eq!(job.text, "Erdgeschoss · 5 Räume");
        assert_eq!(job.sections[0].format.font_id.size, t.size.eyebrow);
    }
}
