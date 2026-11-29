//! The core host's history (P4.4.2): the store, the HA entity source and the recorder
//! backfill, on the I/O thread. Clients ask for series with `GetHistory`.

use floorlight_core::history::{HistoryStore, MAX_SERIES};
use floorlight_house::House;
use floorlight_protocol::{EntityDiff, EntityRef, SeriesHistory};
use floorlight_sources::backfill::{Backfill, BatchResult};
use floorlight_sources::{HaEntitySource, Sample, feed};

/// The series the core host keeps: `first` (the dashboard tiles, P4.4.3), then every room
/// climate value and every station value of the house. Deduplicated, at most
/// [`MAX_SERIES`].
pub fn series_for(house: &House, first: &[EntityRef]) -> Vec<EntityRef> {
    let mut out: Vec<EntityRef> = Vec::new();
    let mut add = |e: EntityRef| {
        if out.len() < MAX_SERIES && !out.contains(&e) {
            out.push(e);
        }
    };
    first.iter().cloned().for_each(&mut add);
    for f in &house.floors {
        for r in &f.rooms {
            if let Some(c) = &r.climate {
                c.entities()
                    .map(floorlight_house::Entity::to_ref)
                    .for_each(&mut add);
            }
        }
        for o in &f.objects {
            // sensor objects show a 24 h chart in their panel (phase 6 plan, Task 5.F.2)
            if let floorlight_house::ObjectKind::Sensor(
                floorlight_house::SensorKind::Climate | floorlight_house::SensorKind::Generic,
            ) = &o.kind
                && let Some(e) = &o.entity
            {
                let e = e.to_ref();
                if e.domain() == "sensor" {
                    add(e);
                }
            }
            if let Some(b) = &o.station {
                b.shown
                    .iter()
                    .map(floorlight_house::Entity::to_ref)
                    .filter(|e| e.domain() == "sensor")
                    .for_each(&mut add);
            }
        }
    }
    out
}

pub struct HistoryHost {
    store: HistoryStore,
    source: HaEntitySource,
    backfill: Backfill,
    bound: Vec<EntityRef>,
    scratch: Vec<Sample>,
    /// An HA session delivered its snapshot (its backfill ran or runs).
    session: bool,
}

impl Default for HistoryHost {
    fn default() -> Self {
        Self::new()
    }
}

impl HistoryHost {
    pub fn new() -> Self {
        Self {
            store: HistoryStore::new(),
            source: HaEntitySource::new(floorlight_protocol::SourceId(0)),
            backfill: Backfill::new(),
            bound: Vec::new(),
            scratch: Vec::new(),
            session: false,
        }
    }

    /// Keeps exactly `series` (a new house or new tiles). History of series that stay is
    /// kept; new ones are backfilled at once if an HA session is up (review M4), else with
    /// the session's backfill.
    pub fn bind(&mut self, series: Vec<EntityRef>, now_ms: u64, now_unix_s: i64) {
        if series == self.bound {
            return;
        }
        let added: Vec<EntityRef> = series
            .iter()
            .filter(|e| !self.bound.contains(e))
            .cloned()
            .collect();
        self.source.retain(&mut self.store, &series);
        let refused = self.source.bind(&mut self.store, &series);
        if refused > 0 {
            tracing::warn!(refused, "the history is full; some series are not kept");
        }
        self.bound = series;
        if self.session && !added.is_empty() {
            self.backfill.extend(&added, now_ms, now_unix_s);
        }
    }

    /// The bound series.
    pub fn bound(&self) -> &[EntityRef] {
        &self.bound
    }

    /// What the HA client produced: live values, and on a new session the backfill.
    pub fn on_ha(
        &mut self,
        diffs: &[EntityDiff],
        snapshot_complete: bool,
        now_ms: u64,
        now_unix_s: i64,
    ) {
        self.store.set_now(now_unix_s as f64);
        self.source.on_diffs(diffs);
        feed(&mut self.source, &mut self.store, now_ms, &mut self.scratch);
        if snapshot_complete {
            self.session = true;
            self.backfill.start(&self.bound, now_ms, now_unix_s);
        }
    }

    /// The next recorder request to send, if one may go now.
    pub fn next_request(&mut self, now_ms: u64) -> Option<(u32, Vec<EntityRef>, i64, i64)> {
        self.backfill.next_request(now_ms)
    }

    pub fn on_result(&mut self, req: u32, r: BatchResult) {
        self.backfill.on_result(req, r, &mut self.store);
    }

