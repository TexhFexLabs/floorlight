//! Motion (P8.1.5, design spec §4.4, plan decision D7): eased value animations that ask for
//! repaints only while they move, so an idle UI draws 0 frames after settling.
//!
//! - Subtle (default): ease-out cubic, 120–220 ms (fly-to 450 ms ease-in-out).
//! - Expressive: an underdamped spring (ζ = 0.7, overshoot under 5 %) for the same times.
//! - Reduced: linear, at most 120 ms; automatic at quality Low.

pub use super::tokens::MotionMode;

/// What moves, which sets the duration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anim {
    /// Hover fades: 120 ms.
    Fast,
    /// Pills, switches, cards: 160 ms.
    Std,
    /// Panel slides: 200 ms.
    Panel,
    /// Bottom sheets: 220 ms.
    Sheet,
    /// Camera fly-to: 450 ms, ease-in-out.
    Fly,
}

impl Anim {
    /// The duration in seconds at `mode`.
    pub fn duration(self, mode: MotionMode) -> f32 {
        let ms: f32 = match self {
            Self::Fast => 120.0,
            Self::Std => 160.0,
            Self::Panel => 200.0,
            Self::Sheet => 220.0,
            Self::Fly => 450.0,
        };
        match mode {
            MotionMode::Reduced => ms.min(120.0) / 1000.0,
            _ => ms / 1000.0,
        }
    }
}

impl MotionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Subtle => "subtle",
            Self::Expressive => "expressive",
            Self::Reduced => "reduced",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "subtle" => Some(Self::Subtle),
            "expressive" => Some(Self::Expressive),
            "reduced" => Some(Self::Reduced),
            _ => None,
        }
    }
}

/// The mode in effect: quality Low always moves Reduced.
pub fn effective(mode: MotionMode, quality: floorlight_render::Quality) -> MotionMode {
    if quality == floorlight_render::Quality::Low {
        MotionMode::Reduced
    } else {
        mode
    }
}

/// The step response of a spring with damping ratio `ZETA` and angular frequency `OMEGA`
/// per unit time; it has settled (< 0.2 %) at t = 1.
const ZETA: f32 = 0.7;
const OMEGA: f32 = 9.0;

fn spring(t: f32) -> f32 {
    let wd = OMEGA * (1.0 - ZETA * ZETA).sqrt();
    let k = ZETA / (1.0 - ZETA * ZETA).sqrt();
    1.0 - (-ZETA * OMEGA * t).exp() * ((wd * t).cos() + k * (wd * t).sin())
}

/// Progress `t` (0–1) through the easing of `kind` at `mode`.
pub fn ease(t: f32, kind: Anim, mode: MotionMode) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t >= 1.0 {
        return 1.0;
    }
    match (mode, kind) {
        (MotionMode::Reduced, _) => t,
        (_, Anim::Fly) => {
            if t < 0.5 {
                4.0 * t * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
            }
        }
        (MotionMode::Expressive, Anim::Panel | Anim::Sheet | Anim::Std) => spring(t),
        _ => 1.0 - (1.0 - t).powi(3),
    }
}

#[derive(Clone, Copy, Debug)]
struct State {
    from: f32,
    to: f32,
    start: f64,
    kind: Anim,
    mode: MotionMode,
}

impl State {
    fn value(&self, now: f64) -> f32 {
        let dur = self.kind.duration(self.mode);
        let t = ((now - self.start) as f32 / dur).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * ease(t, self.kind, self.mode)
    }

    fn done(&self, now: f64) -> bool {
        (now - self.start) as f32 >= self.kind.duration(self.mode)
    }
}

