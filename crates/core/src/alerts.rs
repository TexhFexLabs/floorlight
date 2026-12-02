//! Alerts (P8.5.1, ADR 0043): floorlight's own rules over the entity cache, computed on
//! the core host and sent to every client as one list.
//!
//! | Rule | Fires when | Severity |
//! |---|---|---|
//! | Open | a watched door/window contact is on, or a garage/gate/door cover is open, for `open_min` | Notice |
//! | Threshold | a dashboard tile's value reaches its `warn` / `crit` | Warning / Critical |
//! | Unavailable | a watched entity is `unavailable` for `unavailable_min` | Notice |
//! | Battery | a watched battery sensor or `battery_level` is below `battery_pct` | Notice |
//!
//! Evaluated on entity changes and on a timer (the "for longer than" rules), never per
//! frame. [`Alerts::evaluate`] says whether the list changed, so the host sends it only
//! then.

use std::collections::HashMap;

use floorlight_protocol::{
    Alert, AlertRule, AlertSeverity, AttrValue, EntityRef, EntityState, attr,
};

use crate::cache::EntityCache;

/// How often the host re-evaluates without an entity change (D18).
pub const ALERT_TICK_MS: u64 = 30_000;

/// The thresholds (`hub.toml` `[alerts]`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlertConfig {
    /// Minutes a door, window or garage may stay open.
    pub open_min: u32,
    /// Minutes a bound entity may stay unavailable.
    pub unavailable_min: u32,
    /// Battery percentage below which a battery alerts.
    pub battery_pct: f32,
}

impl Default for AlertConfig {
    fn default() -> Self {
        Self {
            open_min: 10,
            unavailable_min: 2,
            battery_pct: 15.0,
        }
    }
}

/// An entity bound in the house.
#[derive(Clone, Debug, PartialEq)]
pub struct AlertWatch {
    pub entity: EntityRef,
    /// The house object it belongs to (`None` for an opening's contact).
    pub object: Option<Box<str>>,
    /// Bound as the contact of a door or window: open counts whatever its device class.
    pub opening: bool,
}

/// A dashboard tile with thresholds.
#[derive(Clone, Debug, PartialEq)]
pub struct AlertTile {
    pub entity: EntityRef,
    pub server: Box<str>,
    pub warn: Option<f32>,
    pub crit: Option<f32>,
    /// One service of a `Services` tile: critical while it is down.
    pub service: bool,
}

/// What the rules look at; the host rebuilds it when the house or the dashboards change.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AlertBindings {
    pub watched: Vec<AlertWatch>,
    pub tiles: Vec<AlertTile>,
}

/// The current alerts and what the threshold rule remembers.
#[derive(Debug)]
pub struct Alerts {
    cfg: AlertConfig,
    list: Vec<Alert>,
    /// When each tile entity first reached its current severity (Unix ms).
    /// Per tile (server, entity): the severity it reached and since when (review I1).
    crossed: HashMap<(Box<str>, EntityRef), (AlertSeverity, u64)>,
}

/// `binary_sensor` device classes that are openings.
const OPENING_CLASSES: [&str; 4] = ["door", "window", "opening", "garage_door"];
/// `cover` device classes whose "open" matters.
const OPEN_COVERS: [&str; 3] = ["garage", "gate", "door"];

fn device_class(s: &EntityState) -> Option<&str> {
    match attr(&s.attributes, "device_class") {
        Some(AttrValue::Str(c)) => Some(c),
        _ => None,
    }
}

/// Classifies a service entity's state: `Some(true)` = up, `Some(false)` = down, `None` =
/// unavailable or unknown (shared with the dashboard's `Services` tile).
pub fn service_up(state: &str) -> Option<bool> {
    match state.trim().to_ascii_lowercase().as_str() {
        "on" | "running" | "up" | "ok" | "connected" | "active" | "healthy" | "true" | "1" => {
            Some(true)
        }
        "off" | "stopped" | "exited" | "dead" | "down" | "failed" | "error" | "disconnected"
        | "false" | "0" => Some(false),
        _ => None,
    }
}

fn number(s: &EntityState) -> Option<f32> {
    let v: f32 = s.state.trim().parse().ok()?;
    v.is_finite().then_some(v)
}

fn since_ms(s: &EntityState) -> u64 {
    if s.last_changed.is_finite() && s.last_changed > 0.0 {
        (s.last_changed * 1000.0) as u64
    } else {
        0
    }
}

fn severity_word(s: AlertSeverity) -> &'static str {
    match s {
        AlertSeverity::Notice => "notice",
        AlertSeverity::Warning => "warning",
        AlertSeverity::Critical => "critical",
    }
}

fn key(rule: &str, e: &EntityRef, tail: impl std::fmt::Display) -> Box<str> {
    format!("{rule}:{}:{}:{tail}", e.source.0, e.id.as_str()).into()
}

/// How far below a threshold an active alert stays on (review I2): 2 % of it, at least 0.1.
fn deadband(threshold: f32) -> f32 {
    (threshold.abs() * 0.02).max(0.1)
}

