//! Appliances (1.3, ADR 0067): a washer, dryer, dishwasher or oven glows while it runs and
//! shows its remaining time when a sensor provides it. "Runs" comes from a power sensor
//! above a threshold (the most reliable signal, e.g. a smart plug), else from the state
//! words appliances report ("Running", "Spin", "Drying", …).

use floorlight_core::Replica;
use floorlight_house::ApplianceBinding;
use floorlight_protocol::{AttrValue, EntityRef, EntityState, attr};

/// Watts above which an appliance with a power sensor runs, unless the house sets one.
pub const DEFAULT_THRESHOLD_W: f32 = 5.0;

/// Word stems that mean "running" (lower case); a word must start with one.
const RUNNING_STEMS: [&str; 9] = [
    "run", "wash", "dry", "rins", "spin", "heat", "cook", "bak", "clean",
];
/// Whole words that mean "running".
const RUNNING_WORDS: [&str; 4] = ["active", "busy", "on", "started"];
/// Word stems that mean "not running", checked first (`inactive` before `active`, Miele's
/// `programmed` is set up but not started).
const STOPPED_STEMS: [&str; 15] = [
    "off",
    "idle",
    "standby",
    "finish",
    "done",
    "end",
    "ready",
    "unavailable",
    "unknown",
    "pause",
    "inactive",
    "programmed",
    "waiting",
    "delayed",
    "failure",
];

/// Whether a state word says the appliance runs. Words, not substrings: Home Connect's
/// `BSH.Common.EnumType.OperationState.Inactive` is judged by its last part (`Inactive`),
/// so neither `inactive` nor `common` reads as running; Miele's `in_use` runs (phase 12
/// review I4).
pub fn state_runs(state: &str) -> bool {
    let s = state.trim().to_lowercase();
    let last = s.rsplit('.').next().unwrap_or(&s);
    if last.is_empty() {
        return false;
    }
    let words: Vec<&str> = last
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    if words
        .iter()
        .any(|w| STOPPED_STEMS.iter().any(|st| w.starts_with(st)) || *w == "stand")
    {
        return false;
    }
    if last.contains("in_use") || last.contains("inuse") || last.contains("in use") {
        return true;
    }
    words
        .iter()
        .any(|w| RUNNING_WORDS.contains(w) || RUNNING_STEMS.iter().any(|st| w.starts_with(st)))
}

/// Whether the appliance bound to `entity` (in `state`) runs, with `binding`.
pub fn running(
    state: Option<&EntityState>,
    power_w: Option<f32>,
    binding: &ApplianceBinding,
) -> bool {
    let threshold = binding.threshold_w.unwrap_or(DEFAULT_THRESHOLD_W);
    if binding.power.is_some() {
        return power_w.is_some_and(|w| w > threshold);
    }
    let Some(s) = state else { return false };
    // the bound entity may itself be a power sensor (a plug)
    match super::energy::watts(s) {
        Some(w) => w > threshold,
        None => state_runs(&s.state),
    }
}

/// Unix seconds of an ISO 8601 time as HA writes it (`2026-12-12T14:30:00+00:00`,
/// fractions and `Z` allowed).
pub fn parse_iso_s(s: &str) -> Option<i64> {
    let s = s.trim();
    let (date, rest) = s.split_once('T').or_else(|| s.split_once(' '))?;
    let mut d = date.split('-');
    let (y, m, day): (i64, i64, i64) = (
        d.next()?.parse().ok()?,
        d.next()?.parse().ok()?,
        d.next()?.parse().ok()?,
    );
    let (time, offset_s) = match rest.find(['+', '-', 'Z']) {
        Some(i) => {
            let (t, o) = rest.split_at(i);
            let off = if o == "Z" {
                0
            } else {
                let sign = if o.starts_with('-') { -1 } else { 1 };
                let mut p = o[1..].split(':');
                let h: i64 = p.next()?.parse().ok()?;
                let mi: i64 = p.next().unwrap_or("0").parse().ok()?;
                sign * (h * 3600 + mi * 60)
            };
            (t, off)
        }
        None => (rest, 0),
    };
    let mut t = time.split(':');
    let (h, mi): (i64, i64) = (t.next()?.parse().ok()?, t.next()?.parse().ok()?);
    let sec: f64 = t.next().unwrap_or("0").parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) {
        return None;
    }
    // days from civil (Howard Hinnant)
    let yy = if m <= 2 { y - 1 } else { y };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + mi * 60 + sec as i64 - offset_s)
}

