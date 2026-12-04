//! Attract mode for the static browser demo (ADR 0053): the house turns slowly after a few
//! seconds without input, and `?tour` plays a fixed tour (a full turn, a flight into the room
//! with the most lamps, its lamps off and on again, the heatmap, back home) for recordings.
//!
//! Sans-io: [`Showcase::advance`] takes the time and says how far to turn and which cues
//! fire; the shell applies them. No allocation per frame. Input stops the tour for good and
//! pauses the idle turn until the page is idle again.

/// What the shell does at a cue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    /// Fly to the home view.
    Home,
    /// Fly into the room with the most lamps.
    FocusRoom,
    /// Toggle the `n`-th lamp of that room.
    ToggleLamp(u8),
    /// Heatmap (temperature) on or off.
    Heatmap(bool),
}

/// Idle turn or tour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Idle,
    Tour,
}

/// The house turns after this long without input.
pub const IDLE_AFTER_MS: u64 = 6_000;
/// Idle turn speed: a full turn in 90 s, calm enough to read the tags.
pub const IDLE_DEG_PER_S: f32 = 4.0;
/// Frame interval while turning (30 FPS, like a spinning fan, P7.1.2).
pub const FRAME_MS: u64 = 33;
/// One tour loop.
pub const TOUR_MS: u64 = 26_000;

/// The tour: when each cue fires (ms into the loop).
const TOUR_CUES: [(u64, Cue); 10] = [
    (0, Cue::Home),
    (9_000, Cue::FocusRoom),
    (11_000, Cue::ToggleLamp(0)),
    (11_700, Cue::ToggleLamp(1)),
    (13_200, Cue::ToggleLamp(0)),
    (13_900, Cue::ToggleLamp(1)),
    (15_500, Cue::Home),
    (16_500, Cue::Heatmap(true)),
    (22_500, Cue::Heatmap(false)),
    (24_000, Cue::Home),
];

/// Turn speed (degrees per second) at `t` ms into the tour: a full turn first, a slow turn
/// under the heatmap, still otherwise (flights and toggles).
fn tour_turn(t: u64) -> f32 {
    match t {
        600..8_600 => 45.0,
        17_000..22_000 => 12.0,
        _ => 0.0,
    }
}

/// Turns and cues for one step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Step {
    /// Degrees to add to the camera's yaw.
    pub turn_deg: f32,
    /// When to call [`Showcase::advance`] next.
    pub wake_at: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct Showcase {
    mode: Mode,
    /// The tour started here; the idle turn counts from here.
    since_ms: u64,
    last_ms: u64,
    /// Input stopped the tour.
    stopped: bool,
    /// The tour's first step ran.
    started: bool,
}

