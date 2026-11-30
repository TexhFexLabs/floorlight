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
    /// Revolutions per second of the object's moving parts (fans, P7.1.2); 0 = still.
    pub spin: f32,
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

/// A colour temperature as linear RGB (Tanner Helland's fit, clamped to 1000–40000 K;
/// non-finite input is treated as 6500 K).
pub fn kelvin_to_linear_rgb(kelvin: f64) -> [f32; 3] {
    let k = if kelvin.is_finite() { kelvin } else { 6500.0 };
    let t = k.clamp(1000.0, 40000.0) / 100.0;
    let r = if t <= 66.0 {
        255.0
    } else {
        329.698_727_446 * (t - 60.0).powf(-0.133_204_759_2)
    };
    let g = if t <= 66.0 {
        99.470_802_586_1 * t.ln() - 161.119_568_166_1
    } else {
        288.122_169_528_3 * (t - 60.0).powf(-0.075_514_849_2)
    };
    let b = if t >= 66.0 {
        255.0
    } else if t <= 19.0 {
        0.0
    } else {
        138.517_731_223_1 * (t - 10.0).ln() - 305.044_792_730_7
    };
    [srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b)]
}

/// HA `hs_color` (hue 0–360°, saturation 0–100 %) at full value, as linear RGB.
pub fn hs_to_linear_rgb(hue: f64, sat: f64) -> [f32; 3] {
    let h = hue.rem_euclid(360.0) / 60.0;
    let s = (sat / 100.0).clamp(0.0, 1.0);
    let f = h - h.floor();
    let (p, q, t) = (1.0 - s, 1.0 - s * f, 1.0 - s * (1.0 - f));
    let (r, g, b) = match h as u32 {
        0 => (1.0, t, p),
        1 => (q, 1.0, p),
        2 => (p, 1.0, t),
        3 => (p, q, 1.0),
        4 => (t, p, 1.0),
        _ => (1.0, p, q),
    };
    [
        srgb_to_linear(r * 255.0),
        srgb_to_linear(g * 255.0),
        srgb_to_linear(b * 255.0),
    ]
}

fn num_list<const N: usize>(state: &EntityState, key: &str) -> Option<[f64; N]> {
    match attr(&state.attributes, key) {
        Some(AttrValue::List(c)) if c.len() == N => {
            let mut out = [0.0; N];
            for (o, v) in out.iter_mut().zip(c) {
                let AttrValue::Num(x) = v else { return None };
                *o = *x;
            }
            Some(out)
        }
        _ => None,
    }
}

