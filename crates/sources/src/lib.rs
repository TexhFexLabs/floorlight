//! Data sources feeding the history (phase 4, P4.4.1). Sans-io and wasm-clean.
//!
//! A [`DataSource`] produces [`Sample`]s for the series it bound in the
//! [`HistoryStore`]. Push sources (the HA entity source, fed by the existing connection)
//! hand over what arrived; poll sources (Prometheus, Glances; phase 7) fetch when due.
//!
//! The poll sources ([`prometheus`], [`glances`], [`uptime_kuma`]; phase 7) only parse
//! here: the host fetches over HTTP and hands the body over; the result is synthetic
//! entities under the source's own [`SourceId`] (decision D9).

pub mod backfill;
pub mod demo;
pub mod glances;
mod poll;
pub mod prometheus;
pub mod uptime_kuma;

pub use poll::{MAX_BODY_BYTES, SourceError, slug};

use std::collections::HashMap;

use floorlight_core::history::{HistoryStore, SeriesId};
use floorlight_protocol::{EntityDiff, EntityRef, EntityState, SourceId};

/// One value at one time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub series: SeriesId,
    /// Unix seconds (`last_updated`).
    pub t_s: f64,
    pub value: f32,
}

/// Something that produces history samples.
pub trait DataSource {
    fn source(&self) -> SourceId;
    /// The series it feeds.
    fn series(&self) -> &[(SeriesId, EntityRef)];
    /// Push sources hand over what arrived; poll sources fetch when due. Returns when to
    /// call again (`None`: on the next push).
    fn poll_or_push(&mut self, now_ms: u64, out: &mut Vec<Sample>) -> Option<u64>;
}

/// Records everything `source` has into `store`. `scratch` is reused.
pub fn feed(
    source: &mut dyn DataSource,
    store: &mut HistoryStore,
    now_ms: u64,
    scratch: &mut Vec<Sample>,
) -> Option<u64> {
    scratch.clear();
    let next = source.poll_or_push(now_ms, scratch);
    for s in scratch.iter() {
        store.record(s.series, s.t_s, s.value);
    }
    next
}

/// Home Assistant entities, pushed through the existing connection.
pub struct HaEntitySource {
    source: SourceId,
    series: Vec<(SeriesId, EntityRef)>,
    by_id: HashMap<EntityRef, SeriesId>,
    pending: Vec<Sample>,
}

fn numeric(s: &str) -> Option<f32> {
    s.trim().parse::<f32>().ok().filter(|v| v.is_finite())
}

impl HaEntitySource {
    pub fn new(source: SourceId) -> Self {
        Self {
            source,
            series: Vec::new(),
            by_id: HashMap::new(),
            pending: Vec::new(),
        }
    }

    /// Binds `ids` in `store` (in order). Returns how many were refused because the store
    /// is full.
    pub fn bind(&mut self, store: &mut HistoryStore, ids: &[EntityRef]) -> usize {
        let mut refused = 0;
        for id in ids {
            if self.by_id.contains_key(id) {
                continue;
            }
            match store.bind(id) {
                Ok(s) => {
                    self.by_id.insert(id.clone(), s);
                    self.series.push((s, id.clone()));
                }
                Err(_) => refused += 1,
            }
        }
        refused
    }

    /// Unbinds everything from `store`.
    pub fn unbind_all(&mut self, store: &mut HistoryStore) {
        for (_, id) in self.series.drain(..) {
            store.unbind(&id);
        }
        self.by_id.clear();
        self.pending.clear();
    }

    /// Unbinds from `store` every series not in `keep`; the kept ones and their history
    /// stay.
    pub fn retain(&mut self, store: &mut HistoryStore, keep: &[EntityRef]) {
        self.series.retain(|(_, id)| {
            let stays = keep.contains(id);
            if !stays {
                store.unbind(id);
            }
            stays
        });
        self.by_id.retain(|id, _| keep.contains(id));
        let live: Vec<SeriesId> = self.series.iter().map(|(s, _)| *s).collect();
        self.pending.retain(|p| live.contains(&p.series));
    }

    fn push(&mut self, id: &EntityRef, state: &str, t: Option<f64>) {
        let (Some(&series), Some(value), Some(t_s)) = (self.by_id.get(id), numeric(state), t)
        else {
            return;
        };
        self.pending.push(Sample { series, t_s, value });
    }

    /// Entity changes as the connection pushes them.
    pub fn on_diffs(&mut self, diffs: &[EntityDiff]) {
        for d in diffs {
            match d {
                EntityDiff::Add { id, state } => {
                    self.push(id, &state.state, Some(state.last_updated));
                }
                EntityDiff::Change {
                    id,
                    state: Some(s),
                    last_updated,
                    last_changed,
                    ..
                } => self.push(id, s, last_updated.or(*last_changed)),
                _ => {}
            }
        }
    }

    /// A full entity set (a new session).
    pub fn on_snapshot(&mut self, entities: &[(EntityRef, EntityState)]) {
        for (id, s) in entities {
            self.push(id, &s.state, Some(s.last_updated));
        }
    }
}

impl DataSource for HaEntitySource {
    fn source(&self) -> SourceId {
        self.source
    }

    fn series(&self) -> &[(SeriesId, EntityRef)] {
        &self.series
    }

    fn poll_or_push(&mut self, _now_ms: u64, out: &mut Vec<Sample>) -> Option<u64> {
        out.append(&mut self.pending);
        None
    }
}
