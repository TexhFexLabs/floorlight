//! The shell's kiosk screensaver hooks (1.3, ADR 0067): the orbit follows the kiosk
//! settings, every input restarts its wait, and its steps turn the camera like the demo
//! site's idle turn (ADR 0053).

use super::Shell;
use crate::app::page::Page;
use crate::features::screensaver::Screensaver;

impl Shell {
    /// Keeps the screensaver in step with this kiosk's settings (none outside kiosk mode).
    pub(super) fn saver_arm(&mut self, now_ms: u64) {
        let want = self
            .idle
            .as_ref()
            .filter(|_| self.ui.kiosk)
            .and_then(|m| m.settings().orbit_s);
        if want != self.saver.as_ref().map(|(s, _)| *s) {
            self.saver = want.map(|s| (s, Screensaver::new(s, now_ms)));
            self.saver_wake_at = self.saver.as_ref().map(|(_, s)| s.first_wake());
        }
    }

    /// Any input: the orbit stops and waits for the next quiet spell.
    pub(super) fn saver_input(&mut self, now_ms: u64) {
        self.saver_arm(now_ms);
        if let Some((_, s)) = &mut self.saver {
            self.saver_wake_at = Some(s.input(now_ms));
        }
    }

    /// One step of the orbit (at [`Shell::next_wake_ms`]).
    pub(super) fn saver_step(&mut self, now_ms: u64) {
        let Some((orbit, mut s)) = self.saver.take() else {
            self.saver_wake_at = None;
            return;
        };
        let free = self.editor.is_none()
            && self.ui.page == Page::Scene3d
            && self.ui.panel.is_none()
            && self.ui.room.is_none()
            && !self.ui.palette.open
            && !self.state.camera.is_moving();
        let on = self
            .idle
            .as_ref()
            .is_none_or(|m| m.power() == crate::kiosk::Power::Active);
        let step = s.advance(now_ms, free, on);
        self.saver = Some((orbit, s));
        self.saver_wake_at = step.wake_at;
        if step.turn_deg != 0.0 && self.state.camera.spin(step.turn_deg) {
            self.request_redraw();
        }
    }
}
