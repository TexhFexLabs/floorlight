//! Rate limiting for slider commands: at most one value per interval while dragging, and
//! always the final value (SPEC §4 phase 2, P2.1.5).

/// The minimum time between two slider commands.
pub const SLIDER_MIN_INTERVAL_MS: u64 = 100;

/// Rate-limits a stream of values. Allocation-free; time is passed in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Throttle<T> {
    min_interval_ms: u64,
    last_emit_ms: Option<u64>,
    /// The latest value that has not gone out yet.
    pending: Option<T>,
}

impl<T: Copy> Throttle<T> {
    pub fn new(min_interval_ms: u64) -> Self {
        Self {
            min_interval_ms,
            last_emit_ms: None,
            pending: None,
        }
    }

    /// Offers a new value; returns it if it may go out now, otherwise keeps it as pending.
    pub fn offer(&mut self, value: T, now_ms: u64) -> Option<T> {
        match self.last_emit_ms {
            Some(t) if now_ms.saturating_sub(t) < self.min_interval_ms => {
                self.pending = Some(value);
                None
            }
            _ => {
                self.last_emit_ms = Some(now_ms);
                self.pending = None;
                Some(value)
            }
        }
    }

    /// When the pending value may go out, if there is one.
    pub fn next_due_ms(&self) -> Option<u64> {
        self.pending?;
        Some(self.last_emit_ms.map_or(0, |t| t + self.min_interval_ms))
    }

    /// The pending value if its time has come.
    pub fn flush_due(&mut self, now_ms: u64) -> Option<T> {
        let due = self.next_due_ms()?;
        if now_ms < due {
            return None;
        }
        self.last_emit_ms = Some(now_ms);
        self.pending.take()
    }

    /// The interaction ended: the pending value (the final one) if it has not gone out.
    /// The next offer emits at once.
    pub fn finish(&mut self) -> Option<T> {
        self.last_emit_ms = None;
        self.pending.take()
    }

    /// Drops the pending value (the connection dropped: no command queue, SPEC §9).
    pub fn reset(&mut self) {
        self.last_emit_ms = None;
        self.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_at_most_once_per_interval() {
        let mut t = Throttle::new(SLIDER_MIN_INTERVAL_MS);
        let emitted: Vec<_> = [0u64, 30, 60, 90, 130]
            .iter()
            .filter_map(|&ms| t.offer(ms as f64, ms))
            .collect();
        assert_eq!(emitted, [0.0, 130.0]);
    }

    #[test]
    fn finish_sends_the_last_value_once() {
        let mut t = Throttle::new(100);
        assert_eq!(t.offer(1.0, 0), Some(1.0));
        assert_eq!(t.offer(2.0, 50), None);
        assert_eq!(t.offer(3.0, 70), None);
        assert_eq!(t.finish(), Some(3.0), "the final value always goes out");
        assert_eq!(t.finish(), None);
        // right after an emit there is nothing left to finish
        assert_eq!(t.offer(4.0, 500), Some(4.0));
        assert_eq!(t.finish(), None);
    }

    #[test]
    fn flush_due_sends_the_trailing_value() {
        let mut t = Throttle::new(100);
        t.offer(1.0, 0);
        t.offer(2.0, 40);
        assert_eq!(t.next_due_ms(), Some(100));
        assert_eq!(t.flush_due(99), None);
        assert_eq!(t.flush_due(100), Some(2.0));
        assert_eq!(t.next_due_ms(), None);
    }

    #[test]
    fn reset_drops_the_pending_value() {
        let mut t = Throttle::new(100);
        t.offer(1.0, 0);
        t.offer(2.0, 10);
        t.reset();
        assert_eq!(t.finish(), None);
        assert_eq!(
            t.offer(5.0, 20),
            Some(5.0),
            "a reset throttle emits at once"
        );
    }

    #[test]
    fn works_for_pairs() {
        let mut t = Throttle::new(100);
        assert_eq!(t.offer([10.0, 50.0], 0), Some([10.0, 50.0]));
        assert_eq!(t.offer([20.0, 60.0], 10), None);
        assert_eq!(t.finish(), Some([20.0, 60.0]));
    }
}
