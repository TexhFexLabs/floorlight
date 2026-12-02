//! Alerts (P8.5.1, ADR 0043): the core's own rules over the entity cache.

use floorlight_core::EntityCache;
use floorlight_core::alerts::{AlertBindings, AlertConfig, AlertTile, AlertWatch, Alerts};
use floorlight_protocol::{
    AlertRule, AlertSeverity, AttrValue, EntityDiff, EntityRef, EntityState, SourceId,
};

const MIN: u64 = 60_000;
/// "Now" in Unix ms; entity times are Unix seconds.
const NOW: u64 = 1_800_000_000_000;

fn r(id: &str) -> EntityRef {
    EntityRef::new(SourceId(0), id)
}

fn put(cache: &mut EntityCache, id: &str, state: &str, attrs: &[(&str, AttrValue)], ago_ms: u64) {
    let mut attributes: Vec<(Box<str>, AttrValue)> = attrs
        .iter()
        .map(|(k, v)| ((*k).into(), v.clone()))
        .collect();
    attributes.sort_by(|a, b| a.0.cmp(&b.0));
    let t = (NOW - ago_ms) as f64 / 1000.0;
    cache.apply(&EntityDiff::Add {
        id: r(id),
        state: EntityState {
            state: state.into(),
            attributes,
            last_changed: t,
            last_updated: t,
        },
    });
}

fn class(c: &str) -> (&str, AttrValue) {
    ("device_class", AttrValue::Str(c.into()))
}

fn watch(id: &str, object: &str, opening: bool) -> AlertWatch {
    AlertWatch {
        entity: r(id),
        object: Some(object.into()),
        opening,
    }
}

fn door_bindings() -> AlertBindings {
    AlertBindings {
        watched: vec![watch("binary_sensor.front", "front_door", true)],
        tiles: Vec::new(),
    }
}

#[test]
fn door_open_longer_than_threshold_alerts() {
    let mut cache = EntityCache::new();
    let mut a = Alerts::new(AlertConfig::default());
    put(
        &mut cache,
        "binary_sensor.front",
        "on",
        &[class("door")],
        9 * MIN,
    );
    assert!(!a.evaluate(&cache, &door_bindings(), NOW));
    assert!(a.list().is_empty(), "9 min is under the 10 min default");
    assert!(a.evaluate(&cache, &door_bindings(), NOW + MIN));
    let al = &a.list()[0];
    assert_eq!(al.rule, AlertRule::Open);
    assert_eq!(al.severity, AlertSeverity::Notice);
    assert_eq!(al.object.as_deref(), Some("front_door"));
    assert_eq!(al.since_ms, NOW - 9 * MIN);
}

#[test]
fn door_closed_clears() {
    let mut cache = EntityCache::new();
    let mut a = Alerts::new(AlertConfig::default());
    put(
        &mut cache,
        "binary_sensor.front",
        "on",
        &[class("door")],
        20 * MIN,
    );
    assert!(a.evaluate(&cache, &door_bindings(), NOW));
    put(
        &mut cache,
        "binary_sensor.front",
        "off",
        &[class("door")],
        0,
    );
    assert!(a.evaluate(&cache, &door_bindings(), NOW));
    assert!(a.list().is_empty());
}

#[test]
fn threshold_warn_and_crit() {
    let mut cache = EntityCache::new();
    let mut a = Alerts::new(AlertConfig::default());
    let b = AlertBindings {
        watched: Vec::new(),
        tiles: vec![AlertTile {
            entity: r("sensor.cpu_temp"),
            server: "homelab".into(),
            warn: Some(70.0),
            crit: Some(85.0),
            service: false,
        }],
    };
    put(&mut cache, "sensor.cpu_temp", "60", &[], MIN);
    assert!(!a.evaluate(&cache, &b, NOW));
    put(&mut cache, "sensor.cpu_temp", "71", &[], 0);
    assert!(a.evaluate(&cache, &b, NOW));
    let warn = a.list()[0].clone();
    assert_eq!(warn.rule, AlertRule::Threshold);
    assert_eq!(warn.severity, AlertSeverity::Warning);
    assert_eq!(warn.server.as_deref(), Some("homelab"));
    assert_eq!(warn.value, Some(71.0));
    put(&mut cache, "sensor.cpu_temp", "90", &[], 0);
    assert!(a.evaluate(&cache, &b, NOW + MIN));
    let crit = &a.list()[0];
    assert_eq!(crit.severity, AlertSeverity::Critical);
    assert_ne!(crit.key, warn.key, "a higher severity is a new key");
}

