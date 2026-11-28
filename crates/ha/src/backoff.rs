//! Reconnect backoff: 1 s, 2 s, 4 s … capped at 30 s, with ±20 % seeded jitter.

const BASE_MS: u64 = 1_000;
const CAP_MS: u64 = 30_000;

/// Exponential backoff with deterministic jitter (a seeded xorshift; no `rand`).
#[derive(Debug, Clone)]
pub struct Backoff {
    step: u32,
    rng: u64,
}

impl Backoff {
    pub fn new(seed: u64) -> Self {
        // Never let the xorshift state be zero.
        Self {
            step: 0,
            rng: seed ^ 0x9E37_79B9_7F4A_7C15 | 1,
        }
    }

    /// The next delay: 1 s, 2 s, 4 s … 30 s, each ±20 %.
    pub fn next_delay_ms(&mut self) -> u64 {
        let nominal = BASE_MS
            .saturating_mul(1u64 << self.step.min(16))
            .min(CAP_MS);
        self.step = self.step.saturating_add(1);
        let unit = (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64; // [0, 1)
        (nominal as f64 * (0.8 + 0.4 * unit)).round() as u64
    }

    pub fn reset(&mut self) {
        self.step = 0;
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubles_and_caps_with_jitter() {
        let mut b = Backoff::new(42);
        let nominal = [1000u64, 2000, 4000, 8000, 16000, 30000, 30000, 30000];
        for n in nominal {
            let d = b.next_delay_ms();
            let (lo, hi) = (n * 8 / 10, n * 12 / 10);
            assert!((lo..=hi).contains(&d), "{d} not within ±20 % of {n}");
        }
    }

    #[test]
    fn reset_starts_over() {
        let mut b = Backoff::new(1);
        b.next_delay_ms();
        b.next_delay_ms();
        b.reset();
        assert!(b.next_delay_ms() <= 1200);
    }

    #[test]
    fn same_seed_same_sequence_and_jitter_varies() {
        let mut a = Backoff::new(7);
        let mut b = Backoff::new(7);
        let sa: Vec<u64> = (0..6).map(|_| a.next_delay_ms()).collect();
        let sb: Vec<u64> = (0..6).map(|_| b.next_delay_ms()).collect();
        assert_eq!(sa, sb);
        let mut c = Backoff::new(7);
        let capped: Vec<u64> = (0..20).map(|_| c.next_delay_ms()).skip(6).collect();
        assert!(
            capped.windows(2).any(|w| w[0] != w[1]),
            "jitter should vary"
        );
    }

    #[test]
    fn zero_seed_still_jitters() {
        let mut b = Backoff::new(0);
        let v: Vec<u64> = (0..20).map(|_| b.next_delay_ms()).skip(6).collect();
        assert!(v.windows(2).any(|w| w[0] != w[1]));
    }
}