/// The animated value of `id` toward `target`: the first call jumps there; a new target
/// starts from the current value. Asks for a repaint only while it moves. The motion mode
/// comes from the tokens.
pub fn anim(ctx: &egui::Context, id: egui::Id, target: f32, kind: Anim) -> f32 {
    let mode = super::tokens(ctx).motion;
    let now = ctx.input(|i| i.time);
    let st = ctx.data_mut(|d| {
        let st = d.get_temp_mut_or_insert_with(id, || State {
            from: target,
            to: target,
            start: now,
            kind,
            mode,
        });
        if st.to != target {
            *st = State {
                from: st.value(now),
                to: target,
                start: now,
                kind,
                mode,
            };
        }
        *st
    });
    if st.done(now) {
        return st.to;
    }
    ctx.request_repaint();
    st.value(now)
}

/// [`anim`] between 0 (`false`) and 1 (`true`).
pub fn anim_bool(ctx: &egui::Context, id: egui::Id, on: bool, kind: Anim) -> f32 {
    anim(ctx, id, if on { 1.0 } else { 0.0 }, kind)
}

/// The camera's fly-to time at `mode` in ms: 450 (ease-in-out), 0 = a cut when Reduced.
pub fn fly_ms(mode: MotionMode) -> f32 {
    match mode {
        MotionMode::Reduced => 0.0,
        _ => Anim::Fly.duration(mode) * 1000.0,
    }
}

/// The number count-up on first show: 300 ms.
const COUNT_S: f32 = 0.3;
/// The staggered list entry (Expressive): 30 ms per row, at most 8 rows.
const STAGGER_S: f32 = 0.03;
const STAGGER_ROWS: usize = 8;
/// One warning glow pulse (Expressive); three, then steady.
pub const PULSE_S: f32 = 0.9;
const PULSES: f32 = 3.0;

/// When an element showed up, and the last frame it was drawn in.
#[derive(Clone, Copy, Debug)]
struct Seen {
    start: f64,
    frame: u64,
}

/// Linear progress (0–1) since `id` appeared, after `delay` s, over `dur` s. An element is
/// new when it was not drawn in the previous frame. Asks for a repaint only until done.
fn appear(ctx: &egui::Context, id: egui::Id, delay: f32, dur: f32) -> f32 {
    let now = ctx.input(|i| i.time);
    let frame = ctx.cumulative_frame_nr();
    let start = ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_insert_with(id, || Seen { start: now, frame });
        if s.frame + 1 < frame {
            s.start = now;
        }
        s.frame = frame;
        s.start
    });
    let t = (((now - start) as f32 - delay) / dur.max(1e-3)).clamp(0.0, 1.0);
    if t < 1.0 {
        ctx.request_repaint();
    }
    t
}

/// 0 → 1 when the element with `id` appears (panel slide, card fade); 1 while it stays.
/// Expressive panels may overshoot 1 a little; clamp it for opacity.
pub fn enter(ctx: &egui::Context, id: egui::Id, kind: Anim) -> f32 {
    let mode = super::tokens(ctx).motion;
    ease(appear(ctx, id, 0.0, kind.duration(mode)), kind, mode)
}

/// `value` counted up from 0 when it first shows (300 ms); later changes show at once.
/// Reduced shows the value.
pub fn count_up(ctx: &egui::Context, id: egui::Id, value: f32) -> f32 {
    if super::tokens(ctx).motion == MotionMode::Reduced {
        return value;
    }
    let t = appear(ctx, id, 0.0, COUNT_S);
    value * (1.0 - (1.0 - t).powi(3))
}

/// The entry (0 → 1) of list row `index` (Expressive only, else 1): 30 ms later per row,
/// at most 8 rows.
pub fn stagger(ctx: &egui::Context, id: egui::Id, index: usize) -> f32 {
    let mode = super::tokens(ctx).motion;
    if mode != MotionMode::Expressive {
        return 1.0;
    }
    let delay = index.min(STAGGER_ROWS) as f32 * STAGGER_S;
    let t = appear(ctx, id, delay, Anim::Std.duration(mode));
    1.0 - (1.0 - t).powi(3)
}

