//! How an entity looks: colour, emissive and animation targets (SPEC §6).
//!
//! Pure functions of an [`EntityState`]; the device kinds in `floorlight-ui` choose which
//! one applies. Sans-io and allocation-free.

use floorlight_protocol::{AttrValue, EntityState, attr};

/// What an entity's object shows in the next frame.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct VisualState {
    /// Base colour (linear RGB); alpha 0 keeps the uploaded colour.
    pub color: [f32; 4],
    /// Emissive tint (rgb) × intensity (a); all zero = not lit.
    pub emissive: [f32; 4],
    /// Opening animation target: 0.0 closed … 1.0 open.
    pub open: f32,
}

/// Warm white for lamps without a colour, linear RGB.
pub const WARM_WHITE: [f32; 3] = [1.0, 0.82, 0.48];

fn is_on(state: &EntityState) -> bool {
    &*state.state == "on"
}

/// An on/off entity: lit with `accent` while `on`; everything else (off, unavailable,
/// unknown) keeps the uploaded look.
pub fn onoff_visual(state: &EntityState, accent: [f32; 3]) -> VisualState {
    if !is_on(state) {
        return VisualState::default();
    }
    VisualState {
        emissive: [accent[0], accent[1], accent[2], 1.0],
        ..VisualState::default()
    }
}

/// sRGB 0–255 → linear 0–1.
pub fn srgb_to_linear(c: f64) -> f32 {
    let c = (c / 255.0).clamp(0.0, 1.0);
    (if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }) as f32
}

/// A light: while `on`, the emissive is `rgb_color` (or warm white) scaled by
/// `brightness / 255`; otherwise the neutral `off` palette colour and no emissive.
pub fn light_visual(state: &EntityState, off: [f32; 4]) -> VisualState {
    if !is_on(state) {
        return VisualState {
            color: off,
            ..VisualState::default()
        };
    }
    let rgb = match attr(&state.attributes, "rgb_color") {
        Some(AttrValue::List(c)) if c.len() == 3 => {
            let ch = |i: usize| match c[i] {
                AttrValue::Num(v) => srgb_to_linear(v),
                _ => 1.0,
            };
            [ch(0), ch(1), ch(2)]
        }
        _ => WARM_WHITE,
    };
    let a = match attr(&state.attributes, "brightness") {
        Some(AttrValue::Num(b)) => (*b / 255.0).clamp(0.0, 1.0) as f32,
        _ => 1.0,
    };
    VisualState {
        emissive: [rgb[0], rgb[1], rgb[2], a],
        ..VisualState::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(state: &str) -> EntityState {
        EntityState {
            state: state.into(),
            attributes: vec![],
            last_changed: 0.0,
            last_updated: 0.0,
        }
    }

    const ACCENT: [f32; 3] = [0.2, 0.9, 0.6];

    #[test]
    fn on_off_visual() {
        let on = onoff_visual(&st("on"), ACCENT);
        assert!(on.emissive[3] > 0.0);
        assert_eq!(&on.emissive[..3], &ACCENT);
        for s in ["off", "unavailable", "unknown", ""] {
            assert_eq!(onoff_visual(&st(s), ACCENT), VisualState::default(), "{s}");
        }
    }

    #[test]
    fn light_follows_rgb_and_brightness() {
        use floorlight_protocol::AttrValue;
        let off = [0.1, 0.1, 0.1, 1.0];
        let v = light_visual(&st("off"), off);
        assert_eq!(v.emissive, [0.0; 4]);
        assert_eq!(v.color, off, "off is the neutral palette colour");
        assert_eq!(light_visual(&st("unavailable"), off).color, off);
        let mut on = st("on");
        assert_eq!(light_visual(&on, off).emissive, [1.0, 0.82, 0.48, 1.0]);
        assert_eq!(
            light_visual(&on, off).color,
            [0.0; 4],
            "on keeps the base colour"
        );
        on.attributes = vec![
            ("brightness".into(), AttrValue::Num(127.5)),
            (
                "rgb_color".into(),
                AttrValue::List(vec![
                    AttrValue::Num(255.0),
                    AttrValue::Num(0.0),
                    AttrValue::Num(0.0),
                ]),
            ),
        ];
        assert_eq!(light_visual(&on, off).emissive, [1.0, 0.0, 0.0, 0.5]);
    }

    #[test]
    fn default_keeps_the_uploaded_look() {
        let v = VisualState::default();
        assert_eq!(v.color, [0.0; 4], "alpha 0 = keep the base colour");
        assert_eq!(v.emissive, [0.0; 4]);
        assert_eq!(v.open, 0.0);
    }
}
