//! Time-based tweens for animations driven by render-on-demand frames (door swing, wall
//! cutaway, floor switch). Time is passed in; nothing here reads a clock.

/// Ease-out cubic: fast start, gentle stop. `t` is clamped to 0…1.
pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

/// Ease-in-out cubic: slow start and stop (camera flights). `t` is clamped to 0…1.
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// A value moving from `from` to `to` over `dur_ms`, starting at `start_ms`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tween {
    pub from: f32,
    pub to: f32,
    pub start_ms: u64,
    pub dur_ms: u32,
}

impl Tween {
    pub fn new(from: f32, to: f32, start_ms: u64, dur_ms: u32) -> Self {
        Self {
            from,
            to,
            start_ms,
            dur_ms,
        }
    }

    /// The eased value at `now_ms` (`from` before the start, `to` after the end).
    pub fn value(&self, now_ms: u64) -> f32 {
        if self.dur_ms == 0 {
            return self.to;
        }
        let t = now_ms.saturating_sub(self.start_ms) as f32 / self.dur_ms as f32;
        self.from + (self.to - self.from) * ease_out_cubic(t)
    }

    pub fn done(&self, now_ms: u64) -> bool {
        now_ms >= self.start_ms + u64::from(self.dur_ms)
    }

    /// Heads for `to` from wherever the tween is at `now_ms`, with the full duration, so a
    /// reversal mid-way never jumps.
    pub fn retarget(&mut self, to: f32, now_ms: u64) {
        self.from = self.value(now_ms);
        self.to = to;
        self.start_ms = now_ms;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_and_retarget() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert!((ease_out_cubic(0.5) - 0.875).abs() < 1e-6);
        let t = Tween::new(0.0, 1.0, 1000, 300);
        assert_eq!(t.value(1000), 0.0);
        assert!((t.value(1150) - 0.875).abs() < 1e-6);
        assert_eq!(t.value(1300), 1.0);
        assert_eq!(t.value(5000), 1.0);
        assert_eq!(t.value(0), 0.0, "before the start");
        assert!(!t.done(1299));
        assert!(t.done(1300));
        let mut back = t;
        back.retarget(0.0, 1150);
        assert!(
            (back.value(1150) - 0.875).abs() < 1e-6,
            "starts where it is"
        );
        assert_eq!(back.value(1450), 0.0);
    }

    #[test]
    fn zero_duration_is_done_at_once() {
        let t = Tween::new(0.0, 1.0, 10, 0);
        assert!(t.done(10));
        assert_eq!(t.value(10), 1.0);
    }
}