/// The severity of a tile's value; an alert that was on stays on until the value falls
/// below its threshold by [`deadband`] (review I2).
fn threshold_severity(t: &AlertTile, v: f32, prev: Option<AlertSeverity>) -> Option<AlertSeverity> {
    let above = |th: Option<f32>, held: bool| {
        th.is_some_and(|th| v >= if held { th - deadband(th) } else { th })
    };
    if above(t.crit, prev == Some(AlertSeverity::Critical)) {
        Some(AlertSeverity::Critical)
    } else if above(t.warn, prev.is_some()) {
        Some(AlertSeverity::Warning)
    } else {
        None
    }
}

/// The lists are the same for the clients: equal but for values that moved by less than 1
/// (an active alert does not re-send for 85 → 85.4 %; review I1).
fn same_alerts(a: &[Alert], b: &[Alert]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            let value = match (x.value, y.value) {
                (Some(p), Some(q)) => (p - q).abs() < 1.0,
                (p, q) => p == q,
            };
            value
                && x.key == y.key
                && x.severity == y.severity
                && x.rule == y.rule
                && x.entity == y.entity
                && x.object == y.object
                && x.server == y.server
                && x.since_ms == y.since_ms
        })
}

impl Alerts {
    pub fn new(cfg: AlertConfig) -> Self {
        Self {
            cfg,
            list: Vec::new(),
            crossed: HashMap::new(),
        }
    }

    pub fn config(&self) -> AlertConfig {
        self.cfg
    }

    pub fn set_config(&mut self, cfg: AlertConfig) {
        self.cfg = cfg;
    }

    /// The current alerts, most severe first, then the oldest first.
    pub fn list(&self) -> &[Alert] {
        &self.list
    }

    /// Recomputes the list at `unix_ms`; `true` when it changed.
    pub fn evaluate(&mut self, cache: &EntityCache, b: &AlertBindings, unix_ms: u64) -> bool {
        let view = |e: &EntityRef| cache.key_of(e).and_then(|k| cache.get(k));
        let mut next = Vec::new();
        let open_ms = u64::from(self.cfg.open_min) * 60_000;
        let unavailable_ms = u64::from(self.cfg.unavailable_min) * 60_000;
        for w in &b.watched {
            let Some(s) = view(&w.entity) else { continue };
            let since = since_ms(s);
            let lasted = unix_ms.saturating_sub(since);
            let alert = |rule, k: Box<str>, value| Alert {
                key: k,
                severity: AlertSeverity::Notice,
                rule,
                entity: w.entity.clone(),
                object: w.object.clone(),
                server: None,
                since_ms: since,
                value,
            };
            if &*s.state == "unavailable" {
                if lasted >= unavailable_ms {
                    next.push(alert(
                        AlertRule::Unavailable,
                        key("unavailable", &w.entity, since),
                        None,
                    ));
                }
                continue;
            }
            let open = match w.entity.domain() {
                "binary_sensor" => {
                    &*s.state == "on"
                        && (w.opening
                            || device_class(s).is_some_and(|c| OPENING_CLASSES.contains(&c)))
                }
                "cover" => {
                    matches!(&*s.state, "open" | "opening")
                        && (w.opening || device_class(s).is_some_and(|c| OPEN_COVERS.contains(&c)))
                }
                _ => false,
            };
            if open && lasted >= open_ms {
                next.push(alert(AlertRule::Open, key("open", &w.entity, since), None));
            }
            let battery = if device_class(s) == Some("battery") {
                number(s)
            } else {
                match attr(&s.attributes, "battery_level") {
                    Some(AttrValue::Num(v)) if v.is_finite() => Some(*v as f32),
                    _ => None,
                }
            };
            // a low battery clears only one percent above the limit (review I2)
            let k = key("battery", &w.entity, "low");
            let limit = if self.list.iter().any(|a| a.key == k) {
                self.cfg.battery_pct + 1.0
            } else {
                self.cfg.battery_pct
            };
            if let Some(v) = battery.filter(|v| *v < limit) {
                next.push(alert(AlertRule::Battery, k, Some(v)));
            }
        }
        let mut crossed = HashMap::with_capacity(b.tiles.len());
        for t in &b.tiles {
            let tile = (t.server.clone(), t.entity.clone());
            let prev = self.crossed.get(&tile).copied();
            let v = view(&t.entity).and_then(number);
            let down =
                t.service && view(&t.entity).is_some_and(|s| service_up(&s.state) == Some(false));
            let sev = if t.service {
                down.then_some(AlertSeverity::Critical)
            } else {
                v.and_then(|v| threshold_severity(t, v, prev.map(|(s, _)| s)))
            };
            let Some(sev) = sev else { continue };
            let since = match prev {
                Some((s, at)) if s == sev => at,
                _ => unix_ms,
            };
            crossed.insert(tile, (sev, since));
            next.push(Alert {
                key: key("threshold", &t.entity, severity_word(sev)),
                severity: sev,
                rule: AlertRule::Threshold,
                entity: t.entity.clone(),
                object: None,
                server: Some(t.server.clone()),
                since_ms: since,
                value: v,
            });
        }
        // tiles that are gone or back in range are forgotten (review I1)
        self.crossed = crossed;
        next.sort_by(|a, b| {
            b.severity
                .cmp(&a.severity)
                .then(a.since_ms.cmp(&b.since_ms))
                .then_with(|| a.key.cmp(&b.key))
        });
        next.dedup_by(|a, b| a.key == b.key);
        if same_alerts(&next, &self.list) {
            return false;
        }
        self.list = next;
        true
    }
}
