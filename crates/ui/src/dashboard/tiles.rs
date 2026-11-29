//! Dashboard tiles: threshold levels, formatting (including uptime and services), grid
//! columns and colours (P4.4.3).

use std::fmt::Write as _;

use floorlight_core::Replica;
use floorlight_protocol::dash::{Metric, Tile};
use floorlight_protocol::{AttrValue, EntityState, attr};

use crate::I18n;
use crate::overlay::format::{ValueKind, format_value, numeric};

/// Alert level of a tile (ordered by severity so `max` gives the worst level).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum TileLevel {
    #[default]
    Normal,
    Warn,
    Crit,
}

impl TileLevel {
    /// Accent / border colour for this level.
    pub fn color(self) -> egui::Color32 {
        match self {
            Self::Normal => egui::Color32::from_rgb(96, 178, 224),
            Self::Warn => egui::Color32::from_rgb(245, 175, 50),
            Self::Crit => egui::Color32::from_rgb(235, 85, 75),
        }
    }

    /// Subtle tile fill tint for warn/crit.
    pub fn fill(self) -> egui::Color32 {
        match self {
            Self::Normal => egui::Color32::from_rgba_unmultiplied(24, 34, 48, 235),
            Self::Warn => egui::Color32::from_rgba_unmultiplied(64, 48, 20, 235),
            Self::Crit => egui::Color32::from_rgba_unmultiplied(72, 26, 26, 235),
        }
    }
}

/// Classifies a service entity's state: `Some(true)` = up, `Some(false)` = down,
/// `None` = unavailable / unknown.
fn service_up(state: &str) -> Option<bool> {
    match state.trim().to_ascii_lowercase().as_str() {
        "on" | "running" | "up" | "ok" | "connected" | "active" | "healthy" | "true" | "1" => {
            Some(true)
        }
        "off" | "stopped" | "exited" | "dead" | "down" | "failed" | "error" | "disconnected"
        | "false" | "0" => Some(false),
        _ => None,
    }
}

/// Counts `(up, down, total)` for a `Services` tile. Entities that are `unavailable` or
/// missing count towards `total` (not `up` and not explicitly `down`).
pub fn service_counts(tile: &Tile, replica: &Replica) -> (usize, usize, usize) {
    let mut up = 0usize;
    let mut down = 0usize;
    for e in &tile.entities {
        if let Some(s) = replica.view(e) {
            match service_up(&s.state) {
                Some(true) => up += 1,
                Some(false) => down += 1,
                None => {}
            }
        }
    }
    (up, down, tile.entities.len())
}

/// Evaluates `tile` against `replica`. Non-numeric or unavailable states never fire a
/// threshold (review focus 5).
pub fn tile_level(tile: &Tile, replica: &Replica) -> TileLevel {
    if tile.metric == Metric::Services {
        let (_, down, _) = service_counts(tile, replica);
        return if down > 0 {
            TileLevel::Crit
        } else {
            TileLevel::Normal
        };
    }
    let Some(e) = tile.entities.first() else {
        return TileLevel::Normal;
    };
    let Some(state) = replica.view(e) else {
        return TileLevel::Normal;
    };
    let Some(v) = numeric(state) else {
        return TileLevel::Normal;
    };
    if let Some(c) = tile.crit
        && v >= f64::from(c)
    {
        return TileLevel::Crit;
    }
    if let Some(w) = tile.warn
        && v >= f64::from(w)
    {
        return TileLevel::Warn;
    }
    TileLevel::Normal
}

/// Parses an ISO-8601 UTC / offset timestamp (`YYYY-MM-DDTHH:MM:SS[.fff][Z|+HH:MM|-HH:MM]`)
/// into Unix seconds. Pure integer math (Howard Hinnant's `days_from_civil`), wasm-clean.
pub fn parse_iso8601_unix_s(s: &str) -> Option<i64> {
    let b = s.trim().as_bytes();
    if b.len() < 19 {
        return None;
    }
    let dig = |from: usize, len: usize| -> Option<i64> {
        std::str::from_utf8(b.get(from..from + len)?)
            .ok()?
            .parse()
            .ok()
    };
    if b[4] != b'-'
        || b[7] != b'-'
        || (b[10] != b'T' && b[10] != b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let y = dig(0, 4)?;
    let m = dig(5, 2)?;
    let d = dig(8, 2)?;
    let hh = dig(11, 2)?;
    let mm = dig(14, 2)?;
    let ss = dig(17, 2)?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    // skip optional fractional seconds
    let mut i = 19;
    if b.get(i) == Some(&b'.') {
        i += 1;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
    }
    let offset_s = match b.get(i) {
        None | Some(b'Z' | b'z') => 0i64,
        Some(sign @ (b'+' | b'-')) => {
            let oh = dig(i + 1, 2)?;
            let om = if b.get(i + 3) == Some(&b':') {
                dig(i + 4, 2)?
            } else {
                dig(i + 3, 2)?
            };
            let secs = oh * 3600 + om * 60;
            if *sign == b'+' { secs } else { -secs }
        }
        _ => return None,
    };
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = y_adj.div_euclid(400);
    let yoe = y_adj.rem_euclid(400);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss - offset_s)
}

