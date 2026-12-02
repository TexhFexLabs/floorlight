//! The 24 h history buffers (P4.4.1, ADR 0038).

use floorlight_core::history::*;
use floorlight_protocol::{EntityRef, SourceId};

fn r(id: &str) -> EntityRef {
    EntityRef::new(SourceId(0), id)
}

const T0: f64 = 1_795_953_600.0; // 2026-11-29 12:00 UTC, a minute boundary

fn newest(store: &HistoryStore, s: SeriesId) -> Bucket {
    store.buckets(s).1.last().unwrap()
}

#[test]
fn buckets_hold_min_avg_max() {
    let mut h = HistoryStore::new();
    let s = h.bind(&r("sensor.a")).unwrap();
    for (i, v) in [1.0, 3.0, 2.0].into_iter().enumerate() {
        h.record(s, T0 + i as f64 * 10.0, v);
    }
    let b = newest(&h, s);
    assert_eq!((b.min, b.avg, b.max), (1.0, 2.0, 3.0));
    assert_eq!(h.buckets(s).0, (T0 / 60.0) as u32);
    assert_eq!(h.bind(&r("sensor.a")), Ok(s), "idempotent");
}

#[test]
fn ring_wraps_after_24h() {
    let mut h = HistoryStore::new();
    let s = h.bind(&r("sensor.a")).unwrap();
    for m in 0..1_441u32 {
        h.record(s, T0 + f64::from(m) * 60.0, m as f32);
    }
    let (end, it) = h.buckets(s);
    let all: Vec<Bucket> = it.collect();
    assert_eq!(all.len(), MINUTES);
    assert_eq!(end, (T0 / 60.0) as u32 + 1_440);
    assert_eq!(all[0].avg, 1.0, "minute 0 dropped");
    assert_eq!(all[MINUTES - 1].avg, 1_440.0);
}

#[test]
fn old_future_and_nan_samples() {
    let mut h = HistoryStore::new();
    let s = h.bind(&r("sensor.a")).unwrap();
    h.set_now(T0);
    h.record(s, T0, 10.0);
    let rev = h.revision(s);
    // 25 h old: dropped
    h.record(s, T0 - 25.0 * 3600.0, 99.0);
    assert_eq!(h.revision(s), rev);
    // +1 h (clock skew): clamped to the wall clock's minute
    h.record(s, T0 + 3600.0, 20.0);
    let b = newest(&h, s);
    assert_eq!(h.buckets(s).0, (T0 / 60.0) as u32);
    assert_eq!((b.min, b.max), (10.0, 20.0));
    // NaN: skipped
    h.record(s, T0 + 30.0, f32::NAN);
    let b = newest(&h, s);
    assert!(b.avg.is_finite() && b.max == 20.0);
    // an empty bucket's avg is NaN
    h.record(s, T0 + 180.0, 1.0);
    let all: Vec<Bucket> = h.buckets(s).1.collect();
    assert!(all[MINUTES - 2].avg.is_nan(), "minute +2 has no sample");
    assert!(all[MINUTES - 2].is_empty());
}

#[test]
fn backfill_never_overwrites_live() {
    let mut h = HistoryStore::new();
    let s = h.bind(&r("sensor.a")).unwrap();
    h.record(s, T0, 5.0);
    h.backfill(s, &[(T0 - 120.0, 1.0), (T0 - 60.0, 2.0), (T0 + 5.0, 100.0)]);
    let all: Vec<Bucket> = h.buckets(s).1.collect();
    assert_eq!(all[MINUTES - 1].avg, 5.0, "live wins");
    assert_eq!(all[MINUTES - 2].avg, 2.0);
    assert_eq!(all[MINUTES - 3].avg, 1.0);
}

#[test]
fn the_257th_series_is_refused_and_unbind_frees_a_slot() {
    let mut h = HistoryStore::new();
    for i in 0..MAX_SERIES {
        h.bind(&r(&format!("sensor.s{i}"))).unwrap();
    }
    assert_eq!(h.bind(&r("sensor.one_more")), Err(HistoryError::Full));
    h.unbind(&r("sensor.s7"));
    assert!(h.series(&r("sensor.s7")).is_none());
    assert!(h.bind(&r("sensor.one_more")).is_ok());
}

#[test]
fn nothing_touches_the_disk() {
    let src = include_str!("../src/history.rs");
    assert!(!src.contains("std::fs"), "history is RAM only (ADR 0038)");
}

