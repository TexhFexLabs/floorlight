//! Pointer and touch input → camera gestures and taps (SPEC §8.5, ADR 0020).
//!
//! - one pointer (primary button or one finger): drag = orbit
//! - secondary or middle button, or two fingers: drag = pan; two-finger spread = zoom
//! - wheel: zoom by 1.1^delta
//! - a press that moves less than 8 logical px is a tap (or a long press after 400 ms)
//! - a right click that moves less than 8 logical px is a long press (detail panel)

use glam::Vec2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Primary,
    Secondary,
    Middle,
    Touch,
}

/// Platform-neutral pointer input in logical pixels (origin top-left).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerEvent {
    Down {
        id: u64,
        pos: Vec2,
        button: PointerButton,
    },
    Move {
        id: u64,
        pos: Vec2,
    },
    Up {
        id: u64,
        pos: Vec2,
    },
    /// Wheel steps; positive zooms in.
    Wheel {
        delta: f32,
        pos: Vec2,
    },
    Cancel {
        id: u64,
    },
}

/// Direction of a one-finger horizontal swipe (P4.4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwipeDir {
    /// Right-to-left (next server).
    Left,
    /// Left-to-right (previous server).
    Right,
}

/// Minimum horizontal travel (logical px) for a swipe.
pub const SWIPE_MIN_PX: f32 = 80.0;

