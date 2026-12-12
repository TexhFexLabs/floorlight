//! Kiosk idle and night behaviour (P6.3.2, ADR 0029): after `idle_home_s` without input
//! the view returns home, after `dim_s` the screen dims, in the night window it goes off.
//! The first touch on a dimmed or dark screen only wakes it. Sans-io: the caller passes a
//! monotonic clock and the local time of day; it applies the effects (camera, power).

use crate::app::settings::KioskSettings;

const DAY_MS: u64 = 86_400_000;

/// The screen's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Active,
    Dim,
    Off,
}

/// What the shell must do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KioskEffect {
    GoHome,
    SetPower(Power),
}

/// Whether `minute` (after local midnight) is inside `night` (start inclusive, end
/// exclusive, across midnight when start > end).
pub fn in_night(night: Option<(u16, u16)>, minute: u16) -> bool {
    match night {
        None => false,
        Some((a, b)) if a < b => (a..b).contains(&minute),
        Some((a, b)) => minute >= a || minute < b,
    }
}

/// Milliseconds from `day_ms` (ms after local midnight) to the next `minute`.
fn ms_until(day_ms: u64, minute: u16) -> u64 {
    let at = u64::from(minute) * 60_000;
    if at > day_ms {
        at - day_ms
    } else {
        at + DAY_MS - day_ms
    }
}

#[derive(Clone, Debug)]
pub struct IdleMachine {
    s: KioskSettings,
    last_input_ms: u64,
    homed: bool,
    power: Power,
    /// When [`IdleMachine::tick`] must run next (monotonic ms).
    deadline: Option<u64>,
}

impl IdleMachine {
    pub fn new(s: KioskSettings, now_ms: u64, day_ms: u64) -> Self {
        let mut m = Self {
            s,
            last_input_ms: now_ms,
            homed: false,
            power: Power::Active,
            deadline: None,
        };
        m.plan(now_ms, day_ms);
        m
    }

    pub fn power(&self) -> Power {
        self.power
    }

    pub fn settings(&self) -> KioskSettings {
        self.s
    }

    /// New timings (the settings changed).
    pub fn set_settings(&mut self, s: KioskSettings, now_ms: u64, day_ms: u64) {
        self.s = s;
        self.plan(now_ms, day_ms);
    }

    /// Any pointer or key input. Returns `true` when it only woke the screen (the caller
    /// drops it: a touch on a dark screen never toggles a lamp).
    pub fn on_input(&mut self, now_ms: u64, day_ms: u64, effects: &mut Vec<KioskEffect>) -> bool {
        self.last_input_ms = now_ms;
        self.homed = false;
        let woke = self.power != Power::Active;
        if woke {
            self.power = Power::Active;
            effects.push(KioskEffect::SetPower(Power::Active));
        }
        self.plan(now_ms, day_ms);
        woke
    }

    /// Runs the timers (call at [`IdleMachine::next_deadline_ms`] or later).
    pub fn tick(&mut self, now_ms: u64, day_ms: u64, effects: &mut Vec<KioskEffect>) {
        let idle = now_ms.saturating_sub(self.last_input_ms);
        if !self.homed && idle >= u64::from(self.s.idle_home_s) * 1000 {
            self.homed = true;
            effects.push(KioskEffect::GoHome);
        }
        let night = in_night(self.s.night, (day_ms / 60_000) as u16);
        let idle_dim = idle >= u64::from(self.s.dim_s) * 1000;
        // at night the dim step turns the screen off; input alone makes it active again
        let want = match (idle_dim, night) {
            (true, true) => Some(Power::Off),
            (true, false) => Some(Power::Dim),
            (false, _) => None,
        };
        if let Some(w) = want
            && w != self.power
        {
            self.power = w;
            effects.push(KioskEffect::SetPower(w));
        }
        self.plan(now_ms, day_ms);
    }

    /// When the next transition is due (monotonic ms); `None`: nothing pending.
    pub fn next_deadline_ms(&self) -> Option<u64> {
        self.deadline
    }

