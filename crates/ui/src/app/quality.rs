//! Auto quality (P5.3.2, Q3: A; ADR 0065, ADR 0076): one level down when the p95 of a
//! window of interaction frames exceeds the orbit budget, one level up after a run of fast
//! windows, never above the device's ceiling and never back into a level it left in this
//! session. The first second and single hitches (shader builds, a tab coming back) do not
//! count. Touch devices use shorter windows. Below Low a dynamic resolution steps the
//! render scale down to 0.5 and back up after fast windows. Where Auto ended is stored per
//! device and is the next session's start.

use floorlight_render::Quality;

/// Where Auto stands: a level and, below Low, a resolution factor (ADR 0065).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AutoStep {
    pub level: Quality,
    /// 1.0 above Low; one of [`AutoQuality::RESOLUTIONS`] at Low.
    pub resolution: f32,
}

impl AutoStep {
    /// A level at full resolution.
    pub fn at(level: Quality) -> Self {
        Self {
            level,
            resolution: 1.0,
        }
    }

    /// The stored spelling, `low@0.7`.
    pub fn as_pair(&self) -> String {
        format!("{}@{}", self.level.as_str(), self.resolution)
    }

    /// The inverse of [`Self::as_pair`]; `None` for anything else (Auto and Ultra are
    /// never a step).
    pub fn parse(text: &str) -> Option<Self> {
        let (level, res) = text.trim().split_once('@')?;
        let level = Quality::parse(level)?;
        let resolution = res.parse::<f32>().ok()?;
        if matches!(level, Quality::Auto | Quality::Ultra)
            || !resolution.is_finite()
            || !(floorlight_render::quality::MIN_RESOLUTION..=1.0).contains(&resolution)
        {
            return None;
        }
        Some(Self { level, resolution })
    }

    /// The lower of two steps (a stored step never starts above what Auto would pick).
    pub fn min(self, other: Self) -> Self {
        let key = |s: &Self| (rank(s.level), (s.resolution * 1000.0) as i32);
        if key(&other) < key(&self) {
            other
        } else {
            self
        }
    }
}

/// Where Auto starts on this device (ADR 0065): the stored step from the last session,
/// but never above `pick`, what Auto picks for the adapter and the device class now.
pub fn auto_start(pick: Quality, stored: Option<AutoStep>) -> AutoStep {
    let pick = AutoStep::at(pick);
    stored.map_or(pick, |s| s.min(pick))
}

/// Levels from cheapest to most expensive.
fn rank(q: Quality) -> u8 {
    match q {
        Quality::Low => 0,
        Quality::Mobile => 1,
        Quality::Medium => 2,
        Quality::High | Quality::Auto => 3,
        Quality::Ultra => 4,
    }
}

/// One level higher (ADR 0076): Low → Mobile → Medium → High; High stays.
fn step_up(q: Quality) -> Quality {
    match q {
        Quality::Low => Quality::Mobile,
        Quality::Mobile => Quality::Medium,
        _ => Quality::High,
    }
}

/// Watches interaction frames and says when to step.
#[derive(Clone, Debug)]
pub struct AutoQuality {
    step: AutoStep,
    touch: bool,
    /// Start of the current window of interaction frames (ms).
    window_start: Option<u64>,
    frames: u32,
    slow: u32,
    /// Frames above the fast limit (`FAST_SHARE × THRESHOLD_MS`).
    not_fast: u32,
    /// Fast windows in a row at a reduced resolution, or at full resolution below the
    /// ceiling.
    fast_windows: u32,
    /// The highest level Auto may climb to; lowered to every level it steps down to.
    ceiling: Quality,
    /// Interaction frames before this time do not count (`None`: not started yet).
    warm_until: Option<u64>,
}

