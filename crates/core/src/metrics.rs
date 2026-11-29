//! Allocation-free frame-time histogram, latency probes and startup marks (SPEC §7).

const BUCKET_MS: f32 = 0.25;
const BUCKETS: usize = 400;

/// A fixed-bucket histogram of durations: 0.25 ms buckets from 0 to 100 ms plus one
/// overflow bucket. Recording and percentiles never allocate.
#[derive(Clone, Debug)]
pub struct FrameStats {
    buckets: [u32; BUCKETS + 1],
    count: u64,
}

impl Default for FrameStats {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameStats {
    /// Upper end of the regular buckets.
    pub const MAX_MS: f32 = BUCKET_MS * BUCKETS as f32;

    pub fn new() -> Self {
        Self {
            buckets: [0; BUCKETS + 1],
            count: 0,
        }
    }

    /// Records one sample. NaN is ignored; negative values count as 0.
    pub fn record_ms(&mut self, ms: f32) {
        if ms.is_nan() {
            return;
        }
        let i = ((ms.max(0.0) / BUCKET_MS) as usize).min(BUCKETS);
        self.buckets[i] = self.buckets[i].saturating_add(1);
        self.count += 1;
    }

    /// The `p`-th percentile (0–100) as the centre of its bucket; samples above 100 ms
    /// report as [`Self::MAX_MS`]. 0 when empty.
    pub fn percentile(&self, p: f32) -> f32 {
        debug_assert!(
            p == 0.0 || p >= 1.0,
            "percentile takes 0-100, not a fraction (got {p}); use p50/p95/p99"
        );
        if self.count == 0 {
            return 0.0;
        }
        let rank = ((p.clamp(0.0, 100.0) / 100.0) * self.count as f32)
            .ceil()
            .max(1.0) as u64;
        let mut seen = 0u64;
        for (i, &n) in self.buckets.iter().enumerate() {
            seen += u64::from(n);
            if seen >= rank {
                return if i == BUCKETS {
                    Self::MAX_MS
                } else {
                    (i as f32 + 0.5) * BUCKET_MS
                };
            }
        }
        Self::MAX_MS
    }

    pub fn p50(&self) -> f32 {
        self.percentile(50.0)
    }

    pub fn p95(&self) -> f32 {
        self.percentile(95.0)
    }

    pub fn p99(&self) -> f32 {
        self.percentile(99.0)
    }

    pub fn count(&self) -> u64 {
        self.count
    }

    /// Samples of 100 ms or more.
    pub fn overflow(&self) -> u64 {
        u64::from(self.buckets[BUCKETS])
    }

    pub fn reset(&mut self) {
        self.buckets = [0; BUCKETS + 1];
        self.count = 0;
    }
}

/// Input → present and WebSocket-receive → present latencies.
///
/// Mark the event when it arrives; the next present records the time since the earliest
/// pending mark of each kind and clears the marks.
#[derive(Clone, Debug, Default)]
pub struct LatencyProbe {
    pub input_to_present: FrameStats,
    pub ws_to_present: FrameStats,
    /// Tap → the state HA confirmed, in ms (report only, review M11). A list, not a
    /// [`FrameStats`]: HA round trips often take longer than its 100 ms range. Bench only.
    pub input_to_confirmed: Vec<f32>,
    input_us: Option<u64>,
    ws_us: Option<u64>,
    confirm_us: Option<u64>,
}

impl LatencyProbe {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn mark_input(&mut self, now_us: u64) {
        self.input_us.get_or_insert(now_us);
    }

    pub fn mark_ws(&mut self, now_us: u64) {
        self.ws_us.get_or_insert(now_us);
    }

    /// Drops a pending input mark: the input caused no frame.
    pub fn discard_input(&mut self) {
        self.input_us = None;
    }

    /// A tap whose HA confirmation is awaited.
    pub fn mark_confirm(&mut self, now_us: u64) {
        self.confirm_us = Some(now_us);
    }

    /// HA confirmed the tapped state.
    pub fn on_confirmed(&mut self, now_us: u64) {
        if let Some(t) = self.confirm_us.take() {
            self.input_to_confirmed
                .push(now_us.saturating_sub(t) as f32 / 1000.0);
        }
    }

    /// The nearest-rank 95th percentile of [`LatencyProbe::input_to_confirmed`].
    pub fn confirmed_p95(&self) -> Option<f32> {
        let mut v = self.input_to_confirmed.clone();
        if v.is_empty() {
            return None;
        }
        v.sort_unstable_by(f32::total_cmp);
        let rank = ((0.95 * v.len() as f32).ceil() as usize).clamp(1, v.len());
        Some(v[rank - 1])
    }

    /// Something else changed the entity first: this tap is not measured.
    pub fn discard_confirm(&mut self) {
        self.confirm_us = None;
    }

    /// Whether a confirmation is awaited.
    pub fn awaits_confirm(&self) -> bool {
        self.confirm_us.is_some()
    }

    pub fn on_present(&mut self, now_us: u64) {
        if let Some(t) = self.input_us.take() {
            self.input_to_present
                .record_ms(now_us.saturating_sub(t) as f32 / 1000.0);
        }
        if let Some(t) = self.ws_us.take() {
            self.ws_to_present
                .record_ms(now_us.saturating_sub(t) as f32 / 1000.0);
        }
    }
}

/// Process start, first presented frame and first entity state (microseconds on the
/// caller's monotonic clock).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartupMarks {
    pub process_start_us: u64,
    pub first_frame_us: Option<u64>,
    pub first_state_us: Option<u64>,
}

