//! The HA entity source pushes numeric changes into the history (P4.4.1).

use floorlight_core::history::HistoryStore;
use floorlight_protocol::{EntityDiff, EntityRef, EntityState, SourceId};
use floorlight_sources::{DataSource, HaEntitySource, Sample, feed};

fn r(id: &str) -> EntityRef {
    EntityRef::new(SourceId(0), id)
}

fn change(id: &str, s: &str, t: f64) -> EntityDiff {
    EntityDiff::Change {
        id: r(id),
        state: Some(s.into()),
        set_attrs: vec![],
        remove_attrs: vec![],
        last_changed: Some(t),
        last_updated: Some(t),
    }
}

#[test]
fn ha_source_pushes_numeric_changes_only() {
    let mut store = HistoryStore::new();
    let mut src = HaEntitySource::new(SourceId(0));
    assert_eq!(src.bind(&mut store, &[r("sensor.t"), r("light.a")]), 0);
    src.on_diffs(&[
        change("light.a", "on", 100.0),
        change("light.a", "off", 101.0),
        change("sensor.t", "21.5", 102.0),
        change("sensor.t", "unavailable", 103.0),
        change("sensor.unbound", "5", 104.0),
    ]);
    let mut out = Vec::new();
    assert_eq!(src.poll_or_push(0, &mut out), None, "a push source");
    let t = store.series(&r("sensor.t")).unwrap();
    assert_eq!(
        out,
        vec![Sample {
            series: t,
            t_s: 102.0,
            value: 21.5
        }]
    );
    assert_eq!(src.series().len(), 2);
}

#[test]
fn snapshot_and_feed_reach_the_store() {
    let mut store = HistoryStore::new();
    let mut src = HaEntitySource::new(SourceId(0));
    src.bind(&mut store, &[r("sensor.t")]);
    src.on_snapshot(&[(
        r("sensor.t"),
        EntityState {
            state: "19".into(),
            attributes: vec![],
            last_changed: 600.0,
            last_updated: 600.0,
        },
    )]);
    let mut scratch = Vec::new();
    feed(&mut src, &mut store, 0, &mut scratch);
    let s = store.series(&r("sensor.t")).unwrap();
    assert_eq!(store.buckets(s).1.last().unwrap().avg, 19.0);
}

#[test]
fn refused_series_are_counted() {
    let mut store = HistoryStore::new();
    let mut src = HaEntitySource::new(SourceId(0));
    let ids: Vec<EntityRef> = (0..300).map(|i| r(&format!("sensor.s{i}"))).collect();
    assert_eq!(
        src.bind(&mut store, &ids),
        300 - floorlight_core::history::MAX_SERIES
    );
}

#[test]
fn nothing_touches_the_disk() {
    assert!(!include_str!("../src/lib.rs").contains("std::fs"));
}