impl AutoQuality {
    /// How long frames must stay slow before a step.
    pub const WINDOW_MS: u64 = 3_000;
    /// The window on touch devices (ADR 0065): phones get smooth sooner.
    pub const TOUCH_WINDOW_MS: u64 = 1_500;
    /// The Pi orbit budget, also the web phone budget (ADR 0065); a 60 Hz panel missing a
    /// vsync does not count (Q3).
    pub const THRESHOLD_MS: f32 = 33.3;
    /// A window is fast when its p95 stays below this share of the threshold.
    pub const FAST_SHARE: f32 = 0.6;
    /// Fast windows in a row before the resolution steps back up.
    pub const FAST_WINDOWS: u32 = 2;
    /// The dynamic resolution steps below Low (ADR 0065).
    pub const RESOLUTIONS: [f32; 4] = [1.0, 0.85, 0.7, 0.5];
    /// Fast windows in a row at full resolution before a level up (ADR 0076).
    pub const UP_WINDOWS: u32 = 3;
    /// The first interaction this long after the start does not count (ADR 0076): the
    /// house is still being built and the pipelines compiled.
    pub const WARMUP_MS: u64 = 1_000;
    /// A single frame longer than this is a hitch, not a slow device (ADR 0076).
    pub const HITCH_MS: f32 = 250.0;

    /// Auto starting at `start`, climbing at most to `ceiling`.
    pub fn new(start: AutoStep, ceiling: Quality, touch: bool) -> Self {
        Self {
            step: start,
            touch,
            window_start: None,
            frames: 0,
            slow: 0,
            not_fast: 0,
            fast_windows: 0,
            ceiling: if rank(ceiling) < rank(start.level) {
                start.level
            } else {
                ceiling
            },
            warm_until: None,
        }
    }

    pub fn level(&self) -> Quality {
        self.step.level
    }

    pub fn step(&self) -> AutoStep {
        self.step
    }

    fn window_ms(&self) -> u64 {
        if self.touch {
            Self::TOUCH_WINDOW_MS
        } else {
            Self::WINDOW_MS
        }
    }

    /// The resolution step `by` places from the current one (−1 lower, +1 higher).
    fn resolution_step(&self, by: i32) -> Option<f32> {
        let r = &Self::RESOLUTIONS;
        let i = r
            .iter()
            .position(|&x| (x - self.step.resolution).abs() < 1e-3)
            .unwrap_or(0) as i32;
        let j = i - by;
        (0..r.len() as i32).contains(&j).then(|| r[j as usize])
    }

