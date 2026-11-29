//! Backfill from the HA recorder (P4.4.2): on start and after every reconnect, the bound
//! series are asked for in batches of [`BATCH`], one batch in flight, each batch bounded by
//! [`BATCH_TIMEOUT_MS`] and the whole run by [`TOTAL_MS`]. A failed batch leaves its
//! buffers empty and is not retried in the same run. Sans-io: the caller sends the
//! requests and passes the times in.

use floorlight_core::history::HistoryStore;
use floorlight_protocol::EntityRef;

pub const BATCH: usize = 20;
pub const BATCH_TIMEOUT_MS: u64 = 30_000;
pub const TOTAL_MS: u64 = 120_000;
/// The period asked for.
pub const SPAN_S: i64 = 24 * 3600;

/// One run of batches.
#[derive(Default, Debug)]
pub struct Backfill {
    series: Vec<EntityRef>,
    next: usize,
    started_ms: u64,
    end_unix_s: i64,
    in_flight: Option<(u32, u64)>,
    next_req: u32,
    done: bool,
}

/// A history answer (as `floorlight_ha::HistoryResult`, without the dependency).
pub type BatchResult = Result<Vec<(EntityRef, Vec<(f64, f32)>)>, Box<str>>;

impl Backfill {
    pub fn new() -> Self {
        Self {
            done: true,
            ..Self::default()
        }
    }

    /// (Re)starts from the first batch: on start and on every reconnect.
    pub fn start(&mut self, series: &[EntityRef], now_ms: u64, now_unix_s: i64) {
        self.series = series.to_vec();
        self.next = 0;
        self.started_ms = now_ms;
        self.end_unix_s = now_unix_s;
        self.in_flight = None;
        self.done = series.is_empty();
    }

    /// Adds series bound after the run started (a new dashboard tile). A finished run
    /// starts again with only them.
    pub fn extend(&mut self, series: &[EntityRef], now_ms: u64, now_unix_s: i64) {
        if self.done {
            self.start(series, now_ms, now_unix_s);
            return;
        }
        for e in series {
            if !self.series.contains(e) {
                self.series.push(e.clone());
            }
        }
    }

    /// The next batch to request (request id, entities, start, end), if one may go now.
    pub fn next_request(&mut self, now_ms: u64) -> Option<(u32, Vec<EntityRef>, i64, i64)> {
        if self.done {
            return None;
        }
        if now_ms.saturating_sub(self.started_ms) >= TOTAL_MS {
            tracing::warn!(
                left = self.series.len() - self.next,
                "history backfill took too long; the rest stays empty"
            );
            self.finish();
            return None;
        }
        if let Some((_, at)) = self.in_flight {
            if now_ms.saturating_sub(at) < BATCH_TIMEOUT_MS {
                return None;
            }
            // timed out: skip it
            self.in_flight = None;
        }
        if self.next >= self.series.len() {
            self.finish();
            return None;
        }
        let end = (self.next + BATCH).min(self.series.len());
        let batch = self.series[self.next..end].to_vec();
        self.next = end;
        self.next_req = self.next_req.wrapping_add(1);
        self.in_flight = Some((self.next_req, now_ms));
        Some((
            self.next_req,
            batch,
            self.end_unix_s - SPAN_S,
            self.end_unix_s,
        ))
    }

    /// The answer to a batch. Stale answers (an earlier run) are ignored.
    pub fn on_result(&mut self, req: u32, r: BatchResult, store: &mut HistoryStore) {
        if self.in_flight.map(|(id, _)| id) != Some(req) {
            return;
        }
        self.in_flight = None;
        match r {
            Ok(rows) => {
                for (id, points) in rows {
                    if let Some(s) = store.series(&id) {
                        store.backfill(s, &points);
                    }
                }
            }
            Err(e) => tracing::warn!(error = %e, "a history batch failed; its series stay empty"),
        }
        if self.next >= self.series.len() {
            self.finish();
        }
    }

