//! A minimal poll [`DataSource`]: a fake counter that produces one sample every 10 s.
//! A real poll source (Prometheus, Glances) keeps its I/O outside this crate: the host
//! fetches, the source parses and turns the result into samples. See `docs/dev/extending.md`.

use floorlight_core::history::{HistoryStore, SeriesId};
use floorlight_protocol::{EntityRef, SourceId};
use floorlight_sources::{DataSource, Sample, feed};

const PERIOD_MS: u64 = 10_000;

struct Counter {
    series: Vec<(SeriesId, EntityRef)>,
    next_due_ms: u64,
    value: f32,
}

impl DataSource for Counter {
    fn source(&self) -> SourceId {
        SourceId(7)
    }

    fn series(&self) -> &[(SeriesId, EntityRef)] {
        &self.series
    }

    fn poll_or_push(&mut self, now_ms: u64, out: &mut Vec<Sample>) -> Option<u64> {
        if now_ms >= self.next_due_ms {
            self.value += 1.0;
            for (series, _) in &self.series {
                out.push(Sample {
                    series: *series,
                    t_s: now_ms as f64 / 1000.0,
                    value: self.value,
                });
            }
            self.next_due_ms = now_ms + PERIOD_MS;
        }
        Some(self.next_due_ms)
    }
}

fn main() {
    let mut store = HistoryStore::new();
    let id = EntityRef::new(SourceId(7), "counter.demo");
    let series = store.bind(&id).expect("room for one series");
    let mut source = Counter {
        series: vec![(series, id)],
        next_due_ms: 0,
        value: 0.0,
    };
    let mut scratch = Vec::new();
    let next = feed(&mut source, &mut store, 1_000, &mut scratch);
    assert_eq!(next, Some(11_000));
    assert_eq!(scratch.len(), 1);
    println!(
        "recorded {} sample, next poll at {:?} ms",
        scratch.len(),
        next
    );
}