#[test]
fn unavailable_after_2_min() {
    let mut cache = EntityCache::new();
    let mut a = Alerts::new(AlertConfig::default());
    let b = AlertBindings {
        watched: vec![watch("light.kitchen", "lamp1", false)],
        tiles: Vec::new(),
    };
    put(&mut cache, "light.kitchen", "unavailable", &[], MIN);
    assert!(!a.evaluate(&cache, &b, NOW));
    assert!(a.evaluate(&cache, &b, NOW + MIN));
    assert_eq!(a.list()[0].rule, AlertRule::Unavailable);
    assert_eq!(a.list()[0].object.as_deref(), Some("lamp1"));
}

#[test]
fn battery_below_15() {
    let mut cache = EntityCache::new();
    let mut a = Alerts::new(AlertConfig::default());
    let b = AlertBindings {
        watched: vec![
            watch("sensor.remote_battery", "remote", false),
            watch("lock.front", "lock", false),
        ],
        tiles: Vec::new(),
    };
    put(
        &mut cache,
        "sensor.remote_battery",
        "12",
        &[class("battery")],
        0,
    );
    put(
        &mut cache,
        "lock.front",
        "locked",
        &[("battery_level", AttrValue::Num(40.0))],
        0,
    );
    assert!(a.evaluate(&cache, &b, NOW));
    assert_eq!(a.list().len(), 1, "40 % is fine: {:?}", a.list());
    assert_eq!(a.list()[0].rule, AlertRule::Battery);
    assert_eq!(a.list()[0].value, Some(12.0));
    put(
        &mut cache,
        "lock.front",
        "locked",
        &[("battery_level", AttrValue::Num(9.0))],
        0,
    );
    assert!(a.evaluate(&cache, &b, NOW));
    assert_eq!(a.list().len(), 2);
}

#[test]
fn unchanged_list_sends_nothing() {
    let mut cache = EntityCache::new();
    let mut a = Alerts::new(AlertConfig::default());
    put(
        &mut cache,
        "binary_sensor.front",
        "on",
        &[class("door")],
        20 * MIN,
    );
    assert!(a.evaluate(&cache, &door_bindings(), NOW));
    assert!(!a.evaluate(&cache, &door_bindings(), NOW + MIN));
    assert!(!a.evaluate(&cache, &door_bindings(), NOW + 30 * MIN));
}

#[test]
fn garage_cover_open_alerts() {
    let mut cache = EntityCache::new();
    let mut a = Alerts::new(AlertConfig::default());
    let b = AlertBindings {
        watched: vec![watch("cover.garage", "garage", false)],
        tiles: Vec::new(),
    };
    put(
        &mut cache,
        "cover.garage",
        "open",
        &[class("garage")],
        15 * MIN,
    );
    assert!(a.evaluate(&cache, &b, NOW));
    assert_eq!(a.list()[0].rule, AlertRule::Open);
    // a window blind that is open is not an alert
    let mut cache = EntityCache::new();
    let mut a = Alerts::new(AlertConfig::default());
    let b = AlertBindings {
        watched: vec![watch("cover.blind", "blind", false)],
        tiles: Vec::new(),
    };
    put(
        &mut cache,
        "cover.blind",
        "open",
        &[class("blind")],
        15 * MIN,
    );
    assert!(!a.evaluate(&cache, &b, NOW));
}

#[test]
fn most_severe_first() {
    let mut cache = EntityCache::new();
    let mut a = Alerts::new(AlertConfig::default());
    let b = AlertBindings {
        watched: vec![watch("binary_sensor.front", "front_door", true)],
        tiles: vec![AlertTile {
            entity: r("sensor.cpu"),
            server: "homelab".into(),
            warn: Some(80.0),
            crit: Some(95.0),
            service: false,
        }],
    };
    put(
        &mut cache,
        "binary_sensor.front",
        "on",
        &[class("door")],
        20 * MIN,
    );
    put(&mut cache, "sensor.cpu", "97", &[], 0);
    assert!(a.evaluate(&cache, &b, NOW));
    let sev: Vec<_> = a.list().iter().map(|x| x.severity).collect();
    assert_eq!(sev, [AlertSeverity::Critical, AlertSeverity::Notice]);
}

/// A service of a `Services` tile that is down is critical, like the dashboard shows it.
#[test]
fn service_down_is_critical() {
    let mut cache = EntityCache::new();
    let mut a = Alerts::new(AlertConfig::default());
    let tile = |id: &str| AlertTile {
        entity: r(id),
        server: "homelab".into(),
        warn: None,
        crit: None,
        service: true,
    };
    let b = AlertBindings {
        watched: Vec::new(),
        tiles: vec![tile("binary_sensor.nginx"), tile("binary_sensor.db")],
    };
    put(&mut cache, "binary_sensor.nginx", "running", &[], 0);
    put(&mut cache, "binary_sensor.db", "unavailable", &[], 0);
    assert!(!a.evaluate(&cache, &b, NOW), "unknown is not down");
    put(&mut cache, "binary_sensor.db", "exited", &[], 0);
    assert!(a.evaluate(&cache, &b, NOW));
    assert_eq!(a.list().len(), 1);
    assert_eq!(a.list()[0].severity, AlertSeverity::Critical);
    assert_eq!(a.list()[0].entity, r("binary_sensor.db"));
}