    fn plan(&mut self, now_ms: u64, day_ms: u64) {
        let home = (!self.homed).then(|| self.last_input_ms + u64::from(self.s.idle_home_s) * 1000);
        let power = if self.power == Power::Active {
            Some(self.last_input_ms + u64::from(self.s.dim_s) * 1000)
        } else {
            // dimmed: the night's start turns it off; off: the night's end dims it
            self.s.night.map(|(a, b)| {
                let edge = if self.power == Power::Dim { a } else { b };
                now_ms + ms_until(day_ms, edge)
            })
        };
        self.deadline = match (home, power) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOON: u64 = 12 * 3_600_000;

    fn s(night: Option<(u16, u16)>) -> KioskSettings {
        KioskSettings {
            idle_home_s: 120,
            dim_s: 300,
            dim_level: 0.2,
            night,
            orbit_s: None,
        }
    }

    fn run(m: &mut IdleMachine, now: u64, day: u64) -> Vec<KioskEffect> {
        let mut e = Vec::new();
        m.tick(now, day, &mut e);
        e
    }

    #[test]
    fn home_after_two_minutes() {
        let mut m = IdleMachine::new(s(None), 0, NOON);
        assert_eq!(m.next_deadline_ms(), Some(120_000));
        assert!(run(&mut m, 119_999, NOON).is_empty());
        assert_eq!(run(&mut m, 120_000, NOON), [KioskEffect::GoHome]);
        assert!(run(&mut m, 121_000, NOON).is_empty(), "once");
    }

    #[test]
    fn dim_after_five_minutes_and_input_restores() {
        let mut m = IdleMachine::new(s(None), 0, NOON);
        run(&mut m, 120_000, NOON);
        assert_eq!(m.next_deadline_ms(), Some(300_000));
        assert_eq!(
            run(&mut m, 300_000, NOON),
            [KioskEffect::SetPower(Power::Dim)]
        );
        assert_eq!(
            m.next_deadline_ms(),
            None,
            "dimmed without a night: nothing pending"
        );
        let mut e = Vec::new();
        assert!(m.on_input(400_000, NOON, &mut e), "the touch only wakes");
        assert_eq!(e, [KioskEffect::SetPower(Power::Active)]);
        let mut e = Vec::new();
        assert!(!m.on_input(401_000, NOON, &mut e));
        assert!(e.is_empty());
    }

    #[test]
    fn night_window_wraps_midnight() {
        let n = Some((22 * 60, 6 * 60));
        assert!(in_night(n, 23 * 60 + 30));
        assert!(in_night(n, 5 * 60 + 59));
        assert!(!in_night(n, 6 * 60));
        assert!(in_night(n, 22 * 60));
        assert!(!in_night(n, 21 * 60 + 59));
        assert!(in_night(Some((60, 120)), 90));
        assert!(!in_night(None, 0));
    }

    #[test]
    fn off_in_night_and_touch_wakes_without_action() {
        let late = 23 * 3_600_000;
        let mut m = IdleMachine::new(s(Some((22 * 60, 6 * 60))), 0, late);
        run(&mut m, 120_000, late);
        assert_eq!(
            run(&mut m, 300_000, late),
            [KioskEffect::SetPower(Power::Off)]
        );
        let mut e = Vec::new();
        assert!(m.on_input(310_000, late, &mut e));
        assert_eq!(e, [KioskEffect::SetPower(Power::Active)]);
        assert_eq!(m.power(), Power::Active);
    }

    #[test]
    fn dimmed_screen_turns_off_at_night_start_and_dims_at_its_end() {
        let evening = 21 * 3_600_000 + 50 * 60_000; // 21:50
        let mut m = IdleMachine::new(s(Some((22 * 60, 6 * 60))), 0, evening);
        run(&mut m, 120_000, evening + 120_000);
        run(&mut m, 300_000, evening + 300_000); // 21:55, dimmed
        assert_eq!(m.power(), Power::Dim);
        // 5 minutes later the night starts
        assert_eq!(m.next_deadline_ms(), Some(300_000 + 5 * 60_000));
        assert_eq!(
            run(&mut m, 600_000, 22 * 3_600_000),
            [KioskEffect::SetPower(Power::Off)]
        );
        // 8 hours later the night ends: dimmed again
        let end = 600_000 + 8 * 3_600_000;
        assert_eq!(m.next_deadline_ms(), Some(end));
        assert_eq!(
            run(&mut m, end, 6 * 3_600_000),
            [KioskEffect::SetPower(Power::Dim)]
        );
    }
}