    /// The history of `entities` that the host keeps (others are left out).
    pub fn answer(&self, entities: &[EntityRef]) -> Vec<SeriesHistory> {
        entities
            .iter()
            .filter_map(|e| self.store.series(e))
            .map(|s| self.store.export(s))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use floorlight_protocol::SourceId;

    fn e(id: &str) -> EntityRef {
        EntityRef::new(SourceId(0), id)
    }

    fn filled(h: &HistoryHost, id: &str) -> usize {
        h.answer(&[e(id)])
            .first()
            .map_or(0, |s| s.buckets.iter().filter(|b| !b[1].is_nan()).count())
    }

    /// Phase 6 plan, Task 5.F.2: sensor objects get a history series, contacts do not.
    #[test]
    fn series_for_includes_sensor_objects() {
        let src = include_str!("../../../examples/houses/minimal.ron").replace(
            "                Object(id: \"sofa\"",
            "                Object(id: \"t1\", kind: Sensor(Climate), pos: (1.0, 1.0, 1.0), yaw: 0.0, size: (0.1, 0.1, 0.1), entity: Some(Entity(\"sensor.x\"))),\n                Object(id: \"c1\", kind: Sensor(Contact), pos: (1.0, 1.0, 1.0), yaw: 0.0, size: (0.1, 0.1, 0.1), entity: Some(Entity(\"binary_sensor.door\"))),\n                Object(id: \"sofa\"",
        );
        let house = floorlight_house::from_ron_str(&src).unwrap();
        let s = series_for(&house, &[]);
        assert!(s.contains(&e("sensor.x")), "{s:?}");
        assert!(!s.contains(&e("binary_sensor.door")), "{s:?}");
    }

    /// Review C1: a quiet sensor first in the snapshot must not freeze the others.
    #[test]
    fn quiet_snapshot_entity_does_not_freeze_live_series() {
        use floorlight_protocol::{EntityDiff, EntityState};
        let now: i64 = 1_795_953_600;
        let add = |id: &str, t: f64| EntityDiff::Add {
            id: e(id),
            state: EntityState {
                state: "5".into(),
                attributes: vec![],
                last_changed: t,
                last_updated: t,
            },
        };
        let mut h = HistoryHost::new();
        h.bind(vec![e("sensor.quiet"), e("sensor.cpu")], 0, now);
        h.on_ha(
            &[
                add("sensor.quiet", now as f64 - 5.0 * 3600.0),
                add("sensor.cpu", now as f64),
            ],
            false,
            0,
            now,
        );
        for m in 1..=30i64 {
            let t = now + m * 60;
            h.on_ha(&[add("sensor.cpu", t as f64)], false, 0, t);
        }
        let s = &h.answer(&[e("sensor.cpu")])[0];
        assert_eq!(s.end_minute, ((now + 1800) / 60) as u32);
        assert_eq!(filled(&h, "sensor.cpu"), 31);
    }

    /// Review M4: a series bound after the session's backfill (a new dashboard tile) is
    /// backfilled too; before the first snapshot nothing is requested.
    #[test]
    fn series_bound_later_are_backfilled() {
        let mut h = HistoryHost::new();
        h.bind(vec![e("sensor.a")], 0, 1_000_000);
        assert!(h.next_request(0).is_none(), "no session yet");
        h.on_ha(&[], true, 0, 1_000_000);
        let (req, ids, _, _) = h.next_request(0).expect("the session's backfill");
        assert_eq!(ids, vec![e("sensor.a")]);
        h.on_result(req, Ok(Vec::new()));
        assert!(h.next_request(10).is_none(), "done");
        h.bind(vec![e("sensor.a"), e("sensor.new")], 20, 1_000_100);
        let (_, ids, _, end) = h.next_request(20).expect("the new tile");
        assert_eq!(ids, vec![e("sensor.new")]);
        assert_eq!(end, 1_000_100);
    }

    #[test]
    fn rebind_keeps_the_history_of_series_that_stay() {
        let mut h = HistoryHost::new();
        h.bind(vec![e("sensor.a"), e("sensor.b")], 0, 1_000_000);
        h.on_result(0, Ok(Vec::new())); // no request in flight: ignored
        h.backfill.start(&h.bound, 0, 1_000_000);
        let (req, _, _, _) = h.next_request(0).expect("a batch");
        h.on_result(
            req,
            Ok(vec![
                (e("sensor.a"), vec![(999_000.0, 1.0)]),
                (e("sensor.b"), vec![(999_000.0, 2.0)]),
            ]),
        );
        assert_eq!((filled(&h, "sensor.a"), filled(&h, "sensor.b")), (1, 1));
        h.bind(vec![e("sensor.a"), e("sensor.c")], 0, 1_000_000);
        assert_eq!(filled(&h, "sensor.a"), 1, "kept");
        assert!(h.answer(&[e("sensor.b")]).is_empty(), "dropped");
        assert_eq!(h.answer(&[e("sensor.c")]).len(), 1, "new, empty");
        assert_eq!(filled(&h, "sensor.c"), 0);
    }
}
