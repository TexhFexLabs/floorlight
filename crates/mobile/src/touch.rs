//! UIKit touches → egui and the shell (ADR 0071). Swift forwards every `UITouch` with a
//! stable id, its phase and its position in UIKit points; this module maps them exactly
//! as `egui-winit` and `floorlight_ui::app::input` do for winit touches, so the iOS app
//! behaves like the web client on a phone.

use floorlight_ui::{PointerButton, PointerEvent};
use glam::Vec2;

/// The phase of one touch (the C ABI's `uint32_t`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchPhase {
    Began,
    Moved,
    Ended,
    Cancelled,
}

impl TouchPhase {
    /// `0` began, `1` moved, `2` ended, `3` cancelled (`FL_TOUCH_*` in the header).
    pub fn from_raw(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Began),
            1 => Some(Self::Moved),
            2 => Some(Self::Ended),
            3 => Some(Self::Cancelled),
            _ => None,
        }
    }

    fn egui(self) -> egui::TouchPhase {
        match self {
            Self::Began => egui::TouchPhase::Start,
            Self::Moved => egui::TouchPhase::Move,
            Self::Ended => egui::TouchPhase::End,
            Self::Cancelled => egui::TouchPhase::Cancel,
        }
    }
}

/// egui's view of the touches: raw touch events plus a pointer emulated by the first
/// finger (taps on buttons, drags of sliders), like `egui-winit`.
#[derive(Debug, Default)]
pub struct TouchMapper {
    /// The touch that drives the emulated pointer.
    primary: Option<u64>,
}

impl TouchMapper {
    /// Appends the egui events for one touch at `pos` (egui points) to `out`.
    pub fn egui_events(
        &mut self,
        id: u64,
        phase: TouchPhase,
        pos: egui::Pos2,
        out: &mut Vec<egui::Event>,
    ) {
        out.push(egui::Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(id),
            phase: phase.egui(),
            pos,
            force: None,
        });
        if self.primary.is_some_and(|p| p != id) {
            return;
        }
        match phase {
            TouchPhase::Began => {
                self.primary = Some(id);
                out.push(egui::Event::PointerMoved(pos));
                out.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            TouchPhase::Moved => out.push(egui::Event::PointerMoved(pos)),
            TouchPhase::Ended => {
                self.primary = None;
                out.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                });
                // no hover effects after the finger left
                out.push(egui::Event::PointerGone);
            }
            TouchPhase::Cancelled => {
                self.primary = None;
                out.push(egui::Event::PointerGone);
            }
        }
    }

    /// Whether a finger drives the emulated pointer.
    pub fn has_primary(&self) -> bool {
        self.primary.is_some()
    }
}

/// The shell's pointer event for one touch at `pos` (egui points). Ids are offset by one
/// so they never collide with the mouse pointer (0), as in the winit mapping.
pub fn shell_event(id: u64, phase: TouchPhase, pos: Vec2) -> PointerEvent {
    let id = id.wrapping_add(1);
    match phase {
        TouchPhase::Began => PointerEvent::Down {
            id,
            pos,
            button: PointerButton::Touch,
        },
        TouchPhase::Moved => PointerEvent::Move { id, pos },
        TouchPhase::Ended => PointerEvent::Up { id, pos },
        TouchPhase::Cancelled => PointerEvent::Cancel { id },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(events: &[egui::Event]) -> Vec<&'static str> {
        events
            .iter()
            .map(|e| match e {
                egui::Event::Touch { .. } => "touch",
                egui::Event::PointerMoved(_) => "moved",
                egui::Event::PointerButton { pressed: true, .. } => "press",
                egui::Event::PointerButton { pressed: false, .. } => "release",
                egui::Event::PointerGone => "gone",
                _ => "other",
            })
            .collect()
    }

    #[test]
    fn raw_phases_decode_and_reject_unknown_values() {
        assert_eq!(TouchPhase::from_raw(0), Some(TouchPhase::Began));
        assert_eq!(TouchPhase::from_raw(3), Some(TouchPhase::Cancelled));
        assert_eq!(TouchPhase::from_raw(4), None);
    }

    #[test]
    fn a_tap_emulates_press_and_release_of_the_primary_button() {
        let mut m = TouchMapper::default();
        let mut out = Vec::new();
        let p = egui::pos2(10.0, 20.0);
        m.egui_events(7, TouchPhase::Began, p, &mut out);
        assert!(m.has_primary());
        m.egui_events(7, TouchPhase::Ended, p, &mut out);
        assert_eq!(
            kinds(&out),
            ["touch", "moved", "press", "touch", "release", "gone"]
        );
        assert!(!m.has_primary());
    }

    #[test]
    fn a_second_finger_only_sends_touch_events() {
        let mut m = TouchMapper::default();
        let mut out = Vec::new();
        m.egui_events(1, TouchPhase::Began, egui::pos2(0.0, 0.0), &mut out);
        out.clear();
        m.egui_events(2, TouchPhase::Began, egui::pos2(5.0, 5.0), &mut out);
        m.egui_events(2, TouchPhase::Moved, egui::pos2(6.0, 6.0), &mut out);
        m.egui_events(2, TouchPhase::Ended, egui::pos2(6.0, 6.0), &mut out);
        assert_eq!(kinds(&out), ["touch", "touch", "touch"]);
        out.clear();
        m.egui_events(1, TouchPhase::Moved, egui::pos2(1.0, 1.0), &mut out);
        assert_eq!(kinds(&out), ["touch", "moved"]);
    }

    #[test]
    fn a_cancelled_primary_releases_without_a_click() {
        let mut m = TouchMapper::default();
        let mut out = Vec::new();
        m.egui_events(3, TouchPhase::Began, egui::pos2(0.0, 0.0), &mut out);
        out.clear();
        m.egui_events(3, TouchPhase::Cancelled, egui::pos2(0.0, 0.0), &mut out);
        assert_eq!(kinds(&out), ["touch", "gone"]);
        assert!(!m.has_primary());
    }

    #[test]
    fn shell_events_offset_ids_past_the_mouse() {
        let p = Vec2::new(1.0, 2.0);
        assert_eq!(
            shell_event(0, TouchPhase::Began, p),
            PointerEvent::Down {
                id: 1,
                pos: p,
                button: PointerButton::Touch
            }
        );
        assert_eq!(
            shell_event(4, TouchPhase::Moved, p),
            PointerEvent::Move { id: 5, pos: p }
        );
        assert_eq!(
            shell_event(4, TouchPhase::Ended, p),
            PointerEvent::Up { id: 5, pos: p }
        );
        assert_eq!(
            shell_event(4, TouchPhase::Cancelled, p),
            PointerEvent::Cancel { id: 5 }
        );
    }
}