impl StartupMarks {
    pub fn new(process_start_us: u64) -> Self {
        Self {
            process_start_us,
            first_frame_us: None,
            first_state_us: None,
        }
    }

    pub fn mark_first_frame(&mut self, now_us: u64) {
        self.first_frame_us.get_or_insert(now_us);
    }

    pub fn mark_first_state(&mut self, now_us: u64) {
        self.first_state_us.get_or_insert(now_us);
    }

    /// Start → first frame.
    pub fn startup_ms(&self) -> Option<f32> {
        self.first_frame_us
            .map(|t| t.saturating_sub(self.process_start_us) as f32 / 1000.0)
    }

    /// Start → first state.
    pub fn first_state_ms(&self) -> Option<f32> {
        self.first_state_us
            .map(|t| t.saturating_sub(self.process_start_us) as f32 / 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p95_of_uniform_1_to_100() {
        let mut s = FrameStats::new();
        for ms in 1..=100 {
            s.record_ms(ms as f32);
        }
        assert_eq!(s.count(), 100);
        assert!(
            (s.percentile(95.0) - 95.0).abs() <= 0.25,
            "{}",
            s.percentile(95.0)
        );
        assert!(
            (s.percentile(50.0) - 50.0).abs() <= 0.25,
            "{}",
            s.percentile(50.0)
        );
        assert!((s.percentile(99.0) - 99.0).abs() <= 0.25);
        assert!((s.percentile(100.0) - 100.0).abs() <= 0.25);
    }

    /// The HUD and the bench passed fractions (0.95) to `percentile`, which takes 0–100,
    /// and so reported the fastest frame as "p95". The named helpers cannot be misused.
    #[test]
    fn named_percentiles() {
        let mut s = FrameStats::new();
        for ms in 1..=100 {
            s.record_ms(ms as f32);
        }
        assert!((s.p50() - 50.0).abs() <= 0.25, "{}", s.p50());
        assert!((s.p95() - 95.0).abs() <= 0.25, "{}", s.p95());
        assert!((s.p99() - 99.0).abs() <= 0.25, "{}", s.p99());
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "0-100")]
    fn a_fraction_is_refused() {
        let mut s = FrameStats::new();
        s.record_ms(8.0);
        let _ = s.percentile(0.95);
    }

    #[test]
    fn constant_frames() {
        let mut s = FrameStats::new();
        for _ in 0..1000 {
            s.record_ms(16.6);
        }
        for p in [50.0, 95.0, 99.0] {
            assert!((s.percentile(p) - 16.6).abs() <= 0.25);
        }
    }

    #[test]
    fn overflow_counts() {
        let mut s = FrameStats::new();
        s.record_ms(5.0);
        s.record_ms(150.0);
        s.record_ms(1e9);
        assert_eq!(s.count(), 3);
        assert_eq!(s.overflow(), 2);
        assert!(s.percentile(99.0) >= FrameStats::MAX_MS);
    }

    #[test]
    fn empty_and_invalid_samples() {
        let mut s = FrameStats::new();
        assert_eq!(s.percentile(95.0), 0.0);
        s.record_ms(f32::NAN);
        s.record_ms(-3.0);
        assert_eq!(s.count(), 1, "NaN is dropped, negatives clamp to 0");
        assert!(s.percentile(50.0) < 0.25);
    }

    #[test]
    fn reset_clears() {
        let mut s = FrameStats::new();
        s.record_ms(10.0);
        s.reset();
        assert_eq!(s.count(), 0);
        assert_eq!(s.percentile(50.0), 0.0);
    }

    #[test]
    fn latency_uses_earliest_mark_and_clears() {
        let mut p = LatencyProbe::new();
        p.mark_input(1_000);
        p.mark_input(5_000); // later input in the same frame: the earliest wins
        p.mark_ws(3_000);
        p.on_present(11_000);
        assert_eq!(p.input_to_present.count(), 1);
        assert!((p.input_to_present.percentile(50.0) - 10.0).abs() <= 0.25);
        assert!((p.ws_to_present.percentile(50.0) - 8.0).abs() <= 0.25);
        // cleared: the next present without marks records nothing
        p.on_present(20_000);
        assert_eq!(p.input_to_present.count(), 1);
        assert_eq!(p.ws_to_present.count(), 1);
    }

    #[test]
    fn startup_marks_keep_the_first_value() {
        let mut m = StartupMarks::new(100);
        assert_eq!(m.startup_ms(), None);
        m.mark_first_frame(1_600);
        m.mark_first_frame(9_000);
        m.mark_first_state(2_100);
        assert_eq!(m.first_frame_us, Some(1_600));
        assert_eq!(m.startup_ms(), Some(1.5));
        assert_eq!(m.first_state_ms(), Some(2.0));
    }

    #[test]
    fn confirm_probe_records_round_trip() {
        let mut p = LatencyProbe::new();
        p.mark_confirm(1_000);
        assert!(p.awaits_confirm());
        p.on_confirmed(251_000);
        assert!(!p.awaits_confirm());
        assert_eq!(p.input_to_confirmed.len(), 1);
        assert_eq!(p.confirmed_p95(), Some(250.0));
        // a take-over by someone else is not measured
        p.mark_confirm(300_000);
        p.discard_confirm();
        p.on_confirmed(400_000);
        assert_eq!(p.input_to_confirmed.len(), 1);
        for ms in 1..=19 {
            p.mark_confirm(0);
            p.on_confirmed(ms * 1_000);
        }
        // 20 samples: 1..19 ms and 250 ms; rank 19 is 19 ms
        assert_eq!(p.confirmed_p95(), Some(19.0));
    }
}
