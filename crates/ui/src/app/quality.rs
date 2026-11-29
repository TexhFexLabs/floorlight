//! Auto quality (P5.3.2, Q3: A): one level down when the p95 of a 3 s window of
//! interaction frames exceeds the Pi orbit budget; never back up within a session.

use floorlight_render::Quality;

/// Watches interaction frames and says when to step down.
#[derive(Clone, Debug)]
pub struct AutoQuality {
    level: Quality,
    /// Start of the current window of interaction frames (ms).
    window_start: Option<u64>,
    frames: u32,
    slow: u32,
}

impl AutoQuality {
    /// How long frames must stay slow before a step.
    pub const WINDOW_MS: u64 = 3_000;
    /// The Pi orbit budget; a 60 Hz panel missing a vsync does not count (Q3).
    pub const THRESHOLD_MS: f32 = 33.3;

    pub fn new(start: Quality) -> Self {
        Self {
            level: start,
            window_start: None,
            frames: 0,
            slow: 0,
        }
    }

    pub fn level(&self) -> Quality {
        self.level
    }

    /// One drawn frame. `Some(level)`: switch to that level now. Frames while nothing is
    /// being moved by the user do not count and do not reset the window.
    /// Allocation-free: three counters per window.
    pub fn on_frame(&mut self, now_ms: u64, frame_ms: f32, interacting: bool) -> Option<Quality> {
        if !interacting || self.level == Quality::Low {
            return None;
        }
        let start = *self.window_start.get_or_insert(now_ms);
        self.frames += 1;
        self.slow += u32::from(frame_ms > Self::THRESHOLD_MS);
        if now_ms.saturating_sub(start) < Self::WINDOW_MS {
            return None;
        }
        // p95 over the threshold ⇔ more than 5 % of the window's frames are slow
        let step = self.slow * 20 > self.frames;
        self.window_start = None;
        self.frames = 0;
        self.slow = 0;
        step.then(|| {
            self.level = self.level.step_down();
            self.level
        })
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
        // a slow burst shorter than the window decides nothing yet
        let mut t = 10_000;
        assert!(run(&mut q, &mut t, 2_900, 40.0).is_empty());
        assert_eq!(q.level(), Quality::High);
    }

    /// Review M1: "p95 over 3 s", not "every frame over 3 s": alternating 20 ms and 45 ms
    /// frames have a p95 of 45 ms and step down.
    #[test]
    fn uneven_frames_step_down_by_p95() {
        let mut q = AutoQuality::new(Quality::High);
        let mut steps = Vec::new();
        for (i, t) in (0..3_100u64).step_by(20).enumerate() {
            let ms = if i % 2 == 0 { 20.0 } else { 45.0 };
            steps.extend(q.on_frame(t, ms, true));
        }
        assert_eq!(steps, [Quality::Medium]);
        // 3 % slow frames: p95 is fast, no step
        let mut q = AutoQuality::new(Quality::High);
        for (i, t) in (0..9_000u64).step_by(20).enumerate() {
            let ms = if i % 33 == 0 { 80.0 } else { 20.0 };
            assert_eq!(q.on_frame(t, ms, true), None);
        }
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