    /// One drawn frame. `Some(step)`: switch to it now. Frames while nothing is being
    /// moved by the user do not count and do not reset the window. Allocation-free.
    pub fn on_frame(&mut self, now_ms: u64, frame_ms: f32, interacting: bool) -> Option<AutoStep> {
        if !interacting || frame_ms > Self::HITCH_MS {
            return None;
        }
        if now_ms < *self.warm_until.get_or_insert(now_ms + Self::WARMUP_MS) {
            return None;
        }
        let start = *self.window_start.get_or_insert(now_ms);
        self.frames += 1;
        self.slow += u32::from(frame_ms > Self::THRESHOLD_MS);
        self.not_fast += u32::from(frame_ms > Self::THRESHOLD_MS * Self::FAST_SHARE);
        if now_ms.saturating_sub(start) < self.window_ms() {
            return None;
        }
        // p95 over a limit ⇔ more than 5 % of the window's frames are over it
        let slow = self.slow * 20 > self.frames;
        let fast = self.not_fast * 20 <= self.frames;
        self.window_start = None;
        self.frames = 0;
        self.slow = 0;
        self.not_fast = 0;
        if slow {
            self.fast_windows = 0;
            if self.step.level != Quality::Low {
                self.step = AutoStep::at(self.step.level.step_down());
                // never back into the level it just left (no see-saw)
                self.ceiling = self.step.level;
                return Some(self.step);
            }
            let lower = self.resolution_step(-1)?;
            self.step.resolution = lower;
            return Some(self.step);
        }
        if fast && self.step.level == Quality::Low && self.step.resolution < 1.0 {
            self.fast_windows += 1;
            if self.fast_windows >= Self::FAST_WINDOWS {
                self.fast_windows = 0;
                self.step.resolution = self.resolution_step(1)?;
                return Some(self.step);
            }
        } else if fast && rank(self.step.level) < rank(self.ceiling) {
            self.fast_windows += 1;
            if self.fast_windows >= Self::UP_WINDOWS {
                self.fast_windows = 0;
                self.step = AutoStep::at(step_up(self.step.level));
                return Some(self.step);
            }
        } else {
            self.fast_windows = 0;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Auto past its warm-up.
    fn auto(start: AutoStep, ceiling: Quality, touch: bool) -> AutoQuality {
        let mut q = AutoQuality::new(start, ceiling, touch);
        q.warm_until = Some(0);
        q
    }

    /// Interaction frames every 20 ms from `t` for `ms`; returns the steps.
    fn run(q: &mut AutoQuality, t: &mut u64, ms: u64, frame: f32) -> Vec<AutoStep> {
        let mut out = Vec::new();
        let end = *t + ms;
        while *t <= end {
            out.extend(q.on_frame(*t, frame, true));
            *t += 20;
        }
        out
    }

    fn levels(steps: &[AutoStep]) -> Vec<Quality> {
        steps.iter().map(|s| s.level).collect()
    }

    #[test]
    fn steps_down_after_three_seconds_over_budget() {
        let mut q = auto(AutoStep::at(Quality::High), Quality::High, false);
        let mut t = 0;
        assert_eq!(levels(&run(&mut q, &mut t, 3_000, 40.0)), [Quality::Medium]);
        assert_eq!(levels(&run(&mut q, &mut t, 3_000, 40.0)), [Quality::Mobile]);
        assert_eq!(levels(&run(&mut q, &mut t, 3_000, 40.0)), [Quality::Low]);
    }

    #[test]
    fn idle_frames_and_short_bursts_do_not_count() {
        let mut q = auto(AutoStep::at(Quality::High), Quality::High, false);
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
        let mut q = auto(AutoStep::at(Quality::High), Quality::High, false);
        let mut steps = Vec::new();
        for (i, t) in (0..3_100u64).step_by(20).enumerate() {
            let ms = if i % 2 == 0 { 20.0 } else { 45.0 };
            steps.extend(q.on_frame(t, ms, true));
        }
        assert_eq!(levels(&steps), [Quality::Medium]);
        // 3 % slow frames: p95 is fast, no step
        let mut q = auto(AutoStep::at(Quality::High), Quality::High, false);
        for (i, t) in (0..9_000u64).step_by(20).enumerate() {
            let ms = if i % 33 == 0 { 80.0 } else { 20.0 };
            assert_eq!(q.on_frame(t, ms, true), None);
        }
    }

    /// ADR 0076: never back into a level it stepped down from in this session.
    #[test]
    fn never_steps_back_into_a_level_it_left() {
        let mut q = auto(AutoStep::at(Quality::High), Quality::High, false);
        let mut t = 0;
        run(&mut q, &mut t, 3_000, 40.0);
        assert!(run(&mut q, &mut t, 10_000, 5.0).is_empty());
        assert_eq!(q.level(), Quality::Medium);
    }

    /// ADR 0065: touch devices decide after 1.5 s.
    #[test]
    fn steps_faster_on_touch() {
        let mut q = auto(AutoStep::at(Quality::Mobile), Quality::Mobile, true);
        let mut t = 0;
        assert_eq!(levels(&run(&mut q, &mut t, 1_500, 40.0)), [Quality::Low]);
        let mut desk = auto(AutoStep::at(Quality::Mobile), Quality::Mobile, false);
        let mut t = 0;
        assert!(run(&mut desk, &mut t, 1_500, 40.0).is_empty());
    }

    /// ADR 0065: below Low the resolution steps down to 0.5, and back up one step after
    /// two fast windows in a row; a window in between that is neither keeps it.
    #[test]
    fn dynamic_resolution_below_low_with_hysteresis() {
        let mut q = auto(AutoStep::at(Quality::Low), Quality::Low, true);
        let mut t = 0;
        let res = |s: &[AutoStep]| s.iter().map(|s| s.resolution).collect::<Vec<_>>();
        assert_eq!(res(&run(&mut q, &mut t, 1_500, 40.0)), [0.85]);
        assert_eq!(res(&run(&mut q, &mut t, 1_500, 40.0)), [0.7]);
        assert_eq!(res(&run(&mut q, &mut t, 1_500, 40.0)), [0.5]);
        assert!(
            run(&mut q, &mut t, 1_500, 40.0).is_empty(),
            "0.5 is the floor"
        );
        // 25 ms: under budget, but not fast (> 0.6 × 33.3): stays
        assert!(run(&mut q, &mut t, 6_000, 25.0).is_empty());
        // fast: two fast windows in a row step up once (2–3 windows end in 4 s, the first
        // may still hold 25 ms frames)
        assert_eq!(res(&run(&mut q, &mut t, 4_000, 10.0)), [0.7]);
        assert_eq!(q.level(), Quality::Low, "never back above Low");
        assert!(
            run(&mut q, &mut t, 30_000, 10.0)
                .iter()
                .all(|s| s.level == Quality::Low)
        );
        assert_eq!(q.step().resolution, 1.0, "full resolution again");
    }

    /// ADR 0076: a phone that started at Low (a slow first load, stored) climbs back one
    /// level per run of fast windows, up to its ceiling, and no further.
    #[test]
    fn climbs_back_up_to_the_ceiling() {
        let mut q = auto(AutoStep::at(Quality::Low), Quality::High, true);
        let mut t = 0;
        // 60 Hz frames: fast. Three 1.5 s windows per level.
        assert_eq!(levels(&run(&mut q, &mut t, 4_600, 16.7)), [Quality::Mobile]);
        assert_eq!(levels(&run(&mut q, &mut t, 4_600, 16.7)), [Quality::Medium]);
        assert_eq!(levels(&run(&mut q, &mut t, 4_600, 16.7)), [Quality::High]);
        assert!(run(&mut q, &mut t, 20_000, 16.7).is_empty(), "the ceiling");
        // not fast enough (25 ms): no climb
        let mut q = auto(AutoStep::at(Quality::Mobile), Quality::High, true);
        assert!(run(&mut q, &mut t, 20_000, 25.0).is_empty());
    }

    /// ADR 0076: single hitches and the first second do not step down.
    #[test]
    fn hitches_and_the_warm_up_do_not_count() {
        let mut q = auto(AutoStep::at(Quality::Mobile), Quality::Mobile, true);
        for (i, t) in (0..6_000u64).step_by(20).enumerate() {
            let ms = if i % 10 == 0 { 400.0 } else { 16.7 };
            assert_eq!(q.on_frame(t, ms, true), None, "hitch at {t}");
        }
        let mut q = AutoQuality::new(AutoStep::at(Quality::Mobile), Quality::Mobile, true);
        // slow while the house loads, then smooth: the window starts after the warm-up
        for t in (0..3_000u64).step_by(20) {
            let ms = if t < 900 { 60.0 } else { 16.7 };
            assert_eq!(q.on_frame(t, ms, true), None, "at {t}");
        }
    }

    /// ADR 0065: a phone that stepped to Low at 0.7 last time starts there; a stored step
    /// above today's pick (a desktop step carried to a phone) starts at the pick.
    #[test]
    fn auto_starts_at_the_stored_step() {
        let low = AutoStep {
            level: Quality::Low,
            resolution: 0.7,
        };
        assert_eq!(auto_start(Quality::Mobile, Some(low)), low);
        assert_eq!(
            auto_start(Quality::Mobile, None),
            AutoStep::at(Quality::Mobile)
        );
        assert_eq!(
            auto_start(Quality::Mobile, Some(AutoStep::at(Quality::Medium))),
            AutoStep::at(Quality::Mobile)
        );
    }

    #[test]
    fn auto_step_round_trips() {
        for s in [
            AutoStep::at(Quality::Medium),
            AutoStep::at(Quality::Mobile),
            AutoStep {
                level: Quality::Low,
                resolution: 0.7,
            },
        ] {
            assert_eq!(AutoStep::parse(&s.as_pair()), Some(s));
        }
        assert_eq!(AutoStep::parse("low@0.2"), None, "below the floor");
        assert_eq!(AutoStep::parse("auto@1"), None);
        assert_eq!(AutoStep::parse("ultra@1"), None);
        assert_eq!(AutoStep::parse("high"), None);
        // a stored step never starts above Auto's own pick
        let stored = AutoStep::at(Quality::High);
        assert_eq!(
            stored.min(AutoStep::at(Quality::Mobile)),
            AutoStep::at(Quality::Mobile)
        );
        let low = AutoStep {
            level: Quality::Low,
            resolution: 0.5,
        };
        assert_eq!(low.min(AutoStep::at(Quality::Mobile)), low);
    }
}