impl Showcase {
    pub fn new(mode: Mode, now_ms: u64) -> Self {
        Self {
            mode,
            since_ms: now_ms,
            last_ms: now_ms,
            stopped: false,
            started: false,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The first wake-up.
    pub fn first_wake(&self) -> u64 {
        match self.mode {
            Mode::Idle => self.since_ms + IDLE_AFTER_MS,
            Mode::Tour => self.since_ms,
        }
    }

    /// The user touched, clicked, scrolled or typed: the tour ends, the idle turn waits for
    /// the next quiet spell. Returns the next wake-up.
    pub fn input(&mut self, now_ms: u64) -> Option<u64> {
        match self.mode {
            Mode::Tour => {
                self.stopped = true;
                None
            }
            Mode::Idle => {
                self.since_ms = now_ms;
                self.last_ms = now_ms;
                Some(now_ms + IDLE_AFTER_MS)
            }
        }
    }

    /// Advances to `now_ms`. `free` is false while the scene is busy (another page, a panel,
    /// the editor, a camera flight): the idle turn then waits, the tour keeps its clock but
    /// does not turn. Fires the cues due since the last call through `cue`.
    pub fn advance(&mut self, now_ms: u64, free: bool, mut cue: impl FnMut(Cue)) -> Step {
        let dt_s = now_ms.saturating_sub(self.last_ms) as f32 / 1000.0;
        let prev = self.last_ms;
        self.last_ms = now_ms;
        match self.mode {
            Mode::Idle => {
                if !free {
                    // try again once the scene is free
                    self.since_ms = now_ms;
                    return Step {
                        turn_deg: 0.0,
                        wake_at: Some(now_ms + IDLE_AFTER_MS),
                    };
                }
                let start = self.since_ms + IDLE_AFTER_MS;
                if now_ms < start {
                    return Step {
                        turn_deg: 0.0,
                        wake_at: Some(start),
                    };
                }
                // only the time past the start turns
                let from = prev.max(start);
                Step {
                    turn_deg: IDLE_DEG_PER_S * now_ms.saturating_sub(from) as f32 / 1000.0,
                    wake_at: Some(now_ms + FRAME_MS),
                }
            }
            Mode::Tour => {
                if self.stopped {
                    return Step::default();
                }
                let t0 = prev.saturating_sub(self.since_ms);
                let t1 = now_ms.saturating_sub(self.since_ms);
                let first = !self.started;
                self.started = true;
                // cues in (t0, t1] on the looping timeline, and the one at 0 on the first call
                let (k0, k1) = (t0 / TOUR_MS, t1 / TOUR_MS);
                for (at, c) in TOUR_CUES {
                    let hit = |k: u64| {
                        let abs = k * TOUR_MS + at;
                        abs > t0 && abs <= t1
                    };
                    if (first && at == 0) || hit(k0) || (k1 != k0 && hit(k1)) {
                        cue(c);
                    }
                }
                let turn = if free { tour_turn(t1 % TOUR_MS) } else { 0.0 };
                Step {
                    turn_deg: turn * dt_s,
                    wake_at: Some(now_ms + FRAME_MS),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(s: &mut Showcase, from: u64, to: u64, free: bool) -> (f32, Vec<Cue>) {
        let (mut turn, mut cues) = (0.0, Vec::new());
        let mut t = from;
        while t <= to {
            turn += s.advance(t, free, |c| cues.push(c)).turn_deg;
            t += FRAME_MS;
        }
        (turn, cues)
    }

    #[test]
    fn idle_turn_starts_after_a_quiet_spell_and_pauses_on_input() {
        let mut s = Showcase::new(Mode::Idle, 0);
        assert_eq!(s.first_wake(), IDLE_AFTER_MS);
        let (turn, cues) = run(&mut s, 0, IDLE_AFTER_MS - 1, true);
        assert_eq!(turn, 0.0, "still before the quiet spell");
        assert!(cues.is_empty());
        let (turn, _) = run(&mut s, IDLE_AFTER_MS, IDLE_AFTER_MS + 10_000, true);
        assert!((turn - 40.0).abs() < 1.0, "4°/s for 10 s: {turn}");
        // a tap pauses it for another quiet spell
        let wake = s.input(20_000);
        assert_eq!(wake, Some(20_000 + IDLE_AFTER_MS));
        let (turn, _) = run(&mut s, 20_000, 20_000 + IDLE_AFTER_MS - 1, true);
        assert_eq!(turn, 0.0);
    }

    #[test]
    fn idle_turn_waits_while_the_scene_is_busy() {
        let mut s = Showcase::new(Mode::Idle, 0);
        let (turn, _) = run(&mut s, IDLE_AFTER_MS, IDLE_AFTER_MS + 3_000, false);
        assert_eq!(turn, 0.0, "a panel or another page is open");
    }

    #[test]
    fn tour_turns_once_flies_toggles_and_loops() {
        let mut s = Showcase::new(Mode::Tour, 1_000);
        let (turn, cues) = run(&mut s, 1_000, 1_000 + TOUR_MS - 1, true);
        // a full turn (8 s at 45°/s), then 5 s at 12°/s under the heatmap
        assert!((turn - 420.0).abs() < 3.0, "{turn}");
        assert_eq!(
            cues,
            vec![
                Cue::Home,
                Cue::FocusRoom,
                Cue::ToggleLamp(0),
                Cue::ToggleLamp(1),
                Cue::ToggleLamp(0),
                Cue::ToggleLamp(1),
                Cue::Home,
                Cue::Heatmap(true),
                Cue::Heatmap(false),
                Cue::Home,
            ]
        );
        // every lamp ends as it started, the heatmap ends off
        let (_, again) = run(&mut s, 1_000 + TOUR_MS, 1_000 + 2 * TOUR_MS - 1, true);
        assert_eq!(again.len(), cues.len(), "it loops: {again:?}");
    }

    #[test]
    fn input_ends_the_tour() {
        let mut s = Showcase::new(Mode::Tour, 0);
        let _ = run(&mut s, 0, 3_000, true);
        assert_eq!(s.input(3_000), None);
        let (turn, cues) = run(&mut s, 3_033, 30_000, true);
        assert_eq!((turn, cues.len()), (0.0, 0));
    }
}
