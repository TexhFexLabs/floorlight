//! The kiosk screensaver orbit (1.3, ADR 0067): after `orbit_s` without input in kiosk mode
//! the house turns slowly, like the demo site's idle turn (ADR 0053, the same speed and
//! frame interval). Input stops it; it waits while the scene is busy (another page, a
//! panel, the editor, a camera flight) and never runs on a dimmed or dark screen, so the
//! dim and night rules stay as they are. Frames only while it turns (idle = 0 frames
//! otherwise).
//!
//! Sans-io: the caller passes the monotonic clock and applies the turn.

use crate::showcase::{FRAME_MS, IDLE_DEG_PER_S, Step};

/// The shortest idle time before the orbit, seconds (a shorter one would fight the user).
pub const MIN_ORBIT_S: u32 = 10;
/// The longest, seconds.
pub const MAX_ORBIT_S: u32 = 3_600;

/// Whether `s` is a valid orbit delay.
pub fn valid_orbit_s(s: u32) -> bool {
    (MIN_ORBIT_S..=MAX_ORBIT_S).contains(&s)
}

/// The screensaver's clock.
#[derive(Clone, Debug, PartialEq)]
pub struct Screensaver {
    after_ms: u64,
    /// Input (or a busy scene) last here.
    since_ms: u64,
    last_ms: u64,
}

impl Screensaver {
    /// A screensaver that starts `orbit_s` after `now_ms`.
    pub fn new(orbit_s: u32, now_ms: u64) -> Self {
        Self {
            after_ms: u64::from(orbit_s.clamp(MIN_ORBIT_S, MAX_ORBIT_S)) * 1000,
            since_ms: now_ms,
            last_ms: now_ms,
        }
    }

    /// When it first wants to run.
    pub fn first_wake(&self) -> u64 {
        self.since_ms + self.after_ms
    }

    /// Any input: the orbit stops and waits for the next quiet spell. Returns the next
    /// wake-up.
    pub fn input(&mut self, now_ms: u64) -> u64 {
        self.since_ms = now_ms;
        self.last_ms = now_ms;
        self.first_wake()
    }

    /// Advances to `now_ms`. `free`: the 3D view shows nothing else; `screen_on`: the
    /// kiosk screen is fully on (dimmed or dark screens never turn). A busy scene restarts
    /// the wait; a screen that is not on sleeps until the next input.
    pub fn advance(&mut self, now_ms: u64, free: bool, screen_on: bool) -> Step {
        let prev = self.last_ms;
        self.last_ms = now_ms;
        if !screen_on {
            return Step::default();
        }
        if !free {
            self.since_ms = now_ms;
            return Step {
                turn_deg: 0.0,
                wake_at: Some(self.first_wake()),
            };
        }
        let start = self.first_wake();
        if now_ms < start {
            return Step {
                turn_deg: 0.0,
                wake_at: Some(start),
            };
        }
        let from = prev.max(start);
        Step {
            turn_deg: IDLE_DEG_PER_S * now_ms.saturating_sub(from) as f32 / 1000.0,
            wake_at: Some(now_ms + FRAME_MS),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &mut Screensaver, from: u64, to: u64, free: bool, on: bool) -> (f32, usize) {
        let (mut turn, mut frames) = (0.0, 0);
        let mut t = from;
        while t <= to {
            let step = s.advance(t, free, on);
            turn += step.turn_deg;
            frames += usize::from(step.turn_deg > 0.0);
            t += FRAME_MS;
        }
        (turn, frames)
    }

    #[test]
    fn it_turns_only_after_the_idle_time() {
        let mut s = Screensaver::new(60, 0);
        assert_eq!(s.first_wake(), 60_000);
        assert_eq!(s.advance(30_000, true, true).wake_at, Some(60_000));
        let (turn, _) = run(&mut s, 30_000, 59_999, true, true);
        assert_eq!(turn, 0.0);
        let (turn, frames) = run(&mut s, 60_000, 70_000, true, true);
        assert!((turn - 40.0).abs() < 0.5, "4°/s for 10 s, got {turn}");
        assert!(frames > 250, "about 30 frames per second");
    }

    #[test]
    fn input_stops_it_until_the_next_quiet_spell() {
        let mut s = Screensaver::new(10, 0);
        run(&mut s, 10_000, 12_000, true, true);
        assert_eq!(s.input(12_500), 22_500);
        assert_eq!(s.advance(13_000, true, true).turn_deg, 0.0);
        assert_eq!(s.advance(13_000, true, true).wake_at, Some(22_500));
    }

    #[test]
    fn a_busy_scene_restarts_the_wait() {
        let mut s = Screensaver::new(10, 0);
        let step = s.advance(10_000, false, true);
        assert_eq!((step.turn_deg, step.wake_at), (0.0, Some(20_000)));
    }

    #[test]
    fn a_dim_or_dark_screen_never_turns_and_draws_no_frames() {
        let mut s = Screensaver::new(10, 0);
        let step = s.advance(15_000, true, false);
        assert_eq!(step, Step::default(), "no turn, no wake-up until input");
        // the wake touch restarts the wait; no jump for the dark time
        s.input(20_000);
        let (turn, _) = run(&mut s, 30_000, 30_000, true, true);
        assert_eq!(turn, 0.0);
    }

    #[test]
    fn delays_are_bounded() {
        assert!(!valid_orbit_s(5) && valid_orbit_s(10) && valid_orbit_s(3_600));
        assert!(!valid_orbit_s(3_601));
        assert_eq!(Screensaver::new(1, 0).first_wake(), 10_000);
    }
}