/// The warning glow (0–1) of an alert marker (Expressive only): three pulses from when it
/// became `active`, then steady (0). Other modes: 0.
pub fn pulse(ctx: &egui::Context, id: egui::Id, active: bool) -> f32 {
    if !active || super::tokens(ctx).motion != MotionMode::Expressive {
        return 0.0;
    }
    let t = appear(ctx, id, 0.0, PULSE_S * PULSES);
    if t >= 1.0 {
        return 0.0;
    }
    let phase = (t * PULSES).fract();
    (std::f32::consts::PI * phase).sin().powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs one frame at `time` and returns the animated value and whether a repaint was
    /// asked for.
    fn frame(ctx: &egui::Context, time: f64, target: f32) -> (f32, bool) {
        let input = egui::RawInput {
            time: Some(time),
            ..Default::default()
        };
        let mut v = 0.0;
        let mut out = ctx.run_ui(input, |ui| {
            v = anim(ui.ctx(), egui::Id::unique("a"), target, Anim::Panel);
        });
        out.textures_delta.clear();
        let wants = out
            .viewport_output
            .values()
            .any(|o| o.repaint_delay < std::time::Duration::from_secs(1));
        (v, wants)
    }

    fn ctx(mode: MotionMode) -> egui::Context {
        let ctx = egui::Context::default();
        let mut t = crate::style::Tokens::fallback();
        t.motion = mode;
        crate::style::apply(&ctx, &t, egui::Visuals::dark());
        ctx
    }

    #[test]
    fn anim_reaches_target_after_duration() {
        let c = ctx(MotionMode::Subtle);
        assert_eq!(frame(&c, 0.0, 0.0).0, 0.0, "the first call jumps");
        let (mid, moving) = frame(&c, 0.1, 1.0);
        assert_eq!(mid, 0.0, "starts where it was");
        assert!(moving);
        let (mid, _) = frame(&c, 0.2, 1.0);
        assert!(mid > 0.5 && mid < 1.0, "{mid}");
        assert_eq!(frame(&c, 0.31, 1.0).0, 1.0);
    }

    #[test]
    fn settled_anim_requests_no_repaint() {
        let c = ctx(MotionMode::Subtle);
        frame(&c, 0.0, 0.0);
        frame(&c, 0.1, 1.0);
        frame(&c, 0.5, 1.0);
        let (v, wants) = frame(&c, 0.6, 1.0);
        assert_eq!(v, 1.0);
        assert!(!wants, "idle after settling");
    }

    #[test]
    fn reduced_caps_duration() {
        assert_eq!(Anim::Fly.duration(MotionMode::Reduced), 0.12);
        assert_eq!(Anim::Panel.duration(MotionMode::Subtle), 0.2);
        assert_eq!(ease(0.5, Anim::Panel, MotionMode::Reduced), 0.5, "linear");
        assert_eq!(
            effective(MotionMode::Expressive, floorlight_render::Quality::Low),
            MotionMode::Reduced
        );
        assert_eq!(
            effective(MotionMode::Expressive, floorlight_render::Quality::High),
            MotionMode::Expressive
        );
    }

    #[test]
    fn expressive_overshoots_less_than_8_percent() {
        let peak = (0..=1000)
            .map(|i| ease(i as f32 / 1000.0, Anim::Panel, MotionMode::Expressive))
            .fold(0.0_f32, f32::max);
        assert!(peak > 1.0, "it does overshoot: {peak}");
        assert!(peak < 1.08, "{peak}");
        // and it ends exactly at the target
        assert_eq!(ease(1.0, Anim::Panel, MotionMode::Expressive), 1.0);
        assert!((spring(0.999) - 1.0).abs() < 0.01);
    }

    /// Runs frames from `t0` every 1/60 s for `secs` and calls `f` in each; returns the
    /// values and whether the *last* frame asked for a repaint.
    fn run(
        c: &egui::Context,
        t0: f64,
        secs: f64,
        mut f: impl FnMut(&egui::Context) -> f32,
    ) -> (Vec<f32>, bool) {
        let mut vals = Vec::new();
        let mut wants = false;
        let n = (secs * 60.0) as usize;
        for i in 0..n {
            let input = egui::RawInput {
                time: Some(t0 + i as f64 / 60.0),
                ..Default::default()
            };
            let mut out = c.run_ui(input, |ui| vals.push(f(ui.ctx())));
            out.textures_delta.clear();
            wants = out
                .viewport_output
                .values()
                .any(|o| o.repaint_delay < std::time::Duration::from_secs(1));
        }
        (vals, wants)
    }

    #[test]
    fn every_anim_kind_settles_to_idle() {
        for mode in [
            MotionMode::Subtle,
            MotionMode::Expressive,
            MotionMode::Reduced,
        ] {
            // value tweens of every kind (panel, sheet, pill, switch, hover, fly)
            for kind in [Anim::Fast, Anim::Std, Anim::Panel, Anim::Sheet, Anim::Fly] {
                let c = ctx(mode);
                let mut i = 0;
                let (v, wants) = run(&c, 0.0, 1.5, |ctx| {
                    i += 1;
                    anim(
                        ctx,
                        egui::Id::unique("k"),
                        if i > 1 { 1.0 } else { 0.0 },
                        kind,
                    )
                });
                assert_eq!(*v.last().unwrap(), 1.0, "{mode:?} {kind:?}");
                assert!(!wants, "{mode:?} {kind:?} still repaints");
            }
            // enter (panel slide, card fade), count-up, stagger, pulse
            let c = ctx(mode);
            let (v, wants) = run(&c, 0.0, 1.5, |ctx| {
                enter(ctx, egui::Id::unique("e"), Anim::Panel)
            });
            assert_eq!(*v.last().unwrap(), 1.0);
            assert!(!wants, "{mode:?} enter");
            let c = ctx(mode);
            let (v, wants) = run(&c, 0.0, 1.5, |ctx| {
                count_up(ctx, egui::Id::unique("n"), 42.0)
            });
            assert_eq!(*v.last().unwrap(), 42.0);
            assert!(!wants, "{mode:?} count-up");
            let c = ctx(mode);
            let (v, wants) = run(&c, 0.0, 1.5, |ctx| stagger(ctx, egui::Id::unique("s"), 20));
            assert_eq!(*v.last().unwrap(), 1.0);
            assert!(!wants, "{mode:?} stagger");
            let c = ctx(mode);
            let (v, wants) = run(&c, 0.0, 6.0, |ctx| pulse(ctx, egui::Id::unique("p"), true));
            assert_eq!(*v.last().unwrap(), 0.0);
            assert!(!wants, "{mode:?} pulse");
        }
    }

    #[test]
    fn enter_starts_over_after_a_hidden_frame() {
        let c = ctx(MotionMode::Subtle);
        let (v, _) = run(&c, 0.0, 0.5, |ctx| {
            enter(ctx, egui::Id::unique("e"), Anim::Std)
        });
        assert_eq!(v[0], 0.0, "the first show starts at 0");
        assert_eq!(*v.last().unwrap(), 1.0);
        // one frame without the call: hidden
        run(&c, 1.0, 1.0 / 60.0, |_| 0.0);
        let (v, _) = run(&c, 2.0, 0.1, |ctx| {
            enter(ctx, egui::Id::unique("e"), Anim::Std)
        });
        assert!(v[0] < 0.1, "shown again: from the start ({})", v[0]);
    }

    #[test]
    fn count_up_only_on_first_show_and_not_when_reduced() {
        let c = ctx(MotionMode::Subtle);
        let (v, _) = run(&c, 0.0, 0.6, |ctx| {
            count_up(ctx, egui::Id::unique("n"), 20.0)
        });
        assert_eq!(v[0], 0.0);
        assert!(v[9] > 0.0 && v[9] < 20.0, "{}", v[9]);
        // a new value while shown: no second count-up
        let (v, wants) = run(&c, 0.6, 0.1, |ctx| {
            count_up(ctx, egui::Id::unique("n"), 23.0)
        });
        assert!(v.iter().all(|x| *x == 23.0));
        assert!(!wants);
        let c = ctx(MotionMode::Reduced);
        let (v, _) = run(&c, 0.0, 0.1, |ctx| {
            count_up(ctx, egui::Id::unique("n"), 20.0)
        });
        assert_eq!(v[0], 20.0, "reduced: no count-up");
    }

    #[test]
    fn stagger_only_when_expressive_and_capped_at_8_rows() {
        let c = ctx(MotionMode::Subtle);
        let (v, wants) = run(&c, 0.0, 0.1, |ctx| stagger(ctx, egui::Id::unique("s"), 3));
        assert!(v.iter().all(|x| *x == 1.0));
        assert!(!wants);
        let c = ctx(MotionMode::Expressive);
        // row 3 waits 90 ms; row 20 waits like row 8 (240 ms)
        let (v3, _) = run(&c, 0.0, 0.5, |ctx| stagger(ctx, egui::Id::unique("r3"), 3));
        let c = ctx(MotionMode::Expressive);
        let (v20, _) = run(&c, 0.0, 0.5, |ctx| {
            stagger(ctx, egui::Id::unique("r20"), 20)
        });
        assert_eq!(v3[4], 0.0, "still waiting at 67 ms");
        assert!(v3[8] > 0.0, "moving at 133 ms");
        assert_eq!(v20[14], 0.0, "still waiting at 233 ms");
        assert!(v20[17] > 0.0, "moving at 283 ms");
    }

    #[test]
    fn pulse_stops_after_3() {
        let c = ctx(MotionMode::Expressive);
        let (v, wants) = run(&c, 0.0, 6.0, |ctx| pulse(ctx, egui::Id::unique("p"), true));
        // count the peaks above one half
        let peaks =
            v.windows(2).filter(|w| w[0] < 0.5 && w[1] >= 0.5).count() + usize::from(v[0] >= 0.5);
        assert_eq!(peaks, 3, "{v:?}");
        let steady_from = (PULSE_S * 3.0 * 60.0) as usize + 2;
        assert!(v[steady_from..].iter().all(|x| *x == 0.0));
        assert!(!wants);
        // inactive for a frame, then active again: pulses again
        run(&c, 7.0, 1.0 / 60.0, |ctx| {
            pulse(ctx, egui::Id::unique("p"), false)
        });
        let (v, _) = run(&c, 8.0, 0.5, |ctx| pulse(ctx, egui::Id::unique("p"), true));
        assert!(v.iter().any(|x| *x > 0.5));
        // subtle: never
        let c = ctx(MotionMode::Subtle);
        let (v, wants) = run(&c, 0.0, 0.5, |ctx| pulse(ctx, egui::Id::unique("p"), true));
        assert!(v.iter().all(|x| *x == 0.0));
        assert!(!wants);
    }

    #[test]
    fn quality_low_forces_reduced() {
        for m in [
            MotionMode::Subtle,
            MotionMode::Expressive,
            MotionMode::Reduced,
        ] {
            assert_eq!(
                effective(m, floorlight_render::Quality::Low),
                MotionMode::Reduced
            );
        }
        assert_eq!(
            effective(MotionMode::Subtle, floorlight_render::Quality::Medium),
            MotionMode::Subtle
        );
        assert_eq!(fly_ms(MotionMode::Reduced), 0.0, "camera cuts");
        assert_eq!(fly_ms(MotionMode::Subtle), 450.0);
        assert_eq!(fly_ms(MotionMode::Expressive), 450.0);
    }

    #[test]
    fn mode_text_round_trips() {
        for m in [
            MotionMode::Subtle,
            MotionMode::Expressive,
            MotionMode::Reduced,
        ] {
            assert_eq!(MotionMode::parse(m.as_str()), Some(m));
        }
        assert_eq!(MotionMode::parse("wild"), None);
    }
}
