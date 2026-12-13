//! Pointer and touch input → camera gestures and taps (SPEC §8.5, ADR 0020).
//!
//! - one pointer (primary button or one finger): drag = orbit
//! - secondary or middle button, or two fingers: drag = pan; two-finger spread = zoom;
//!   two-finger twist = turn (1.1.1). With two fingers each part starts past its
//!   threshold (10 px spread, 10 px centre move, 8° turn), so resting fingers keep the view
//!   still.
//! - wheel: zoom by 1.1^delta
//! - a press that moves less than 8 logical px (12 px with a finger) is a tap (or a long
//!   press after 400 ms)
//! - a right click that moves less than 8 logical px is a long press (detail panel)
//! - a long press followed by a drag adjusts the device under it (1.3 direct
//!   manipulation): `AdjustStart`, `Adjust { dy }` (total, up = positive), `AdjustEnd`;
//!   a long press released without a drag ends with `HoldEnd`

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
    /// A long press turned into a drag at this press position (1.3 direct manipulation).
    AdjustStart(Vec2),
    /// The adjusting drag: logical px from the press position, up = positive.
    Adjust {
        dy: f32,
    },
    /// The adjusting drag ended (released or cancelled).
    AdjustEnd,
    /// A long press was released without a drag.
    HoldEnd(Vec2),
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
    /// A long press turned into a drag (1.3 direct manipulation).
    Adjust {
        id: u64,
        start: Vec2,
    },
    Two {
        a: Touch,
        b: Touch,
        /// What the two fingers do (1.1.1): each part starts past its threshold.
        track: TwoTrack,
    },
    /// A gesture ended; ignore the rest until every pointer is up.
    Done,
}

const MAX_POINTERS: usize = 4;

/// Two-finger state (1.1.1): where the gesture started, what was last sent, and which of
/// zoom, pan and rotate have passed their threshold.
#[derive(Clone, Copy, Debug)]
struct TwoTrack {
    start_dist: f32,
    start_centre: Vec2,
    start_angle: f32,
    sent_dist: f32,
    sent_centre: Vec2,
    sent_angle: f32,
    zooming: bool,
    panning: bool,
    rotating: bool,
}

impl TwoTrack {
    fn new(a: Vec2, b: Vec2) -> Self {
        let (d, c, ang) = two_metrics(a, b);
        Self {
            start_dist: d,
            start_centre: c,
            start_angle: ang,
            sent_dist: d,
            sent_centre: c,
            sent_angle: ang,
            zooming: false,
            panning: false,
            rotating: false,
        }
    }
}

/// Distance, centre and angle (radians) of two touches.
fn two_metrics(a: Vec2, b: Vec2) -> (f32, Vec2, f32) {
    let d = b - a;
    (d.length(), (a + b) * 0.5, d.y.atan2(d.x))
}

/// `a - b` wrapped to (-π, π].
fn angle_delta(a: f32, b: f32) -> f32 {
    let mut d = a - b;
    while d > std::f32::consts::PI {
        d -= std::f32::consts::TAU;
    }
    while d <= -std::f32::consts::PI {
        d += std::f32::consts::TAU;
    }
    d
}

/// Turns pointer events into [`Gesture`]s. Allocation-free; the caller owns the output.
#[derive(Debug)]
pub struct GestureRecognizer {
    mode: Mode,
    down: [Option<u64>; MAX_POINTERS],
    last_tap: Option<(Vec2, u64)>,
    /// The long press landed on a device whose value a drag can change (the app says so
    /// through [`GestureRecognizer::set_hold_adjusts`]); otherwise a drag after a hold
    /// orbits as usual (phase 12 review I2).
    hold_adjusts: bool,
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
    /// A finger wobbles more than a mouse (1.1.1).
    pub const TOUCH_SLOP_PX: f32 = 12.0;
    /// Two fingers: the spread change before a pinch zooms, the centre move before it pans,
    /// and the turn before it rotates (1.1.1).
    pub const PINCH_START_PX: f32 = 10.0;
    pub const PAN_START_PX: f32 = 10.0;
    pub const TWIST_START_DEG: f32 = 8.0;
    pub const LONG_PRESS_MS: u64 = 400;
    pub const DOUBLE_TAP_MS: u64 = 300;

