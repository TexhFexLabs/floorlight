//! Auto quality (P5.3.2, Q3: A): one level down after 3 s of interaction frames whose
//! frame time exceeds the Pi orbit budget; never back up within a session.

use floorlight_render::Quality;

/// Watches interaction frames and says when to step down.
#[derive(Clone, Debug)]
pub struct AutoQuality {
    level: Quality,
    /// Start of the current run of slow interaction frames (ms).
    slow_since: Option<u64>,
}

impl AutoQuality {
    /// How long frames must stay slow before a step.
    pub const WINDOW_MS: u64 = 3_000;
    /// The Pi orbit budget; a 60 Hz panel missing a vsync does not count (Q3).
    pub const THRESHOLD_MS: f32 = 33.3;

    pub fn new(start: Quality) -> Self {
        Self {
            level: start,
            slow_since: None,
        }
    }

    pub fn level(&self) -> Quality {
        self.level
    }

    /// One drawn frame. `Some(level)`: switch to that level now. Frames while nothing is
    /// being moved by the user do not count and do not reset the window.
    pub fn on_frame(&mut self, now_ms: u64, frame_ms: f32, interacting: bool) -> Option<Quality> {
        if !interacting || self.level == Quality::Low {
            return None;
        }
        if frame_ms <= Self::THRESHOLD_MS {
            self.slow_since = None;
            return None;
        }
        let since = *self.slow_since.get_or_insert(now_ms);
        if now_ms.saturating_sub(since) < Self::WINDOW_MS {
            return None;
        }
        self.level = self.level.step_down();
        self.slow_since = None;
        Some(self.level)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Slow interaction frames every 20 ms from `t` for `ms`; returns the steps.
    fn run(q: &mut AutoQuality, t: &mut u64, ms: u64, frame: f32) -> Vec<Quality> {
        let mut out = Vec::new();
        let end = *t + ms;
        while *t <= end {
            out.extend(q.on_frame(*t, frame, true));
            *t += 20;
        }
        out
    }

    #[test]
    fn steps_down_after_three_seconds_over_budget() {
        let mut q = AutoQuality::new(Quality::High);
        let mut t = 0;
        assert_eq!(run(&mut q, &mut t, 3_000, 40.0), [Quality::Medium]);
        assert_eq!(run(&mut q, &mut t, 3_000, 40.0), [Quality::Low]);
        assert!(
            run(&mut q, &mut t, 6_000, 40.0).is_empty(),
            "Low is the floor"
        );
    }

    #[test]
    fn idle_frames_and_short_bursts_do_not_count() {
        let mut q = AutoQuality::new(Quality::High);
        for t in (0..10_000).step_by(20) {
            assert_eq!(q.on_frame(t, 80.0, false), None, "not interacting");
        }
        let mut t = 10_000;
        assert!(run(&mut q, &mut t, 2_900, 40.0).is_empty());
        assert_eq!(q.on_frame(t, 10.0, true), None, "one fast frame resets");
        assert!(run(&mut q, &mut t, 2_900, 40.0).is_empty());
        assert_eq!(q.level(), Quality::High);
    }

    #[test]
    fn never_steps_up() {
        let mut q = AutoQuality::new(Quality::High);
        let mut t = 0;
        run(&mut q, &mut t, 3_000, 40.0);
        assert!(run(&mut q, &mut t, 10_000, 5.0).is_empty());
        assert_eq!(q.level(), Quality::Medium);
    }
}
