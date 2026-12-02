//! Colour helpers on egui colours: OKLab mixing like CSS `color-mix(in oklab, …)` and the
//! WCAG contrast ratio (design spec §4.1).

use egui::Color32;

/// An egui (sRGB, premultiplied) colour as linear RGBA, alpha unmultiplied.
pub fn linear(c: Color32) -> [f32; 4] {
    let r = egui::Rgba::from(c);
    let a = r.a();
    if a <= 0.0 {
        return [0.0; 4];
    }
    [r.r() / a, r.g() / a, r.b() / a, a]
}

/// A linear RGBA colour (alpha unmultiplied) as an egui colour.
pub fn from_linear(c: [f32; 4]) -> Color32 {
    egui::Rgba::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]).into()
}

/// `a` mixed toward `b` by `t` (0 = a, 1 = b) in OKLab.
pub fn mix_oklab(a: Color32, b: Color32, t: f32) -> Color32 {
    from_linear(floorlight_protocol::theme::mix_oklab(
        linear(a),
        linear(b),
        t.clamp(0.0, 1.0),
    ))
}

/// WCAG contrast ratio (1–21) of two opaque colours.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    floorlight_protocol::theme::contrast(linear(a), linear(b))
}

/// `c` with its alpha set to `alpha` (0–1), unmultiplied.
pub fn alpha(c: Color32, alpha: f32) -> Color32 {
    let [r, g, b, _] = linear(c);
    from_linear([r, g, b, alpha.clamp(0.0, 1.0)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklab_mix_matches_css() {
        let a = Color32::from_rgb(0x05, 0x05, 0x06);
        let b = Color32::from_rgb(0xed, 0xed, 0xef);
        assert_eq!(mix_oklab(a, b, 0.0), a);
        assert_eq!(mix_oklab(a, b, 1.0), b);
        // CSS color-mix(in oklab, #050506, #ededef 50%) = #6c6c6e
        let m = mix_oklab(a, b, 0.5);
        for (got, want) in [(m.r(), 0x6c), (m.g(), 0x6c), (m.b(), 0x6e)] {
            assert!(got.abs_diff(want) <= 1, "{m:?}");
        }
    }

    #[test]
    fn contrast_of_black_and_white_is_21() {
        assert!((contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
        assert!((contrast(Color32::WHITE, Color32::WHITE) - 1.0).abs() < 1e-4);
    }
}