fn tile(id: &str, server: &str, warn: f32) -> AlertTile {
    AlertTile {
        entity: r(id),
        server: server.into(),
        warn: Some(warn),
        crit: None,
        service: false,
    }
}

/// Review I1: two tiles on one entity with different thresholds keep their own "since";
/// the list does not change from one evaluation to the next.
#[test]
fn two_tiles_on_one_entity_keep_a_stable_list() {
    let mut cache = EntityCache::new();
    let mut a = Alerts::new(AlertConfig::default());
    put(&mut cache, "sensor.cpu", "80", &[], 0);
    let b = AlertBindings {
        watched: Vec::new(),
        tiles: vec![tile("sensor.cpu", "a", 70.0), tile("sensor.cpu", "b", 90.0)],
    };
    assert!(a.evaluate(&cache, &b, NOW));
    assert_eq!(a.list().len(), 1);
    for k in 1..5 {
        assert!(
            !a.evaluate(&cache, &b, NOW + k * 1_000),
            "evaluation {k} changed the list"
        );
    }
    assert_eq!(a.list()[0].since_ms, NOW);
}

/// Review I1: an active threshold alert does not re-send for every small value change.
#[test]
fn small_value_changes_of_an_active_alert_send_nothing() {
    let mut cache = EntityCache::new();
    let mut a = Alerts::new(AlertConfig::default());
    let b = AlertBindings {
        watched: Vec::new(),
        tiles: vec![tile("sensor.cpu", "a", 80.0)],
    };
    put(&mut cache, "sensor.cpu", "85", &[], 0);
    assert!(a.evaluate(&cache, &b, NOW));
    put(&mut cache, "sensor.cpu", "85.4", &[], 0);
    assert!(!a.evaluate(&cache, &b, NOW + 1_000));
    put(&mut cache, "sensor.cpu", "91", &[], 0);
    assert!(a.evaluate(&cache, &b, NOW + 2_000), "a real change is sent");
}

/// Review I2: a value hovering at the limit does not flap the alert.
#[test]
fn threshold_does_not_flap_at_boundary() {
    let mut cache = EntityCache::new();
    let mut a = Alerts::new(AlertConfig::default());
    let b = AlertBindings {
        watched: Vec::new(),
        tiles: vec![tile("sensor.cpu", "a", 80.0)],
    };
    put(&mut cache, "sensor.cpu", "80.3", &[], 0);
    a.evaluate(&cache, &b, NOW);
    assert_eq!(a.list().len(), 1);
    for (k, v) in ["79.8", "80.4", "79.9", "79.0"].iter().enumerate() {
        put(&mut cache, "sensor.cpu", v, &[], 0);
        a.evaluate(&cache, &b, NOW + (k as u64 + 1) * 1_000);
        assert_eq!(a.list().len(), 1, "{v} keeps the alert");
    }
    put(&mut cache, "sensor.cpu", "78", &[], 0);
    a.evaluate(&cache, &b, NOW + 10_000);
    assert!(a.list().is_empty(), "well below the limit clears");
}

/// Review I2: a battery hovering at the limit does not flap either.
#[test]
fn battery_does_not_flap_at_boundary() {
    let mut cache = EntityCache::new();
    let mut a = Alerts::new(AlertConfig::default());
    let b = AlertBindings {
        watched: vec![watch("sensor.lock_battery", "lock", false)],
        tiles: Vec::new(),
    };
    put(
        &mut cache,
        "sensor.lock_battery",
        "14",
        &[class("battery")],
        0,
    );
    a.evaluate(&cache, &b, NOW);
    assert_eq!(a.list().len(), 1);
    put(
        &mut cache,
        "sensor.lock_battery",
        "15",
        &[class("battery")],
        0,
    );
    a.evaluate(&cache, &b, NOW + 1_000);
    assert_eq!(a.list().len(), 1, "at the limit it stays");
    put(
        &mut cache,
        "sensor.lock_battery",
        "16",
        &[class("battery")],
        0,
    );
    a.evaluate(&cache, &b, NOW + 2_000);
    assert!(a.list().is_empty(), "one percent above clears");
}