/// A light: while `on`, the emissive colour comes from `rgb_color`, else `hs_color`, else
/// `color_temp_kelvin`, else warm white, scaled by `brightness / 255`; otherwise the
/// neutral `off` palette colour and no emissive.
pub fn light_visual(state: &EntityState, off: [f32; 4]) -> VisualState {
    if !is_on(state) {
        return VisualState {
            color: off,
            ..VisualState::default()
        };
    }
    let rgb = if let Some(c) = num_list::<3>(state, "rgb_color") {
        c.map(srgb_to_linear)
    } else if let Some([h, s]) = num_list::<2>(state, "hs_color") {
        hs_to_linear_rgb(h, s)
    } else if let Some(AttrValue::Num(k)) = attr(&state.attributes, "color_temp_kelvin") {
        kelvin_to_linear_rgb(*k)
    } else {
        WARM_WHITE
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

fn num(state: &EntityState, key: &str) -> Option<f64> {
    match attr(&state.attributes, key) {
        Some(AttrValue::Num(v)) if v.is_finite() => Some(*v),
        _ => None,
    }
}

/// A cover (P7.1.1): `open` is `current_position / 100` when HA reports it, else 1 for
/// `open`/`opening`/`closing` and 0 otherwise.
pub fn cover_visual(state: &EntityState) -> VisualState {
    let open = match num(state, "current_position") {
        Some(p) => (p / 100.0).clamp(0.0, 1.0) as f32,
        None => match &*state.state {
            "open" | "opening" | "closing" => 1.0,
            _ => 0.0,
        },
    };
    VisualState {
        open,
        ..VisualState::default()
    }
}

/// Revolutions per second of a fan at 100 % (P7.1.2).
pub const FAN_MAX_RPS: f32 = 3.0;

/// A fan (P7.1.2): spins at `percentage / 100 × FAN_MAX_RPS` while `on` (full speed when
/// HA reports no percentage).
pub fn fan_visual(state: &EntityState) -> VisualState {
    if !is_on(state) {
        return VisualState::default();
    }
    let pct = num(state, "percentage").unwrap_or(100.0).clamp(0.0, 100.0) as f32;
    VisualState {
        spin: pct / 100.0 * FAN_MAX_RPS,
        ..VisualState::default()
    }
}

/// Lock pin colours (linear RGB): locked green, open amber, jammed or unknown red.
pub const LOCK_LOCKED: [f32; 3] = [0.1, 0.8, 0.25];
pub const LOCK_UNLOCKED: [f32; 3] = [1.0, 0.55, 0.05];
pub const LOCK_PROBLEM: [f32; 3] = [0.95, 0.1, 0.1];

/// A lock (P7.1.3): the pin shows the state.
pub fn lock_visual(state: &EntityState) -> VisualState {
    let c = match &*state.state {
        "locked" | "locking" => LOCK_LOCKED,
        "unlocked" | "unlocking" | "open" | "opening" => LOCK_UNLOCKED,
        _ => LOCK_PROBLEM,
    };
    VisualState {
        emissive: [c[0], c[1], c[2], 1.0],
        ..VisualState::default()
    }
}

/// Heating and cooling tints (linear RGB).
pub const CLIMATE_HEAT: [f32; 3] = [1.0, 0.35, 0.05];
pub const CLIMATE_COOL: [f32; 3] = [0.1, 0.45, 1.0];

/// A climate entity (P7.1.2): tinted while HA reports it heating or cooling.
pub fn climate_visual(state: &EntityState) -> VisualState {
    let c = match attr(&state.attributes, "hvac_action") {
        Some(AttrValue::Str(a)) if &**a == "heating" => CLIMATE_HEAT,
        Some(AttrValue::Str(a)) if &**a == "cooling" => CLIMATE_COOL,
        _ => return VisualState::default(),
    };
    VisualState {
        emissive: [c[0], c[1], c[2], 1.0],
        ..VisualState::default()
    }
}

#[cfg(test)]
mod tests {
    use floorlight_protocol::AttrValue;

    use super::*;

    fn with(state: &str, attrs: &[(&str, AttrValue)]) -> EntityState {
        let mut s = st(state);
        s.attributes = attrs
            .iter()
            .map(|(k, v)| ((*k).into(), v.clone()))
            .collect();
        s.attributes.sort_by(|a, b| a.0.cmp(&b.0));
        s
    }

    #[test]
    fn cover_visual_open_follows_position() {
        let v = cover_visual(&with("open", &[("current_position", AttrValue::Num(30.0))]));
        assert!((v.open - 0.3).abs() < 1e-6);
        assert_eq!(cover_visual(&st("open")).open, 1.0);
        assert_eq!(cover_visual(&st("closed")).open, 0.0);
        assert_eq!(cover_visual(&st("unavailable")).open, 0.0);
    }

    #[test]
    fn fan_spin_follows_percentage() {
        let v = fan_visual(&with("on", &[("percentage", AttrValue::Num(50.0))]));
        assert!((v.spin - FAN_MAX_RPS / 2.0).abs() < 1e-6);
        assert_eq!(fan_visual(&st("on")).spin, FAN_MAX_RPS);
        assert_eq!(fan_visual(&st("off")).spin, 0.0);
    }

    #[test]
    fn lock_colours_by_state() {
        assert_eq!(&lock_visual(&st("locked")).emissive[..3], &LOCK_LOCKED);
        assert_eq!(&lock_visual(&st("unlocked")).emissive[..3], &LOCK_UNLOCKED);
        assert_eq!(&lock_visual(&st("jammed")).emissive[..3], &LOCK_PROBLEM);
    }

    #[test]
    fn heating_tints_orange() {
        let heat = with("heat", &[("hvac_action", AttrValue::Str("heating".into()))]);
        assert_eq!(&climate_visual(&heat).emissive[..3], &CLIMATE_HEAT);
        let idle = with("heat", &[("hvac_action", AttrValue::Str("idle".into()))]);
        assert_eq!(climate_visual(&idle), VisualState::default());
    }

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

    fn lit(attrs: Vec<(&str, AttrValue)>) -> EntityState {
        let mut s = st("on");
        s.attributes = attrs.into_iter().map(|(k, v)| (k.into(), v)).collect();
        s.attributes.sort_by(|a, b| a.0.cmp(&b.0));
        s
    }

    fn nums(v: &[f64]) -> AttrValue {
        AttrValue::List(v.iter().map(|&x| AttrValue::Num(x)).collect())
    }

    fn close(a: [f32; 3], b: [f32; 3], tol: f32) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
    }

    const OFF: [f32; 4] = [0.1, 0.1, 0.1, 1.0];

    #[test]
    fn light_colour_sources() {
        let rgb = |s: &EntityState| {
            let e = light_visual(s, OFF).emissive;
            [e[0], e[1], e[2]]
        };
        assert!(close(
            rgb(&lit(vec![("rgb_color", nums(&[255.0, 0.0, 0.0]))])),
            [1.0, 0.0, 0.0],
            1e-6
        ));
        assert!(close(
            rgb(&lit(vec![("hs_color", nums(&[120.0, 100.0]))])),
            [0.0, 1.0, 0.0],
            1e-6
        ));
        let warm = rgb(&lit(vec![("color_temp_kelvin", AttrValue::Num(2700.0))]));
        assert!(warm[0] > warm[1] && warm[1] > warm[2], "{warm:?}");
        assert_eq!(rgb(&lit(vec![])), WARM_WHITE);
        // priority: rgb > hs > kelvin
        let all = lit(vec![
            ("rgb_color", nums(&[0.0, 0.0, 255.0])),
            ("hs_color", nums(&[0.0, 100.0])),
            ("color_temp_kelvin", AttrValue::Num(2000.0)),
        ]);
        assert!(close(rgb(&all), [0.0, 0.0, 1.0], 1e-6));
        let hs_kelvin = lit(vec![
            ("hs_color", nums(&[0.0, 100.0])),
            ("color_temp_kelvin", AttrValue::Num(6500.0)),
        ]);
        assert!(close(rgb(&hs_kelvin), [1.0, 0.0, 0.0], 1e-6));
    }

    #[test]
    fn brightness_is_intensity() {
        let half = lit(vec![("brightness", AttrValue::Num(128.0))]);
        assert!((light_visual(&half, OFF).emissive[3] - 0.502).abs() < 1e-3);
        assert_eq!(light_visual(&lit(vec![]), OFF).emissive[3], 1.0);
        let none = lit(vec![("brightness", AttrValue::Null)]);
        assert_eq!(light_visual(&none, OFF).emissive[3], 1.0);
    }

    #[test]
    fn off_is_neutral() {
        for s in ["off", "unavailable", "unknown"] {
            let v = light_visual(&st(s), OFF);
            assert_eq!(v.color, OFF, "{s}");
            assert_eq!(v.emissive, [0.0; 4], "{s}");
        }
    }

    #[test]
    fn kelvin_curve() {
        assert!(
            close(kelvin_to_linear_rgb(6500.0), [1.0, 1.0, 1.0], 0.05),
            "{:?}",
            kelvin_to_linear_rgb(6500.0)
        );
        assert!(kelvin_to_linear_rgb(1000.0)[2] < 0.05);
        // clamped, never NaN
        for k in [0.0, -5.0, 1e9, f64::NAN] {
            assert!(kelvin_to_linear_rgb(k).iter().all(|c| c.is_finite()), "{k}");
        }
    }

    #[test]
    fn hs_wheel() {
        assert!(close(hs_to_linear_rgb(0.0, 100.0), [1.0, 0.0, 0.0], 1e-6));
        assert!(close(hs_to_linear_rgb(240.0, 100.0), [0.0, 0.0, 1.0], 1e-6));
        assert!(close(hs_to_linear_rgb(77.0, 0.0), [1.0, 1.0, 1.0], 1e-6));
        assert!(close(hs_to_linear_rgb(360.0, 100.0), [1.0, 0.0, 0.0], 1e-6));
    }

    #[test]
    fn default_keeps_the_uploaded_look() {
        let v = VisualState::default();
        assert_eq!(v.color, [0.0; 4], "alpha 0 = keep the base colour");
        assert_eq!(v.emissive, [0.0; 4]);
        assert_eq!(v.open, 0.0);
    }
}