/// Returns `Some` if the drag from `start` to `end` is at least [`SWIPE_MIN_PX`] and
/// mostly horizontal (`|dx| >= 1.5 * |dy|`).
pub fn horizontal_swipe(start: Vec2, end: Vec2) -> Option<SwipeDir> {
    let d = end - start;
    if d.x.abs() >= SWIPE_MIN_PX && d.x.abs() >= 1.5 * d.y.abs() {
        Some(if d.x < 0.0 {
            SwipeDir::Left
        } else {
            SwipeDir::Right
        })
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    Tap(Vec2),
    /// Open the detail panel: a long press, or a right click without a drag.
    LongPress(Vec2),
    DoubleTap(Vec2),
    /// Pixel delta since the last event.
    Orbit(Vec2),
    /// Pixel delta since the last event.
    Pan(Vec2),
    /// `factor > 1` zooms in.
    Zoom {
        factor: f32,
        center: Vec2,
    },
    /// A one-finger horizontal swipe (≥ 80 px, mostly horizontal; P4.4.3).
    Swipe(SwipeDir),
    /// A drag ended (start inertia).
    Release,
}

#[derive(Clone, Copy, Debug)]
struct Touch {
    id: u64,
    pos: Vec2,
}

#[derive(Clone, Copy, Debug)]
enum Mode {
    Idle,
    Pressed {
        id: u64,
        button: PointerButton,
        start: Vec2,
        at_ms: u64,
        long_fired: bool,
    },
    Orbit {
        id: u64,
        start: Vec2,
        last: Vec2,
    },
    Pan {
        id: u64,
        last: Vec2,
    },
    Two {
        a: Touch,
        b: Touch,
    },
    /// A gesture ended; ignore the rest until every pointer is up.
    Done,
}

const MAX_POINTERS: usize = 4;

/// Turns pointer events into [`Gesture`]s. Allocation-free; the caller owns the output.
#[derive(Debug)]
pub struct GestureRecognizer {
    mode: Mode,
    down: [Option<u64>; MAX_POINTERS],
    last_tap: Option<(Vec2, u64)>,
}

impl Default for GestureRecognizer {
    fn default() -> Self {
        Self::new()
    }
}

fn taps(button: PointerButton) -> bool {
    matches!(button, PointerButton::Primary | PointerButton::Touch)
}

impl GestureRecognizer {
    /// Movement below this (logical px) still counts as a tap.
    pub const TAP_SLOP_PX: f32 = 8.0;
    pub const LONG_PRESS_MS: u64 = 400;
    pub const DOUBLE_TAP_MS: u64 = 300;

    pub fn new() -> Self {
        Self {
            mode: Mode::Idle,
            down: [None; MAX_POINTERS],
            last_tap: None,
        }
    }

    fn is_down(&self, id: u64) -> bool {
        self.down.contains(&Some(id))
    }

    fn any_down(&self) -> bool {
        self.down.iter().any(Option::is_some)
    }

    fn mark(&mut self, id: u64, down: bool) {
        if down {
            if !self.is_down(id)
                && let Some(slot) = self.down.iter_mut().find(|s| s.is_none())
            {
                *slot = Some(id);
            }
        } else {
            for slot in &mut self.down {
                if *slot == Some(id) {
                    *slot = None;
                }
            }
        }
    }

    /// When `poll` must run next (a pending long press), if ever.
    pub fn next_poll_ms(&self) -> Option<u64> {
        match self.mode {
            Mode::Pressed {
                at_ms,
                long_fired: false,
                button,
                ..
            } if taps(button) => Some(at_ms + Self::LONG_PRESS_MS),
            _ => None,
        }
    }

    /// Emits a long press once the press has been held long enough.
    pub fn poll(&mut self, now_ms: u64, out: &mut Vec<Gesture>) {
        if let Mode::Pressed {
            start,
            at_ms,
            long_fired,
            button,
            ..
        } = &mut self.mode
            && !*long_fired
            && taps(*button)
            && now_ms.saturating_sub(*at_ms) >= Self::LONG_PRESS_MS
        {
            *long_fired = true;
            out.push(Gesture::LongPress(*start));
        }
    }

    pub fn on_pointer(&mut self, ev: PointerEvent, now_ms: u64, out: &mut Vec<Gesture>) {
        match ev {
            PointerEvent::Wheel { delta, pos } => out.push(Gesture::Zoom {
                factor: 1.1f32.powf(delta),
                center: pos,
            }),
            PointerEvent::Down { id, pos, button } => {
                self.mark(id, true);
                self.mode = match self.mode {
                    Mode::Idle => Mode::Pressed {
                        id,
                        button,
                        start: pos,
                        at_ms: now_ms,
                        long_fired: false,
                    },
                    Mode::Pressed {
                        id: first,
                        start,
                        button: PointerButton::Touch,
                        ..
                    } if button == PointerButton::Touch => Mode::Two {
                        a: Touch {
                            id: first,
                            pos: start,
                        },
                        b: Touch { id, pos },
                    },
                    Mode::Orbit {
                        id: first, last, ..
                    } if button == PointerButton::Touch => Mode::Two {
                        a: Touch {
                            id: first,
                            pos: last,
                        },
                        b: Touch { id, pos },
                    },
                    other => other,
                };
            }
            PointerEvent::Move { id, pos } => {
                if !self.is_down(id) {
                    return;
                }
                match &mut self.mode {
                    Mode::Pressed {
                        id: pid,
                        button,
                        start,
                        ..
                    } if *pid == id => {
                        if pos.distance(*start) > Self::TAP_SLOP_PX {
                            let origin = *start;
                            let delta = pos - origin;
                            if taps(*button) {
                                out.push(Gesture::Orbit(delta));
                                self.mode = Mode::Orbit {
                                    id,
                                    start: origin,
                                    last: pos,
                                };
                            } else {
                                out.push(Gesture::Pan(delta));
                                self.mode = Mode::Pan { id, last: pos };
                            }
                        }
                    }
                    Mode::Orbit { id: pid, last, .. } if *pid == id => {
                        out.push(Gesture::Orbit(pos - *last));
                        *last = pos;
                    }
                    Mode::Pan { id: pid, last } if *pid == id => {
                        out.push(Gesture::Pan(pos - *last));
                        *last = pos;
                    }
                    Mode::Two { a, b } => {
                        let (old_c, old_d) = ((a.pos + b.pos) * 0.5, a.pos.distance(b.pos));
                        if a.id == id {
                            a.pos = pos;
                        } else if b.id == id {
                            b.pos = pos;
                        } else {
                            return;
                        }
                        let (c, d) = ((a.pos + b.pos) * 0.5, a.pos.distance(b.pos));
                        if old_d > 1e-3 && (d - old_d).abs() > 1e-3 {
                            out.push(Gesture::Zoom {
                                factor: d / old_d,
                                center: c,
                            });
                        }
                        if c != old_c {
                            out.push(Gesture::Pan(c - old_c));
                        }
                    }
                    _ => {}
                }
            }
            PointerEvent::Up { id, pos } => {
                if !self.is_down(id) {
                    return;
                }
                self.mark(id, false);
                match self.mode {
                    Mode::Pressed {
                        id: pid,
                        button,
                        start,
                        long_fired,
                        ..
                    } if pid == id => {
                        // a right click (no drag) opens the detail panel, like a long press
                        if button == PointerButton::Secondary {
                            out.push(Gesture::LongPress(start));
                        }
                        if !long_fired && taps(button) {
                            match self.last_tap {
                                Some((p, t))
                                    if now_ms.saturating_sub(t) <= Self::DOUBLE_TAP_MS
                                        && p.distance(start) <= 2.0 * Self::TAP_SLOP_PX =>
                                {
                                    out.push(Gesture::DoubleTap(start));
                                    self.last_tap = None;
                                }
                                _ => {
                                    out.push(Gesture::Tap(start));
                                    self.last_tap = Some((start, now_ms));
                                }
                            }
                        }
                        self.mode = Mode::Idle;
                    }
                    Mode::Orbit { id: pid, start, .. } if pid == id => {
                        if let Some(dir) = horizontal_swipe(start, pos) {
                            out.push(Gesture::Swipe(dir));
                        }
                        out.push(Gesture::Release);
                        self.mode = Mode::Idle;
                    }
                    Mode::Pan { id: pid, .. } if pid == id => {
                        out.push(Gesture::Release);
                        self.mode = Mode::Idle;
                    }
                    Mode::Two { a, b } if a.id == id || b.id == id => {
                        out.push(Gesture::Release);
                        self.mode = Mode::Done;
                    }
                    _ => {}
                }
                if !self.any_down() {
                    self.mode = Mode::Idle;
                }
            }
            PointerEvent::Cancel { id } => {
                if !self.is_down(id) {
                    return;
                }
                self.mark(id, false);
                match self.mode {
                    Mode::Orbit { id: pid, .. } | Mode::Pan { id: pid, .. } if pid == id => {
                        out.push(Gesture::Release)
                    }
                    Mode::Two { a, b } if a.id == id || b.id == id => out.push(Gesture::Release),
                    _ => {}
                }
                self.mode = if self.any_down() {
                    Mode::Done
                } else {
                    Mode::Idle
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    fn run(events: &[(PointerEvent, u64)]) -> Vec<Gesture> {
        let mut g = GestureRecognizer::new();
        let mut out = Vec::new();
        for (e, t) in events {
            g.poll(*t, &mut out);
            g.on_pointer(*e, *t, &mut out);
        }
        out
    }

    fn down(id: u64, x: f32, y: f32, button: PointerButton) -> PointerEvent {
        PointerEvent::Down {
            id,
            pos: v(x, y),
            button,
        }
    }

    #[test]
    fn small_move_is_tap() {
        let out = run(&[
            (down(1, 100.0, 100.0, PointerButton::Primary), 0),
            (
                PointerEvent::Move {
                    id: 1,
                    pos: v(107.0, 100.0),
                },
                50,
            ),
            (
                PointerEvent::Up {
                    id: 1,
                    pos: v(107.0, 100.0),
                },
                100,
            ),
        ]);
        assert_eq!(out, vec![Gesture::Tap(v(100.0, 100.0))]);
    }

    #[test]
    fn move_9px_is_orbit_not_tap() {
        let out = run(&[
            (down(1, 100.0, 100.0, PointerButton::Primary), 0),
            (
                PointerEvent::Move {
                    id: 1,
                    pos: v(109.0, 100.0),
                },
                50,
            ),
            (
                PointerEvent::Move {
                    id: 1,
                    pos: v(119.0, 105.0),
                },
                66,
            ),
            (
                PointerEvent::Up {
                    id: 1,
                    pos: v(119.0, 105.0),
                },
                100,
            ),
        ]);
        assert_eq!(
            out,
            vec![
                Gesture::Orbit(v(9.0, 0.0)),
                Gesture::Orbit(v(10.0, 5.0)),
                Gesture::Release
            ]
        );
    }

    #[test]
    fn hold_400ms_is_long_press() {
        let mut g = GestureRecognizer::new();
        let mut out = Vec::new();
        g.on_pointer(down(1, 50.0, 60.0, PointerButton::Touch), 0, &mut out);
        g.poll(399, &mut out);
        assert!(out.is_empty());
        g.poll(400, &mut out);
        assert_eq!(out, vec![Gesture::LongPress(v(50.0, 60.0))]);
        g.poll(900, &mut out);
        g.on_pointer(
            PointerEvent::Up {
                id: 1,
                pos: v(50.0, 60.0),
            },
            1000,
            &mut out,
        );
        assert_eq!(out.len(), 1, "no tap after a long press, and it fires once");
    }

    #[test]
    fn two_quick_taps_are_a_double_tap() {
        let out = run(&[
            (down(1, 10.0, 10.0, PointerButton::Touch), 0),
            (
                PointerEvent::Up {
                    id: 1,
                    pos: v(10.0, 10.0),
                },
                80,
            ),
            (down(2, 12.0, 11.0, PointerButton::Touch), 200),
            (
                PointerEvent::Up {
                    id: 2,
                    pos: v(12.0, 11.0),
                },
                260,
            ),
        ]);
        assert_eq!(
            out,
            vec![
                Gesture::Tap(v(10.0, 10.0)),
                Gesture::DoubleTap(v(12.0, 11.0))
            ]
        );
    }

    #[test]
    fn slow_second_tap_is_a_tap() {
        let out = run(&[
            (down(1, 10.0, 10.0, PointerButton::Touch), 0),
            (
                PointerEvent::Up {
                    id: 1,
                    pos: v(10.0, 10.0),
                },
                80,
            ),
            (down(2, 10.0, 10.0, PointerButton::Touch), 600),
            (
                PointerEvent::Up {
                    id: 2,
                    pos: v(10.0, 10.0),
                },
                650,
            ),
        ]);
        assert_eq!(
            out,
            vec![Gesture::Tap(v(10.0, 10.0)), Gesture::Tap(v(10.0, 10.0))]
        );
    }

    #[test]
    fn two_touches_pinch_is_zoom() {
        let out = run(&[
            (down(1, 100.0, 100.0, PointerButton::Touch), 0),
            (down(2, 200.0, 100.0, PointerButton::Touch), 10),
            (
                PointerEvent::Move {
                    id: 2,
                    pos: v(300.0, 100.0),
                },
                30,
            ),
            (
                PointerEvent::Up {
                    id: 2,
                    pos: v(300.0, 100.0),
                },
                50,
            ),
            (
                PointerEvent::Up {
                    id: 1,
                    pos: v(100.0, 100.0),
                },
                60,
            ),
        ]);
        let zoom = out.iter().find_map(|g| match g {
            Gesture::Zoom { factor, center } => Some((*factor, *center)),
            _ => None,
        });
        let (factor, center) = zoom.expect("a zoom gesture");
        assert!((factor - 2.0).abs() < 1e-5);
        assert_eq!(center, v(200.0, 100.0));
        assert!(
            !out.iter()
                .any(|g| matches!(g, Gesture::Tap(_) | Gesture::Orbit(_))),
            "{out:?}"
        );
        assert_eq!(out.last(), Some(&Gesture::Release));
    }

    #[test]
    fn two_finger_drag_is_pan() {
        let out = run(&[
            (down(1, 100.0, 100.0, PointerButton::Touch), 0),
            (down(2, 200.0, 100.0, PointerButton::Touch), 10),
            (
                PointerEvent::Move {
                    id: 1,
                    pos: v(100.0, 130.0),
                },
                30,
            ),
            (
                PointerEvent::Move {
                    id: 2,
                    pos: v(200.0, 130.0),
                },
                31,
            ),
        ]);
        let pan: Vec2 = out
            .iter()
            .filter_map(|g| {
                if let Gesture::Pan(d) = g {
                    Some(*d)
                } else {
                    None
                }
            })
            .sum();
        assert!((pan - v(0.0, 30.0)).length() < 1e-4, "{out:?}");
    }

    #[test]
    fn right_drag_is_pan() {
        let out = run(&[
            (down(1, 100.0, 100.0, PointerButton::Secondary), 0),
            (
                PointerEvent::Move {
                    id: 1,
                    pos: v(120.0, 90.0),
                },
                30,
            ),
            (
                PointerEvent::Up {
                    id: 1,
                    pos: v(120.0, 90.0),
                },
                60,
            ),
        ]);
        assert_eq!(out, vec![Gesture::Pan(v(20.0, -10.0)), Gesture::Release]);
    }

    #[test]
    fn middle_drag_is_pan() {
        let out = run(&[
            (down(1, 0.0, 0.0, PointerButton::Middle), 0),
            (
                PointerEvent::Move {
                    id: 1,
                    pos: v(0.0, 20.0),
                },
                30,
            ),
        ]);
        assert_eq!(out, vec![Gesture::Pan(v(0.0, 20.0))]);
    }

    /// A right click opens the detail panel, like a long press (ADR 0012).
    #[test]
    fn right_click_opens_panel() {
        let out = run(&[
            (down(1, 5.0, 5.0, PointerButton::Secondary), 0),
            (
                PointerEvent::Up {
                    id: 1,
                    pos: v(5.0, 5.0),
                },
                50,
            ),
        ]);
        assert_eq!(out, vec![Gesture::LongPress(v(5.0, 5.0))]);
        // a middle click is nothing
        let out = run(&[
            (down(1, 5.0, 5.0, PointerButton::Middle), 0),
            (
                PointerEvent::Up {
                    id: 1,
                    pos: v(5.0, 5.0),
                },
                50,
            ),
        ]);
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn right_drag_never_opens_panel() {
        let out = run(&[
            (down(1, 5.0, 5.0, PointerButton::Secondary), 0),
            (
                PointerEvent::Move {
                    id: 1,
                    pos: v(15.0, 5.0),
                },
                20,
            ),
            (
                PointerEvent::Move {
                    id: 1,
                    pos: v(5.0, 5.0),
                },
                40,
            ),
            (
                PointerEvent::Up {
                    id: 1,
                    pos: v(5.0, 5.0),
                },
                60,
            ),
        ]);
        assert!(
            !out.iter().any(|g| matches!(g, Gesture::LongPress(_))),
            "{out:?}"
        );
    }

    #[test]
    fn wheel_zooms() {
        let out = run(&[(
            PointerEvent::Wheel {
                delta: 2.0,
                pos: v(5.0, 6.0),
            },
            0,
        )]);
        assert_eq!(
            out,
            vec![Gesture::Zoom {
                factor: 1.1f32.powf(2.0),
                center: v(5.0, 6.0)
            }]
        );
    }

    #[test]
    fn cancel_ends_a_drag() {
        let out = run(&[
            (down(1, 0.0, 0.0, PointerButton::Primary), 0),
            (
                PointerEvent::Move {
                    id: 1,
                    pos: v(30.0, 0.0),
                },
                20,
            ),
            (PointerEvent::Cancel { id: 1 }, 30),
            (
                PointerEvent::Up {
                    id: 1,
                    pos: v(30.0, 0.0),
                },
                40,
            ),
        ]);
        assert_eq!(out, vec![Gesture::Orbit(v(30.0, 0.0)), Gesture::Release]);
    }

    #[test]
    fn stray_events_are_ignored() {
        let out = run(&[
            (
                PointerEvent::Move {
                    id: 9,
                    pos: v(1.0, 1.0),
                },
                0,
            ),
            (
                PointerEvent::Up {
                    id: 9,
                    pos: v(1.0, 1.0),
                },
                1,
            ),
            (PointerEvent::Cancel { id: 9 }, 2),
        ]);
        assert!(out.is_empty());
    }

    #[test]
    fn needs_poll_reports_pending_long_press() {
        let mut g = GestureRecognizer::new();
        let mut out = Vec::new();
        assert_eq!(g.next_poll_ms(), None);
        g.on_pointer(down(1, 0.0, 0.0, PointerButton::Touch), 100, &mut out);
        assert_eq!(
            g.next_poll_ms(),
            Some(100 + GestureRecognizer::LONG_PRESS_MS)
        );
    }
}
