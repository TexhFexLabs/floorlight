//! A data source of your own (docs/dev/extending.md): samples a value every 5 s into the
//! history store. Build: `cargo build -p floorlight-sources --example custom_source`.

use floorlight_core::history::{HistoryStore, SeriesId};
use floorlight_protocol::{EntityRef, SourceId};
use floorlight_sources::{DataSource, Sample, feed};

/// A counter that pretends to be a sensor.
struct Counter {
    series: Vec<(SeriesId, EntityRef)>,
    next_ms: u64,
    value: f32,
}

impl DataSource for Counter {
    fn source(&self) -> SourceId {
        SourceId(7)
    }
    fn series(&self) -> &[(SeriesId, EntityRef)] {
        &self.series
    }
    /// Appends due samples; returns when to call again (ms on the caller's clock).
    fn poll_or_push(&mut self, now_ms: u64, out: &mut Vec<Sample>) -> Option<u64> {
        if now_ms >= self.next_ms {
            self.value += 1.0;
            out.push(Sample {
                series: self.series[0].0,
                t_s: now_ms as f64 / 1000.0,
                value: self.value,
            });
            self.next_ms = now_ms + 5_000;
        }
        Some(self.next_ms)
    }
}

fn main() {
    let mut store = HistoryStore::new();
    let id = EntityRef::new(SourceId(7), "counter.demo");
    let series = store.bind(&id).expect("a free series");
    let mut src = Counter {
        series: vec![(series, id)],
        next_ms: 0,
        value: 0.0,
    };
    let mut scratch = Vec::new();
    let next = feed(&mut src, &mut store, 0, &mut scratch);
    println!("next poll at {next:?} ms");
}
