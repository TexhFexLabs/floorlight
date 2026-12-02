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

/// The most decimals any shown value gets (F6).
pub const MAX_DECIMALS: usize = 2;

/// The one number formatter for every shown value (F6): rounds `v` to `decimals` (at most
/// [`MAX_DECIMALS`]), trims trailing zeros when `trim` (`1.50` → `1.5`, `2.00` → `2`),
/// never shows `-0`, and uses the decimal comma for `de`. Appends to `out`.
pub fn write_number(out: &mut String, v: f64, decimals: usize, trim: bool, lang: &str) {
    let start = out.len();
    if !v.is_finite() {
        out.push('–');
        return;
    }
    let _ = write!(out, "{v:.*}", decimals.min(MAX_DECIMALS));
    if trim && out[start..].contains('.') {
        let trimmed = start
            + out[start..]
                .trim_end_matches('0')
                .trim_end_matches('.')
                .len();
        out.truncate(trimmed);
    }
    // "-0.0" reads as a sign error
    if out[start..].starts_with('-') && out[start + 1..].chars().all(|c| c == '0' || c == '.') {
        out.remove(start);
    }
    if lang == "de"
        && let Some(i) = out[start..].find('.')
    {
        out.replace_range(start + i..=start + i, ",");
    }
}

/// [`write_number`] into a new string.
pub fn number(v: f64, decimals: usize, trim: bool, lang: &str) -> String {
    let mut s = String::new();
    write_number(&mut s, v, decimals, trim, lang);
    s
}

/// A state as the UI shows it in a line of text (F6): a number through [`format_value`]
/// (its kind, unit and at most two decimals), a known word translated (`on` → "An"), any
/// other text as it is.
pub fn state_text(state: &EntityState, i18n: &crate::I18n) -> String {
    if numeric(state).is_some() {
        let mut out = String::new();
        format_value(&mut out, state, kind_of(state), i18n.lang());
        return out;
    }
    let key = format!("panel-state-{}", state.state);
    let word = i18n.t(&key);
    if word.starts_with("panel-state-") {
        state.state.to_string()
    } else {
        word.into_owned()
    }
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
    write_number(out, v, kind.decimals(), kind == ValueKind::Generic, lang);
    let unit = match attr(&state.attributes, "unit_of_measurement") {
        Some(AttrValue::Str(u)) => u.as_ref(),
        _ => kind.fallback_unit(),
    };
    if !unit.is_empty() {
        out.push(' ');
        out.push_str(unit);
    }
}

/// How a value reads against comfort thresholds (sensor badges, P5.F.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Normal,
    Warn,
    Alert,
    /// Not a number (unavailable, unknown).
    Unknown,
}

/// CO₂ from this level on is a warning (ppm).
pub const CO2_WARN_PPM: f64 = 1_000.0;
/// CO₂ from this level on is an alert (ppm, the climate badge's "important" level).
pub const CO2_ALERT_PPM: f64 = 1_400.0;
/// Relative humidity outside this range is a warning (%).
pub const HUMIDITY_OK: std::ops::RangeInclusive<f64> = 30.0..=65.0;
/// Temperature outside this range is a warning (°C).
pub const TEMPERATURE_OK: std::ops::RangeInclusive<f64> = 16.0..=28.0;

/// The status of `value` for `kind`.
pub fn status(kind: ValueKind, value: Option<f64>) -> Status {
    let Some(v) = value else {
        return Status::Unknown;
    };
    match kind {
        ValueKind::Co2 if v >= CO2_ALERT_PPM => Status::Alert,
        ValueKind::Co2 if v >= CO2_WARN_PPM => Status::Warn,
        ValueKind::Humidity if !HUMIDITY_OK.contains(&v) => Status::Warn,
        ValueKind::Temperature if !TEMPERATURE_OK.contains(&v) => Status::Warn,
        _ => Status::Normal,
    }
}

/// The kind of a sensor state: its `device_class`, else its unit.
pub fn kind_of(state: &EntityState) -> ValueKind {
    let class = match attr(&state.attributes, "device_class") {
        Some(AttrValue::Str(c)) => Some(c.as_ref()),
        _ => None,
    };
    let by_class = ValueKind::of_device_class(class);
    if by_class != ValueKind::Generic {
        return by_class;
    }
    match attr(&state.attributes, "unit_of_measurement") {
        Some(AttrValue::Str(u)) => match u.as_ref() {
            "°C" | "°F" | "K" => ValueKind::Temperature,
            "ppm" => ValueKind::Co2,
            _ => ValueKind::Generic,
        },
        _ => ValueKind::Generic,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(v: &str, unit: Option<&str>) -> EntityState {
        EntityState {
            state: v.into(),
            attributes: unit
                .map(|u| vec![("unit_of_measurement".into(), AttrValue::Str(u.into()))])
                .unwrap_or_default(),
            last_changed: 0.0,
            last_updated: 0.0,
        }
    }

    /// F6: the terrace showed `-1.3500000000238`; every value has at most two decimals,
    /// trailing zeros trimmed for generic values, one decimal for temperatures.
    #[test]
    fn numbers_have_at_most_two_decimals() {
        assert_eq!(number(-1.3500000000238, 2, true, "en"), "-1.35");
        assert_eq!(number(-1.3500000000238, 2, true, "de"), "-1,35");
        assert_eq!(number(2.0, 2, true, "en"), "2");
        assert_eq!(number(2.5, 2, true, "en"), "2.5");
        assert_eq!(number(1.23456, 5, false, "en"), "1.23", "capped at two");
        assert_eq!(number(-0.001, 1, false, "en"), "0.0", "no -0");
        assert_eq!(number(f64::NAN, 2, true, "en"), "–");
        let mut out = String::new();
        let t = st("-1.3500000000238", Some("°C"));
        format_value(&mut out, &t, ValueKind::Temperature, "de");
        assert_eq!(out, "-1,4 °C");
        format_value(
            &mut out,
            &st("3.10000001", Some("m/s")),
            ValueKind::Generic,
            "en",
        );
        assert_eq!(out, "3.1 m/s");
        let p = st("1013.2500001", Some("hPa"));
        format_value(&mut out, &p, ValueKind::Generic, "de");
        assert_eq!(out, "1013,25 hPa");
    }

    #[test]
    fn state_text_formats_numbers_and_translates_words() {
        let i18n = crate::I18n::new("de");
        let t = st("-1.3500000000238", Some("°C"));
        assert_eq!(state_text(&t, &i18n), "-1,4 °C");
        assert_eq!(state_text(&st("0.50000001", None), &i18n), "0,5");
        assert_eq!(state_text(&st("on", None), &i18n), i18n.t("panel-state-on"));
        assert_eq!(state_text(&st("heat_cool", None), &i18n), "heat_cool");
    }
}
