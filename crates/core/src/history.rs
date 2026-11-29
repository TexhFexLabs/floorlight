//! 24 h of 1-minute history in RAM (P4.4.1, ADR 0023, ADR 0038).
//!
//! Each series is a ring of [`MINUTES`] buckets with min, avg and max as `f32`. Time is the
//! entity's `last_updated` in Unix seconds; bucket = `floor(t / 60)`. Sans-io and
//! wasm-clean: nothing here reads a clock or touches a disk.
//!
//! - A sample older than the ring is dropped.
//! - A sample more than [`FUTURE_SLACK_S`] after the caller's wall clock (clock skew between
//!   HA and the host) is clamped to the clock's minute. The clock is passed in with
//!   [`HistoryStore::set_now`]; without one nothing is clamped (review C1: clamping against
//!   the newest *sample* froze the store after the first gap).
//! - Non-finite values are skipped; an empty bucket has a NaN average.
//! - Backfill fills only empty buckets: live data always wins.
//! - Recording does not allocate. A series' ring is allocated once in `bind` and reused
//!   after `unbind`.

use std::collections::HashMap;

use floorlight_protocol::EntityRef;

/// Buckets per series: 24 h of minutes.
pub const MINUTES: usize = 1_440;
/// Series the store holds at most.
pub const MAX_SERIES: usize = 256;
/// The hard heap cap of the whole store (ADR 0038: 4.5 MiB).
pub const HISTORY_CAP_BYTES: usize = 4_718_592;
/// Samples this far ahead of the wall clock are clamped.
pub const FUTURE_SLACK_S: f64 = 120.0;

/// A series in the store.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SeriesId(pub u16);

/// One minute: min, avg and max (avg NaN = no sample).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bucket {
    pub min: f32,
    pub avg: f32,
    pub max: f32,
}

impl Bucket {
    pub const EMPTY: Self = Self {
        min: f32::NAN,
        avg: f32::NAN,
        max: f32::NAN,
    };

    pub fn is_empty(&self) -> bool {
        self.avg.is_nan()
    }

    fn single(v: f32) -> Self {
        Self {
            min: v,
            avg: v,
            max: v,
        }
    }
}

/// Why a series could not be bound.
#[derive(Debug, PartialEq, Eq)]
pub enum HistoryError {
    /// [`MAX_SERIES`] are bound.
    Full,
}

struct Series {
    id: EntityRef,
    ring: Box<[Bucket]>,
    /// The minute of the newest bucket; `None` before the first sample.
    head: Option<u32>,
    /// The head bucket's running sum and count (its average).
    sum: f64,
    n: u32,
    revision: u32,
}

impl Series {
    fn slot(minute: u32) -> usize {
        minute as usize % MINUTES
    }
}

/// The history of up to [`MAX_SERIES`] entities.
pub struct HistoryStore {
    slots: Vec<Option<Series>>,
    by_id: HashMap<EntityRef, SeriesId>,
    /// Rings of unbound series, reused by the next `bind`.
    pool: Vec<Box<[Bucket]>>,
    /// The caller's wall clock in Unix seconds (NaN: not known yet).
    now_s: f64,
}

impl std::fmt::Debug for HistoryStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistoryStore")
            .field("series", &self.by_id.len())
            .finish_non_exhaustive()
    }
}

impl Default for HistoryStore {
    fn default() -> Self {
        Self::new()
    }
}

impl HistoryStore {
    pub fn new() -> Self {
        Self {
            slots: Vec::with_capacity(MAX_SERIES),
            by_id: HashMap::with_capacity(MAX_SERIES),
            pool: Vec::new(),
            now_s: f64::NAN,
        }
    }

    /// The series of `id`, bound now if it is new. Idempotent.
    pub fn bind(&mut self, id: &EntityRef) -> Result<SeriesId, HistoryError> {
        if let Some(&s) = self.by_id.get(id) {
            return Ok(s);
        }
        let free = self.slots.iter().position(Option::is_none);
        if free.is_none() && self.slots.len() >= MAX_SERIES {
            return Err(HistoryError::Full);
        }
        let mut ring = self
            .pool
            .pop()
            .unwrap_or_else(|| vec![Bucket::EMPTY; MINUTES].into_boxed_slice());
        ring.fill(Bucket::EMPTY);
        let series = Series {
            id: id.clone(),
            ring,
            head: None,
            sum: 0.0,
            n: 0,
            revision: 0,
        };
        let index = match free {
            Some(i) => {
                self.slots[i] = Some(series);
                i
            }
            None => {
                self.slots.push(Some(series));
                self.slots.len() - 1
            }
        };
        let s = SeriesId(index as u16);
        self.by_id.insert(id.clone(), s);
        Ok(s)
    }