/// Minutes from a duration text "1:05:00" / "0:42" (h:mm[:ss]).
fn hms_minutes(s: &str) -> Option<f32> {
    let parts: Vec<f32> = s
        .trim()
        .split(':')
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    match parts[..] {
        [h, m, sec] => Some(h * 60.0 + m + sec / 60.0),
        [h, m] => Some(h * 60.0 + m),
        _ => None,
    }
}

/// The remaining minutes a sensor reports: a number with a time unit (min, h, s), a
/// duration text, or an end time (timestamp) compared with `now_unix_ms`.
pub fn remaining_minutes(state: &EntityState, now_unix_ms: u64) -> Option<f32> {
    let raw = state.state.trim();
    let unit = match attr(&state.attributes, "unit_of_measurement") {
        Some(AttrValue::Str(u)) => u.trim().to_lowercase(),
        _ => String::new(),
    };
    if let Ok(v) = raw.parse::<f32>()
        && v.is_finite()
    {
        let min = match unit.as_str() {
            "h" => v * 60.0,
            "s" => v / 60.0,
            _ => v,
        };
        return Some(min.max(0.0));
    }
    if let Some(m) = hms_minutes(raw) {
        return Some(m);
    }
    let end = parse_iso_s(raw)?;
    let left = end as f64 - now_unix_ms as f64 / 1000.0;
    Some((left / 60.0).max(0.0) as f32)
}

/// "0:42", "1:05" (hours:minutes, rounded up to the next minute).
pub fn remaining_text(minutes: f32) -> String {
    let m = minutes.max(0.0).ceil() as u32;
    format!("{}:{:02}", m / 60, m % 60)
}

/// What an appliance shows now.
#[derive(Clone, Debug, PartialEq)]
pub struct ApplianceVm {
    pub running: bool,
    /// Minutes left, while running and known.
    pub remaining_min: Option<f32>,
}

impl ApplianceVm {
    pub fn read(
        replica: &Replica,
        entity: Option<&EntityRef>,
        binding: &ApplianceBinding,
        now_unix_ms: u64,
    ) -> Self {
        let state = entity.and_then(|e| replica.view(e));
        let power = binding
            .power
            .as_ref()
            .and_then(|p| replica.view(&p.to_ref()))
            .and_then(super::energy::watts);
        let running = running(state, power, binding);
        let remaining_min = running
            .then(|| {
                binding
                    .remaining
                    .as_ref()
                    .and_then(|r| replica.view(&r.to_ref()))
                    .and_then(|s| remaining_minutes(s, now_unix_ms))
                    .or_else(|| {
                        // some integrations put it on the appliance entity itself
                        state.and_then(|s| match attr(&s.attributes, "remaining_time") {
                            Some(AttrValue::Num(m)) => Some(*m as f32),
                            Some(AttrValue::Str(t)) => hms_minutes(t),
                            _ => None,
                        })
                    })
            })
            .flatten();
        Self {
            running,
            remaining_min,
        }
    }

    /// The badge text: the remaining time, else nothing (the glow says it runs).
    pub fn badge(&self) -> Option<String> {
        self.remaining_min.map(remaining_text)
    }
}

#[cfg(test)]
mod tests {
    use floorlight_house::Entity;
    use floorlight_protocol::{ServerMsg, SourceId};

    use super::*;

    fn st(state: &str, attrs: &[(&str, AttrValue)]) -> EntityState {
        EntityState {
            state: state.into(),
            attributes: attrs
                .iter()
                .map(|(k, v)| ((*k).into(), v.clone()))
                .collect(),
            last_changed: 0.0,
            last_updated: 0.0,
        }
    }

    fn unit(u: &str) -> (&'static str, AttrValue) {
        ("unit_of_measurement", AttrValue::Str(u.into()))
    }

    #[test]
    fn state_words() {
        for w in [
            "Running",
            "spin",
            "Drying",
            "Rinse",
            "Program running",
            "Heating",
            "on",
            "BSH.Common.EnumType.OperationState.Run",
            "in_use",
        ] {
            assert!(state_runs(w), "{w}");
        }
        for w in [
            "Off",
            "idle",
            "Finished",
            "Ready",
            "standby",
            "Paused",
            "",
            "unavailable",
            "inactive",
            "BSH.Common.EnumType.OperationState.Inactive",
            "BSH.Common.EnumType.OperationState.Ready",
            "programmed",
            "stand-by",
        ] {
            assert!(!state_runs(w), "{w}");
        }
    }