    fn finish(&mut self) {
        self.done = true;
        self.in_flight = None;
    }

    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Whether a batch waits for its answer.
    pub fn in_flight(&self) -> bool {
        self.in_flight.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use floorlight_protocol::SourceId;

    fn ids(n: usize) -> Vec<EntityRef> {
        (0..n)
            .map(|i| EntityRef::new(SourceId(0), &format!("sensor.s{i}")))
            .collect()
    }

    const NOW: i64 = 1_795_953_600;

    #[test]
    fn batches_of_twenty() {
        let mut b = Backfill::new();
        let mut store = HistoryStore::new();
        b.start(&ids(45), 0, NOW);
        let mut sizes = Vec::new();
        while let Some((req, batch, start, end)) = b.next_request(10) {
            assert_eq!((start, end), (NOW - SPAN_S, NOW));
            sizes.push(batch.len());
            b.on_result(req, Ok(vec![]), &mut store);
        }
        assert_eq!(sizes, [20, 20, 5]);
        assert!(b.is_done());
    }

    #[test]
    fn one_in_flight() {
        let mut b = Backfill::new();
        b.start(&ids(45), 0, NOW);
        assert!(b.next_request(0).is_some());
        assert!(b.next_request(1).is_none(), "waits for the answer");
        assert!(b.in_flight());
    }

    #[test]
    fn failure_leaves_empty_and_continues() {
        let mut b = Backfill::new();
        let mut store = HistoryStore::new();
        let all = ids(25);
        for id in &all {
            store.bind(id).unwrap();
        }
        b.start(&all, 0, NOW);
        let (r1, ..) = b.next_request(0).unwrap();
        b.on_result(r1, Err("boom".into()), &mut store);
        let (r2, batch, ..) = b.next_request(1).unwrap();
        assert_eq!(
            batch.len(),
            5,
            "the next batch, the failed one is not retried"
        );
        let t = (NOW - 3600) as f64;
        b.on_result(r2, Ok(vec![(batch[0].clone(), vec![(t, 4.0)])]), &mut store);
        let s0 = store.series(&all[0]).unwrap();
        assert!(store.buckets(s0).1.all(|x| x.is_empty()), "failed: empty");
        let s20 = store.series(&batch[0]).unwrap();
        assert!(store.buckets(s20).1.any(|x| x.avg == 4.0));
        assert!(b.is_done());
    }

    #[test]
    fn timed_out_batch_is_skipped() {
        let mut b = Backfill::new();
        b.start(&ids(45), 0, NOW);
        let (r1, ..) = b.next_request(0).unwrap();
        let (r2, ..) = b
            .next_request(BATCH_TIMEOUT_MS)
            .expect("the next batch after the timeout");
        assert_ne!(r1, r2);
    }

    #[test]
    fn total_deadline_drops_the_rest() {
        let mut b = Backfill::new();
        b.start(&ids(200), 0, NOW);
        let mut store = HistoryStore::new();
        let (r, ..) = b.next_request(0).unwrap();
        b.on_result(r, Ok(vec![]), &mut store);
        assert!(b.next_request(TOTAL_MS).is_none());
        assert!(b.is_done());
    }

    #[test]
    fn reconnect_restarts() {
        let mut b = Backfill::new();
        let mut store = HistoryStore::new();
        b.start(&ids(45), 0, NOW);
        let (r1, ..) = b.next_request(0).unwrap();
        b.on_result(r1, Ok(vec![]), &mut store);
        let (r2, ..) = b.next_request(1).unwrap();
        // the connection dropped and came back
        b.start(&ids(45), 5_000, NOW + 5);
        // the answer of the old run is ignored
        b.on_result(r2, Ok(vec![]), &mut store);
        let (_, batch, ..) = b.next_request(5_001).unwrap();
        assert_eq!(batch[0].id.as_str(), "sensor.s0", "from the first batch");
    }
}