    /// Forgets `id`'s history; its ring is kept for the next `bind`.
    pub fn unbind(&mut self, id: &EntityRef) {
        let Some(s) = self.by_id.remove(id) else {
            return;
        };
        if let Some(series) = self.slots[usize::from(s.0)].take() {
            self.pool.push(series.ring);
        }
    }

    pub fn series(&self, id: &EntityRef) -> Option<SeriesId> {
        self.by_id.get(id).copied()
    }

    /// The entity behind a series.
    pub fn entity(&self, s: SeriesId) -> Option<&EntityRef> {
        self.get(s).map(|x| &x.id)
    }

    /// Every bound series.
    pub fn ids(&self) -> impl Iterator<Item = (SeriesId, &EntityRef)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.as_ref().map(|s| (SeriesId(i as u16), &s.id)))
    }

    fn get(&self, s: SeriesId) -> Option<&Series> {
        self.slots.get(usize::from(s.0))?.as_ref()
    }

    fn get_mut(&mut self, s: SeriesId) -> Option<&mut Series> {
        self.slots.get_mut(usize::from(s.0))?.as_mut()
    }

    /// The wall clock the future clamp and backfill heads use. Call it before recording.
    pub fn set_now(&mut self, now_unix_s: f64) {
        if now_unix_s.is_finite() {
            self.now_s = now_unix_s;
        }
    }

    /// A live sample. Does not allocate.
    pub fn record(&mut self, s: SeriesId, t_unix_s: f64, v: f32) {
        if !v.is_finite() || !t_unix_s.is_finite() {
            return;
        }
        let t = if self.now_s.is_finite() && t_unix_s > self.now_s + FUTURE_SLACK_S {
            self.now_s
        } else {
            t_unix_s
        };
        let minute = (t / 60.0).floor() as u32;
        let Some(series) = self.get_mut(s) else {
            return;
        };
        match series.head {
            Some(head) if minute < head.saturating_sub(MINUTES as u32 - 1) => return,
            Some(head) if minute < head => {
                // a late sample for an older minute: widen its range
                let b = &mut series.ring[Series::slot(minute)];
                if b.is_empty() {
                    *b = Bucket::single(v);
                } else {
                    b.min = b.min.min(v);
                    b.max = b.max.max(v);
                }
            }
            Some(head) if minute == head => {
                series.sum += f64::from(v);
                series.n += 1;
                let b = &mut series.ring[Series::slot(minute)];
                if b.is_empty() {
                    *b = Bucket::single(v);
                } else {
                    b.min = b.min.min(v);
                    b.max = b.max.max(v);
                }
                b.avg = (series.sum / f64::from(series.n)) as f32;
            }
            _ => {
                // a new head: clear the minutes in between (at most a whole ring)
                if let Some(head) = series.head {
                    let gap = (minute - head).min(MINUTES as u32);
                    for k in 1..=gap {
                        series.ring[Series::slot(minute - gap + k)] = Bucket::EMPTY;
                    }
                }
                series.head = Some(minute);
                series.sum = f64::from(v);
                series.n = 1;
                series.ring[Series::slot(minute)] = Bucket::single(v);
            }
        }
        series.revision = series.revision.wrapping_add(1);
    }

    /// Recorder history: fills only buckets that have no data (live wins).
    pub fn backfill(&mut self, s: SeriesId, points: &[(f64, f32)]) {
        let newest = self.now_s;
        let Some(series) = self.get_mut(s) else {
            return;
        };
        let mut head = series.head;
        // a series with only backfill gets its head from the newest point
        if head.is_none() {
            head = points
                .iter()
                .filter(|(t, v)| t.is_finite() && v.is_finite())
                .map(|(t, _)| {
                    (t.min(if newest.is_finite() { newest } else { *t }) / 60.0).floor() as u32
                })
                .max();
            if head.is_none() {
                return;
            }
            series.head = head;
        }
        let head = head.unwrap_or(0);
        let oldest = head.saturating_sub(MINUTES as u32 - 1);
        let live_head = series.n > 0;
        // (minute, sum, n) of the buckets this backfill fills; filled buckets keep live data
        let mut filled: Vec<(u32, f64, u32)> = Vec::new();
        for &(t, v) in points {
            if !t.is_finite() || !v.is_finite() {
                continue;
            }
            let minute = (t / 60.0).floor() as u32;
            if minute < oldest || minute > head || (live_head && minute == head) {
                continue;
            }
            let b = &mut series.ring[Series::slot(minute)];
            match filled.iter_mut().find(|f| f.0 == minute) {
                Some(f) => {
                    f.1 += f64::from(v);
                    f.2 += 1;
                    b.min = b.min.min(v);
                    b.max = b.max.max(v);
                    b.avg = (f.1 / f64::from(f.2)) as f32;
                }
                None if b.is_empty() => {
                    *b = Bucket::single(v);
                    filled.push((minute, f64::from(v), 1));
                }
                None => {}
            }
        }
        series.revision = series.revision.wrapping_add(1);
    }

    /// The minute of the newest bucket and every bucket, oldest to newest.
    pub fn buckets(&self, s: SeriesId) -> (u32, impl Iterator<Item = Bucket> + '_) {
        let (head, ring): (u32, &[Bucket]) = match self.get(s) {
            Some(x) => (x.head.unwrap_or(0), &x.ring),
            None => (0, &[]),
        };
        let empty = self.get(s).is_none_or(|x| x.head.is_none());
        let it = (0..if ring.is_empty() { 0 } else { MINUTES }).map(move |k| {
            if empty {
                return Bucket::EMPTY;
            }
            // k = 0 is the oldest minute, head − 1 439
            let minute = (head + 1 + k as u32) as usize;
            ring[minute % MINUTES]
        });
        (head, it)
    }

    /// The series for the protocol (P4.4.2).
    pub fn export(&self, s: SeriesId) -> floorlight_protocol::SeriesHistory {
        let id = self.get(s).map_or_else(
            || EntityRef::new(floorlight_protocol::SourceId(0), "?"),
            |x| x.id.clone(),
        );
        let (end_minute, it) = self.buckets(s);
        floorlight_protocol::SeriesHistory {
            id,
            end_minute,
            buckets: it.map(|b| [b.min, b.avg, b.max]).collect(),
        }
    }

    /// A series from the core host (the client mirror). Binds it if needed; a full store
    /// skips it.
    pub fn import(&mut self, h: &floorlight_protocol::SeriesHistory) {
        let Ok(s) = self.bind(&h.id) else {
            return;
        };
        let Some(series) = self.get_mut(s) else {
            return;
        };
        series.ring.fill(Bucket::EMPTY);
        let n = h.buckets.len().min(MINUTES);
        for (k, b) in h.buckets[h.buckets.len() - n..].iter().enumerate() {
            let minute = h.end_minute + 1 + (MINUTES - n + k) as u32;
            series.ring[Series::slot(minute)] = Bucket {
                min: b[0],
                avg: b[1],
                max: b[2],
            };
        }
        series.head = Some(h.end_minute);
        let head = series.ring[Series::slot(h.end_minute)];
        // the head bucket continues with the imported average as one sample
        (series.sum, series.n) = if head.is_empty() {
            (0.0, 0)
        } else {
            (f64::from(head.avg), 1)
        };
        series.revision = series.revision.wrapping_add(1);
    }

    /// Forgets every series (keeps the rings for reuse).
    pub fn clear(&mut self) {
        let ids: Vec<EntityRef> = self.by_id.keys().cloned().collect();
        for id in ids {
            self.unbind(&id);
        }
    }

    /// Bumps on every change (chart caches compare it).
    pub fn revision(&self, s: SeriesId) -> u32 {
        self.get(s).map_or(0, |x| x.revision)
    }

    /// Heap held by the store: rings (bound and pooled), the series table and the id map.
    pub fn heap_bytes(&self) -> usize {
        let ring = MINUTES * std::mem::size_of::<Bucket>();
        let rings = self.slots.iter().flatten().count() + self.pool.len();
        let ids: usize = self
            .slots
            .iter()
            .flatten()
            .map(|s| s.id.id.as_str().len() * 2)
            .sum();
        rings * ring
            + self.slots.capacity() * std::mem::size_of::<Option<Series>>()
            + self.pool.capacity() * std::mem::size_of::<Box<[Bucket]>>()
            + self.by_id.capacity() * (std::mem::size_of::<(EntityRef, SeriesId)>() + 8)
            + ids
    }
}
