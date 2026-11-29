//! Value formatting for overlays (P4.1.3): locale, unit and "–" for anything that is not
//! a finite number.

use std::fmt::Write as _;

use floorlight_protocol::{AttrValue, EntityState, attr};

/// What a value is; sets its decimals and the fallback unit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ValueKind {
    /// 1 decimal, °C.
    Temperature,
    /// 0 decimals, %.
    Humidity,
    /// 0 decimals, ppm.
    Co2,
    /// Up to 2 decimals (trailing zeros trimmed), no unit unless the entity has one.
    Generic,
}

impl ValueKind {
    /// The kind for an HA `device_class`.
    pub fn of_device_class(class: Option<&str>) -> Self {
        match class {
            Some("temperature") => Self::Temperature,
            Some("humidity") => Self::Humidity,
            Some("carbon_dioxide") => Self::Co2,
            _ => Self::Generic,
        }
    }

    fn decimals(self) -> usize {
        match self {
            Self::Temperature => 1,
            Self::Humidity | Self::Co2 => 0,
            Self::Generic => 2,
        }
    }

    fn fallback_unit(self) -> &'static str {
        match self {
            Self::Temperature => "°C",
            Self::Humidity => "%",
            Self::Co2 => "ppm",
            Self::Generic => "",
        }
    }
}

/// The state as a finite number, if it is one.
pub fn numeric(state: &EntityState) -> Option<f64> {
    state
        .state
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

/// Writes `state` into `out` (cleared first): the number with the kind's decimals, the
/// decimal comma for `de`, and the entity's `unit_of_measurement` (or the kind's
/// fallback). `unavailable`, `unknown`, empty and non-finite states give "–".
pub fn format_value(out: &mut String, state: &EntityState, kind: ValueKind, lang: &str) {
    out.clear();
    let Some(v) = numeric(state) else {
        out.push('–');
        return;
    };
    let _ = write!(out, "{v:.*}", kind.decimals());
    if kind == ValueKind::Generic && out.contains('.') {
        let trimmed = out.trim_end_matches('0').trim_end_matches('.').len();
        out.truncate(trimmed);
    }
    // "-0.0" reads as a sign error
    if out.starts_with('-') && out[1..].chars().all(|c| c == '0' || c == '.') {
        out.remove(0);
    }
    if lang == "de"
        && let Some(i) = out.find('.')
    {
        out.replace_range(i..=i, ",");
    }
    let unit = match attr(&state.attributes, "unit_of_measurement") {
        Some(AttrValue::Str(u)) => u.as_ref(),
        _ => kind.fallback_unit(),
    };
    if !unit.is_empty() {
        out.push(' ');
        out.push_str(unit);
    }
}