#[test]
fn export_import_roundtrip() {
    let mut h = HistoryStore::new();
    let s = h.bind(&r("sensor.a")).unwrap();
    h.record(s, T0, 1.0);
    h.record(s, T0 + 60.0, 3.0);
    let e = h.export(s);
    assert_eq!(e.buckets.len(), MINUTES);
    assert_eq!(e.end_minute, (T0 / 60.0) as u32 + 1);
    let mut m = HistoryStore::new();
    m.import(&e);
    let ms = m.series(&r("sensor.a")).unwrap();
    let got: Vec<Bucket> = m.buckets(ms).1.collect();
    let want: Vec<Bucket> = h.buckets(s).1.collect();
    assert_eq!(format!("{got:?}"), format!("{want:?}"));
    // live values continue on the mirror
    m.record(ms, T0 + 120.0, 7.0);
    assert_eq!(m.buckets(ms).1.last().unwrap().avg, 7.0);
}

/// The client mirror (P4.4.2): `History` imports, its own deltas record, `Welcome` clears.
#[test]
fn replica_mirror_follows_deltas() {
    use floorlight_core::Replica;
    use floorlight_protocol::{EntityDiff, Role, ServerMsg};
    let mut src = HistoryStore::new();
    let s = src.bind(&r("sensor.a")).unwrap();
    src.record(s, T0, 1.0);
    let mut rep = Replica::new();
    rep.apply(&ServerMsg::History(vec![src.export(s)]), 0);
    let ms = rep.history().series(&r("sensor.a")).expect("imported");
    rep.apply(
        &ServerMsg::EntityDelta(vec![EntityDiff::Change {
            id: r("sensor.a"),
            state: Some("9.5".into()),
            set_attrs: vec![],
            remove_attrs: vec![],
            last_changed: Some(T0 + 60.0),
            last_updated: Some(T0 + 60.0),
        }]),
        0,
    );
    assert_eq!(rep.history().buckets(ms).1.last().unwrap().avg, 9.5);
    rep.apply(
        &ServerMsg::Welcome {
            role: Role::Admin,
            house_rev: 0,
            device: None,
        },
        0,
    );
    assert!(
        rep.history().series(&r("sensor.a")).is_none(),
        "a new session asks again"
    );
}

// Review C1: the future clamp follows the caller's wall clock, never a sample.

#[test]
fn sparse_sensor_keeps_its_minutes() {
    let mut h = HistoryStore::new();
    let s = h.bind(&r("sensor.a")).unwrap();
    for i in 0..12 {
        let t = T0 + f64::from(i) * 300.0;
        h.set_now(t);
        h.record(s, t, i as f32);
    }
    let filled = h.buckets(s).1.filter(|b| !b.is_empty()).count();
    assert_eq!(filled, 12);
    assert_eq!(h.buckets(s).0, ((T0 + 11.0 * 300.0) / 60.0) as u32);
}

#[test]
fn snapshot_order_does_not_freeze() {
    let mut h = HistoryStore::new();
    let quiet = h.bind(&r("sensor.quiet")).unwrap();
    let cpu = h.bind(&r("sensor.cpu")).unwrap();
    h.set_now(T0);
    h.record(quiet, T0 - 5.0 * 3600.0, 1.0);
    h.record(cpu, T0, 2.0);
    assert_eq!(h.buckets(cpu).0, (T0 / 60.0) as u32);
    for m in 1..=30 {
        let t = T0 + f64::from(m) * 60.0;
        h.set_now(t);
        h.record(cpu, t, m as f32);
    }
    assert_eq!(h.buckets(cpu).0, ((T0 + 1800.0) / 60.0) as u32);
    assert_eq!(h.buckets(cpu).1.filter(|b| !b.is_empty()).count(), 31);
}

#[test]
fn gap_after_reconnect() {
    let mut h = HistoryStore::new();
    let s = h.bind(&r("sensor.a")).unwrap();
    h.set_now(T0);
    h.record(s, T0, 1.0);
    let t = T0 + 600.0;
    h.set_now(t);
    h.record(s, t, 2.0);
    h.record(s, t + 60.0, 3.0);
    assert_eq!(h.buckets(s).0, ((t + 60.0) / 60.0) as u32);
    assert_eq!(newest(&h, s).avg, 3.0);
}

#[test]
fn skew_is_clamped_to_now() {
    let mut h = HistoryStore::new();
    let s = h.bind(&r("sensor.a")).unwrap();
    h.set_now(T0);
    h.record(s, T0 + 3600.0, 5.0);
    assert_eq!(h.buckets(s).0, (T0 / 60.0) as u32);
    // within the slack: kept as is
    h.record(s, T0 + 90.0, 6.0);
    assert_eq!(h.buckets(s).0, ((T0 + 90.0) / 60.0) as u32);
}
