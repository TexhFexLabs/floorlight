//! The app's lifecycle (ADR 0071). iOS freezes a background app within seconds and kills
//! its sockets; the GPU must not be used in the background.
//! - background: stop drawing (the shell suspends its surface)
//! - foreground: draw again and reconnect the hub link at once instead of waiting for
//!   the liveness timeout to notice the dead socket

/// The scene phase Swift reports (`scenePhase`; the C ABI's `uint32_t`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Active,
    /// Visible but not interactive (app switcher, a system sheet): keep drawing.
    Inactive,
    Background,
}

impl Phase {
    /// `0` active, `1` inactive, `2` background (`FL_PHASE_*` in the header).
    pub fn from_raw(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Active),
            1 => Some(Self::Inactive),
            2 => Some(Self::Background),
            _ => None,
        }
    }
}

/// What the app does on a phase change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Actions {
    /// Stop drawing (shell surface suspended, no frames).
    pub suspend: bool,
    /// Draw again at the current size.
    pub resume: bool,
    /// Reconnect the hub link now (resync with a fresh snapshot).
    pub reconnect: bool,
}

/// Tracks the phase and says what each change means.
#[derive(Debug)]
pub struct Lifecycle {
    phase: Phase,
}

impl Default for Lifecycle {
    fn default() -> Self {
        Self {
            phase: Phase::Active,
        }
    }
}

impl Lifecycle {
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Whether frames may be drawn.
    pub fn may_draw(&self) -> bool {
        self.phase != Phase::Background
    }

    pub fn set(&mut self, next: Phase) -> Actions {
        let was_bg = self.phase == Phase::Background;
        self.phase = next;
        match (was_bg, next == Phase::Background) {
            (false, true) => Actions {
                suspend: true,
                ..Actions::default()
            },
            (true, false) => Actions {
                resume: true,
                reconnect: true,
                ..Actions::default()
            },
            _ => Actions::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_suspends_and_coming_back_reconnects_once() {
        let mut l = Lifecycle::default();
        assert_eq!(l.set(Phase::Inactive), Actions::default());
        let a = l.set(Phase::Background);
        assert!(a.suspend && !a.resume && !a.reconnect);
        assert!(!l.may_draw());
        assert_eq!(l.set(Phase::Background), Actions::default());
        let a = l.set(Phase::Inactive);
        assert!(a.resume && a.reconnect && !a.suspend);
        assert!(l.may_draw());
        assert_eq!(l.set(Phase::Active), Actions::default());
    }

    #[test]
    fn raw_phases() {
        assert_eq!(Phase::from_raw(2), Some(Phase::Background));
        assert_eq!(Phase::from_raw(7), None);
    }
}