/// Formats a duration in seconds as `3 d 4 h` (or `4 h 12 m` / `12 m`).
pub fn format_uptime(out: &mut String, secs: i64) {
    out.clear();
    if secs < 0 {
        out.push('–');
        return;
    }
    let mins = secs / 60;
    let days = mins / (60 * 24);
    let hours = (mins / 60) % 24;
    let rem_m = mins % 60;
    if days > 0 {
        let _ = write!(out, "{days} d {hours} h");
    } else if hours > 0 {
        let _ = write!(out, "{hours} h {rem_m} m");
    } else {
        let _ = write!(out, "{rem_m} m");
    }
}

fn uptime_seconds(state: &EntityState, now_unix_s: Option<i64>) -> Option<i64> {
    if let Some(v) = numeric(state) {
        let unit = match attr(&state.attributes, "unit_of_measurement") {
            Some(AttrValue::Str(u)) => u.trim(),
            _ => "s",
        };
        let mult = match unit {
            "d" | "days" | "day" => 86_400.0,
            "h" | "hr" | "hours" | "hour" => 3_600.0,
            "m" | "min" | "minutes" => 60.0,
            _ => 1.0,
        };
        let s = (v * mult).round();
        return (s.is_finite() && s >= 0.0).then_some(s as i64);
    }
    let boot = parse_iso8601_unix_s(&state.state)?;
    let now = now_unix_s?;
    (now >= boot).then_some(now - boot)
}

/// Formats `tile`'s current value into `out` (cleared first).
pub fn format_tile_value(
    out: &mut String,
    tile: &Tile,
    replica: &Replica,
    lang: &str,
    now_unix_s: Option<i64>,
) {
    out.clear();
    if tile.metric == Metric::Services {
        let (up, _, total) = service_counts(tile, replica);
        if total == 0 {
            out.push('–');
        } else {
            let _ = write!(out, "{up}/{total}");
        }
        return;
    }
    let Some(state) = tile.entities.first().and_then(|e| replica.view(e)) else {
        out.push('–');
        return;
    };
    match tile.metric {
        Metric::Uptime => match uptime_seconds(state, now_unix_s) {
            Some(s) => format_uptime(out, s),
            None => out.push('–'),
        },
        Metric::Temperature => format_value(out, state, ValueKind::Temperature, lang),
        Metric::CpuPercent | Metric::RamPercent | Metric::Disk => {
            format_value(out, state, ValueKind::Humidity, lang)
        }
        Metric::Load | Metric::NetRx | Metric::NetTx | Metric::Generic => {
            format_value(out, state, ValueKind::Generic, lang)
        }
        Metric::Services => unreachable!(),
    }
}

/// Fluent key for a metric's default label.
pub fn metric_key(m: Metric) -> &'static str {
    match m {
        Metric::CpuPercent => "dash-metric-cpu",
        Metric::Load => "dash-metric-load",
        Metric::Temperature => "dash-metric-temp",
        Metric::RamPercent => "dash-metric-ram",
        Metric::Disk => "dash-metric-disk",
        Metric::NetRx => "dash-metric-net-rx",
        Metric::NetTx => "dash-metric-net-tx",
        Metric::Uptime => "dash-metric-uptime",
        Metric::Services => "dash-metric-services",
        Metric::Generic => "dash-metric-generic",
    }
}

/// Display label of a tile: custom label if set, otherwise the localized metric name.
pub fn tile_label<'a>(tile: &'a Tile, i18n: &I18n) -> std::borrow::Cow<'a, str> {
    match &tile.label {
        Some(l) if !l.trim().is_empty() => std::borrow::Cow::Borrowed(l),
        _ => std::borrow::Cow::Owned(i18n.t(metric_key(tile.metric)).into_owned()),
    }
}

/// Minimum tile size (logical px, P4.4.3).
pub const MIN_TILE_W: f32 = 180.0;
pub const MIN_TILE_H: f32 = 120.0;
pub const TILE_GAP: f32 = 12.0;

/// Column count for `avail_width`: at least 180 px per tile, 2 columns at 800 px.
pub fn grid_columns(avail_width: f32) -> usize {
    if avail_width < MIN_TILE_W * 2.0 + TILE_GAP {
        1
    } else if avail_width <= 840.0 {
        2
    } else {
        let cols = ((avail_width + TILE_GAP) / 280.0).floor() as usize;
        cols.clamp(3, 6)
    }
}
