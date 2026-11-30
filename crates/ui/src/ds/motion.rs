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