    #[test]
    fn power_threshold_wins_when_a_power_sensor_is_bound() {
        let b = ApplianceBinding {
            power: Some(Entity("sensor.washer_power".into())),
            threshold_w: Some(8.0),
            remaining: None,
        };
        assert!(running(Some(&st("off", &[])), Some(120.0), &b));
        assert!(
            !running(Some(&st("Running", &[])), Some(3.0), &b),
            "below the threshold"
        );
        assert!(!running(None, None, &b));
        // a plug's power as the entity itself, default threshold 5 W
        let plain = ApplianceBinding::default();
        assert!(running(Some(&st("1800", &[unit("W")])), None, &plain));
        assert!(!running(Some(&st("2", &[unit("W")])), None, &plain));
    }

    #[test]
    fn remaining_from_minutes_hours_durations_and_end_times() {
        assert_eq!(remaining_minutes(&st("42", &[unit("min")]), 0), Some(42.0));
        assert_eq!(remaining_minutes(&st("1.5", &[unit("h")]), 0), Some(90.0));
        assert_eq!(remaining_minutes(&st("1:05:00", &[]), 0), Some(65.0));
        let now = (parse_iso_s("2026-12-12T14:00:00+00:00").unwrap() * 1000) as u64;
        assert_eq!(
            remaining_minutes(&st("2026-12-12T14:42:00+00:00", &[]), now),
            Some(42.0)
        );
        assert_eq!(
            remaining_minutes(&st("2026-12-12T15:42:00+01:00", &[]), now),
            Some(42.0),
            "offsets"
        );
        assert_eq!(
            remaining_minutes(&st("2026-12-12T13:00:00Z", &[]), now),
            Some(0.0)
        );
        assert_eq!(remaining_minutes(&st("unknown", &[]), now), None);
    }

    #[test]
    fn iso_parsing() {
        assert_eq!(parse_iso_s("1970-01-01T00:00:00+00:00"), Some(0));
        assert_eq!(parse_iso_s("2024-02-29T00:00:00Z"), Some(1_709_164_800));
        assert_eq!(
            parse_iso_s("2026-11-29T12:00:00.123456+00:00"),
            Some(1_795_953_600)
        );
        assert_eq!(parse_iso_s("garbage"), None);
    }

    /// An appliance object resolves to the appliance kind whatever drives it (a plug's
    /// switch would otherwise toggle the washer off mid-cycle), and glows while it runs.
    #[test]
    fn appliance_objects_resolve_to_the_appliance_kind() {
        use crate::DeviceRegistry;
        use floorlight_house::{ApplianceKind, ObjectKind};
        let reg = DeviceRegistry::builtin();
        let washer = ObjectKind::Appliance(ApplianceKind::Washer);
        let kind = reg.resolve(None, "switch", &st("on", &[]), &washer);
        assert_eq!(kind.id(), "appliance");
        assert!(kind.tap_opens_panel());
        assert!(kind.visual(&st("Running", &[])).emissive[3] > 0.0);
        assert_eq!(kind.visual(&st("Finished", &[])).emissive[3], 0.0);
        // a plain box on a switch is still a switch
        assert_eq!(
            reg.resolve(None, "switch", &st("on", &[]), &ObjectKind::Box)
                .id(),
            "switch"
        );
    }

    #[test]
    fn badge_text_and_view_model() {
        assert_eq!(remaining_text(41.2), "0:42");
        assert_eq!(remaining_text(65.0), "1:05");
        let mut rep = Replica::new();
        let r = |id: &str| EntityRef::new(SourceId(0), id);
        rep.apply(
            &ServerMsg::Snapshot {
                entities: vec![
                    (r("sensor.washer_status"), st("Running", &[])),
                    (r("sensor.washer_left"), st("17", &[unit("min")])),
                ],
            },
            0,
        );
        let b = ApplianceBinding {
            power: None,
            threshold_w: None,
            remaining: Some(Entity("sensor.washer_left".into())),
        };
        let vm = ApplianceVm::read(&rep, Some(&r("sensor.washer_status")), &b, 0);
        assert!(vm.running);
        assert_eq!(vm.badge().as_deref(), Some("0:17"));
        let idle = ApplianceVm::read(&rep, Some(&r("sensor.unknown")), &b, 0);
        assert_eq!(
            idle,
            ApplianceVm {
                running: false,
                remaining_min: None
            }
        );
    }
}