    pub fn new() -> Self {
        Self {
            hold_adjusts: false,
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

    /// Whether the long press that just fired is on an adjustable device: then a drag
    /// adjusts it, else it orbits. Cleared with every new press.
    pub fn set_hold_adjusts(&mut self, on: bool) {
        self.hold_adjusts = on;
    }

    pub fn on_pointer(&mut self, ev: PointerEvent, now_ms: u64, out: &mut Vec<Gesture>) {
        let hold_adjusts = self.hold_adjusts;
        match ev {
            PointerEvent::Wheel { delta, pos } => out.push(Gesture::Zoom {
                factor: 1.1f32.powf(delta),
                center: pos,
            }),
            PointerEvent::Down { id, pos, button } => {
                self.mark(id, true);
                self.hold_adjusts = false;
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
                        track: TwoTrack::new(start, pos),
                    },
                    Mode::Orbit {
                        id: first, last, ..
                    } if button == PointerButton::Touch => Mode::Two {
                        a: Touch {
                            id: first,
                            pos: last,
                        },
                        b: Touch { id, pos },
                        track: TwoTrack::new(last, pos),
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
                        long_fired,
                        ..
                    } if *pid == id => {
                        let slop = if *button == PointerButton::Touch {
                            Self::TOUCH_SLOP_PX
                        } else {
                            Self::TAP_SLOP_PX
                        };
                        if pos.distance(*start) > slop {
                            let origin = *start;
                            let delta = pos - origin;
                            if *long_fired && taps(*button) && hold_adjusts {
                                // held first: the drag adjusts the device under it
                                out.push(Gesture::AdjustStart(origin));
                                out.push(Gesture::Adjust {
                                    dy: origin.y - pos.y,
                                });
                                self.mode = Mode::Adjust { id, start: origin };
                            } else if taps(*button) {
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
                    Mode::Adjust { id: pid, start } if *pid == id => {
                        out.push(Gesture::Adjust {
                            dy: start.y - pos.y,
                        });
                    }
                    Mode::Two { a, b, track } => {
                        if a.id == id {
                            a.pos = pos;
                        } else if b.id == id {
                            b.pos = pos;
                        } else {
                            return;
                        }
                        let (d, c, ang) = two_metrics(a.pos, b.pos);
                        // each part starts past its threshold; then it catches up from the
                        // last value sent, so the total matches the fingers
                        track.zooming |= (d - track.start_dist).abs() > Self::PINCH_START_PX;
                        track.panning |= c.distance(track.start_centre) > Self::PAN_START_PX;
                        track.rotating |= angle_delta(ang, track.start_angle).abs().to_degrees()
                            > Self::TWIST_START_DEG;
                        if track.zooming
                            && track.sent_dist > 1e-3
                            && (d - track.sent_dist).abs() > 1e-3
                        {
                            out.push(Gesture::Zoom {
                                factor: d / track.sent_dist,
                                center: c,
                            });
                            track.sent_dist = d;
                        }
                        if track.panning && c != track.sent_centre {
                            out.push(Gesture::Pan(c - track.sent_centre));
                            track.sent_centre = c;
                        }
                        if track.rotating {
                            let turn = angle_delta(ang, track.sent_angle).to_degrees();
                            if turn.abs() > 1e-3 {
                                // the house turns with the fingers: a clockwise twist
                                // (positive, y down) needs the camera's yaw to grow, and
                                // Orbit(dx) turns it by -dx · DEG_PER_PX (1.1.2: the sign
                                // was flipped, the house turned against the fingers)
                                out.push(Gesture::Orbit(Vec2::new(
                                    -turn / floorlight_render::OrbitCamera::DEG_PER_PX,
                                    0.0,
                                )));
                                track.sent_angle = ang;
                            }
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
                        // released without a drag (phase 12 review I1)
                        if button == PointerButton::Secondary {
                            out.push(Gesture::LongPress(start));
                            out.push(Gesture::HoldEnd(start));
                        }
                        if long_fired && taps(button) {
                            out.push(Gesture::HoldEnd(start));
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
                    Mode::Adjust { id: pid, .. } if pid == id => {
                        out.push(Gesture::AdjustEnd);
                        self.mode = Mode::Idle;
                    }
                    Mode::Two { a, b, .. } if a.id == id || b.id == id => {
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
                    Mode::Adjust { id: pid, .. } if pid == id => out.push(Gesture::AdjustEnd),
                    Mode::Two { a, b, .. } if a.id == id || b.id == id => {
                        out.push(Gesture::Release)
                    }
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
        run_with(events, false)
    }

    /// Like [`run`]; `adjustable`: every long press lands on an adjustable device (what
    /// the app reports through `set_hold_adjusts`).
    fn run_with(events: &[(PointerEvent, u64)], adjustable: bool) -> Vec<Gesture> {
        let mut g = GestureRecognizer::new();
        let mut out = Vec::new();
        for (e, t) in events {
            g.poll(*t, &mut out);
            if adjustable && matches!(out.last(), Some(Gesture::LongPress(_))) {
                g.set_hold_adjusts(true);
            }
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
        // no tap after a long press, and it fires once; the release says the hold ended
        assert_eq!(
            out,
            vec![
                Gesture::LongPress(v(50.0, 60.0)),
                Gesture::HoldEnd(v(50.0, 60.0))
            ]
        );
    }

    /// 1.3 direct manipulation: hold, then drag up: the drag adjusts (total distance, up =
    /// positive) instead of orbiting, and the release ends the adjustment.
    #[test]
    fn hold_then_vertical_drag_adjusts() {
        for button in [PointerButton::Touch, PointerButton::Primary] {
            let out = run_with(
                &[
                    (down(1, 50.0, 200.0, button), 0),
                    (mv(1, 50.0, 199.0), 450),
                    (mv(1, 50.0, 180.0), 500),
                    (mv(1, 52.0, 140.0), 550),
                    (up(1, 52.0, 140.0), 600),
                ],
                true,
            );
            assert_eq!(
                out,
                vec![
                    Gesture::LongPress(v(50.0, 200.0)),
                    Gesture::AdjustStart(v(50.0, 200.0)),
                    Gesture::Adjust { dy: 20.0 },
                    Gesture::Adjust { dy: 60.0 },
                    Gesture::AdjustEnd,
                ],
                "{button:?}"
            );
            assert!(!out.iter().any(|g| matches!(g, Gesture::Orbit(_))));
        }
    }

    /// Phase 12 review I2: a hold on nothing adjustable, then a drag, orbits as before.
    #[test]
    fn hold_then_drag_on_nothing_orbits() {
        let out = run(&[
            (down(1, 50.0, 200.0, PointerButton::Touch), 0),
            (mv(1, 50.0, 199.0), 450),
            (mv(1, 50.0, 150.0), 500),
            (up(1, 50.0, 150.0), 550),
        ]);
        assert!(
            out.iter().any(|g| matches!(g, Gesture::Orbit(_))),
            "{out:?}"
        );
        assert!(!out.iter().any(|g| matches!(g, Gesture::AdjustStart(_))));
    }

    /// A drag that starts before the long press still orbits, as before.
    #[test]
    fn quick_drag_still_orbits() {
        let out = run(&[
            (down(1, 50.0, 200.0, PointerButton::Touch), 0),
            (mv(1, 50.0, 150.0), 100),
            (mv(1, 50.0, 100.0), 600),
            (up(1, 50.0, 100.0), 650),
        ]);
        assert!(
            out.iter().any(|g| matches!(g, Gesture::Orbit(_))),
            "{out:?}"
        );
        assert!(!out.iter().any(|g| matches!(
            g,
            Gesture::LongPress(_) | Gesture::AdjustStart(_) | Gesture::Adjust { .. }
        )));
    }

    /// A second finger during an adjustment cancels it (pinch takes over nothing).
    #[test]
    fn cancel_ends_an_adjustment() {
        let out = run_with(
            &[
                (down(1, 50.0, 200.0, PointerButton::Touch), 0),
                (mv(1, 50.0, 170.0), 500),
                (PointerEvent::Cancel { id: 1 }, 520),
            ],
            true,
        );
        assert_eq!(out.last(), Some(&Gesture::AdjustEnd));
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

    fn mv(id: u64, x: f32, y: f32) -> PointerEvent {
        PointerEvent::Move { id, pos: v(x, y) }
    }

    fn up(id: u64, x: f32, y: f32) -> PointerEvent {
        PointerEvent::Up { id, pos: v(x, y) }
    }

    /// 1.1.1: a finger wobbles more than a mouse; a touch that moves 10 px is still a tap.
    #[test]
    fn touch_tap_tolerates_finger_wobble() {
        let out = run(&[
            (down(1, 100.0, 100.0, PointerButton::Touch), 0),
            (mv(1, 109.0, 105.0), 40),
            (up(1, 109.0, 105.0), 80),
        ]);
        assert_eq!(out, vec![Gesture::Tap(v(100.0, 100.0))]);
        // the mouse keeps its 8 px
        let out = run(&[
            (down(1, 100.0, 100.0, PointerButton::Primary), 0),
            (mv(1, 109.0, 105.0), 40),
            (up(1, 109.0, 105.0), 80),
        ]);
        assert!(
            out.iter().any(|g| matches!(g, Gesture::Orbit(_))),
            "{out:?}"
        );
    }

    /// 1.1.1: two resting fingers that jitter a few px neither zoom nor pan (the picture
    /// stays still); zoom, pan and rotate each start past a threshold.
    #[test]
    fn two_finger_jitter_is_ignored() {
        let out = run(&[
            (down(1, 100.0, 100.0, PointerButton::Touch), 0),
            (down(2, 200.0, 100.0, PointerButton::Touch), 10),
            (mv(1, 102.0, 101.0), 20),
            (mv(2, 197.0, 102.0), 30),
            (mv(1, 101.0, 99.0), 40),
            (up(2, 197.0, 102.0), 50),
            (up(1, 101.0, 99.0), 60),
        ]);
        assert!(
            !out.iter().any(|g| matches!(
                g,
                Gesture::Zoom { .. } | Gesture::Pan(_) | Gesture::Orbit(_)
            )),
            "{out:?}"
        );
    }

    /// 1.1.1: twisting two fingers turns the house (like a map).
    #[test]
    fn two_finger_twist_rotates() {
        let out = run(&[
            (down(1, 100.0, 100.0, PointerButton::Touch), 0),
            (down(2, 200.0, 100.0, PointerButton::Touch), 10),
            // both fingers turn 30° around their centre
            (mv(1, 106.7, 75.0), 20),
            (mv(2, 193.3, 125.0), 30),
            (up(2, 193.3, 125.0), 40),
            (up(1, 106.7, 75.0), 50),
        ]);
        let yaw: f32 = out
            .iter()
            .filter_map(|g| match g {
                Gesture::Orbit(d) => Some(d.x),
                _ => None,
            })
            .sum();
        assert!(yaw.abs() > 20.0, "{out:?}");
        assert!(
            out.iter()
                .all(|g| !matches!(g, Gesture::Orbit(d) if d.y != 0.0)),
            "a twist only turns: {out:?}"
        );
    }

    /// 1.1.2 (owner): the house turns the way the fingers twist, on the screen. Measured
    /// through the real camera: a house corner's screen angle around the target moves with
    /// the finger angle (y down: a positive angle is clockwise), both ways round.
    #[test]
    fn twist_turns_the_house_with_the_fingers() {
        use crate::app::state::{house_bounds, project};
        let house =
            floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
                .unwrap();
        let bounds = house_bounds(&house).unwrap();
        let vp = Vec2::new(800.0, 600.0);
        // clockwise on screen (left finger up, right finger down), then the owner's case:
        // left finger down, right finger up (counter-clockwise)
        for (a1, b1, sign) in [
            (v(106.7, 75.0), v(193.3, 125.0), 1.0f32),
            (v(106.7, 125.0), v(193.3, 75.0), -1.0),
        ] {
            let out = run(&[
                (down(1, 100.0, 100.0, PointerButton::Touch), 0),
                (down(2, 200.0, 100.0, PointerButton::Touch), 10),
                (mv(1, a1.x, a1.y), 20),
                (mv(2, b1.x, b1.y), 30),
                (up(2, b1.x, b1.y), 40),
                (up(1, a1.x, a1.y), 50),
            ]);
            let mut cam = floorlight_render::OrbitCamera::framing(bounds);
            let corner = bounds.min;
            let screen_angle = |cam: &floorlight_render::OrbitCamera| {
                let vpm = cam.view_proj(vp);
                let c = project(vpm, cam.target, vp).unwrap();
                let p = project(vpm, corner, vp).unwrap();
                (p.y - c.y).atan2(p.x - c.x)
            };
            let before = screen_angle(&cam);
            for g in &out {
                if let Gesture::Orbit(d) = g {
                    cam.orbit(d.x, d.y);
                }
            }
            let turned = angle_delta(screen_angle(&cam), before);
            assert!(
                turned * sign > 0.2,
                "fingers turned {sign:+}, the house {turned:+} rad: {out:?}"
            );
        }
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
        // the hold ends at once (phase 12 review I1: no held device left behind)
        assert_eq!(
            out,
            vec![
                Gesture::LongPress(v(5.0, 5.0)),
                Gesture::HoldEnd(v(5.0, 5.0))
            ]
        );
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
