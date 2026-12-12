//! Direct manipulation in 3D (1.3, ADR 0067): press and hold a lamp or a blind, then drag
//! up or down: the brightness or the position follows the finger, a value bubble shows it,
//! and the device gets at most 5 calls per second plus the final value on release. A tap
//! still toggles; a hold without a drag still opens the detail panel.
//!
//! Sans-io and allocation-free per drag step apart from the command itself.

use std::sync::Arc;

use floorlight_core::Throttle;
use floorlight_core::batch::{brightness_pct, is_dimmable};
use floorlight_protocol::{AttrValue, Command, EntityRef, EntityState, OptimisticPatch, attr};

/// A full sweep from 0 to 100 % takes this many logical pixels of drag.
pub const PX_FULL_RANGE: f32 = 200.0;
/// At most one call per this interval while dragging (≤ 5 per second).
pub const ADJUST_INTERVAL_MS: u64 = 200;
/// `cover` `supported_features` bit for `set_cover_position`.
const COVER_SET_POSITION: f64 = 4.0;

/// What a drag changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdjustKind {
    /// A dimmable light's brightness, 0 % = off.
    Brightness,
    /// A cover's position, 0 = closed, 100 = open.
    CoverPosition,
}

/// What dragging on `id` (in `state`) would change, or `None` if it cannot be dragged.
pub fn adjust_kind(id: &EntityRef, state: &EntityState) -> Option<AdjustKind> {
    if matches!(&*state.state, "unavailable" | "unknown") {
        return None;
    }
    match id.domain() {
        "light" if is_dimmable(state) => Some(AdjustKind::Brightness),
        "cover" => {
            let has_position = matches!(
                attr(&state.attributes, "current_position"),
                Some(AttrValue::Num(_))
            );
            let can_set = match attr(&state.attributes, "supported_features") {
                Some(AttrValue::Num(f)) => (f / COVER_SET_POSITION).floor() as i64 % 2 == 1,
                _ => has_position,
            };
            can_set.then_some(AdjustKind::CoverPosition)
        }
        _ => None,
    }
}

/// The value a drag starts from (0–100).
pub fn current_value(kind: AdjustKind, state: &EntityState) -> f32 {
    match kind {
        AdjustKind::Brightness => brightness_pct(state).unwrap_or(0.0),
        AdjustKind::CoverPosition => match attr(&state.attributes, "current_position") {
            Some(AttrValue::Num(p)) => (*p as f32).clamp(0.0, 100.0),
            _ if &*state.state == "open" => 100.0,
            _ => 0.0,
        },
    }
}

/// The optimistic command that sets `kind` of `target` to `value` (0–100, rounded).
pub fn adjust_command(kind: AdjustKind, target: &EntityRef, value: f32) -> Command {
    let v = f64::from(value.clamp(0.0, 100.0).round());
    let (domain, service, data, state, set_attrs): (_, _, Vec<_>, _, Vec<_>) = match kind {
        AdjustKind::Brightness if v < 1.0 => ("light", "turn_off", vec![], Some("off"), vec![]),
        AdjustKind::Brightness => (
            "light",
            "turn_on",
            vec![("brightness_pct".into(), AttrValue::Num(v))],
            Some("on"),
            vec![(
                "brightness".into(),
                AttrValue::Num((v * 255.0 / 100.0).round()),
            )],
        ),
        AdjustKind::CoverPosition => (
            "cover",
            "set_cover_position",
            vec![("position".into(), AttrValue::Num(v))],
            None,
            vec![("current_position".into(), AttrValue::Num(v))],
        ),
    };
    Command::CallService {
        domain: domain.into(),
        service: service.into(),
        target: target.clone(),
        data,
        optimistic: Some(OptimisticPatch {
            state: state.map(Arc::from),
            set_attrs,
        }),
    }
}

/// One drag on one device.
#[derive(Clone, Debug)]
pub struct AdjustSession {
    target: EntityRef,
    kind: AdjustKind,
    start: f32,
    value: f32,
    /// The last value that went out (no call for an unchanged value).
    sent: Option<f32>,
    throttle: Throttle<f32>,
}

impl AdjustSession {
    pub fn new(target: EntityRef, kind: AdjustKind, start: f32) -> Self {
        Self {
            target,
            kind,
            start,
            value: start,
            sent: None,
            throttle: Throttle::new(ADJUST_INTERVAL_MS),
        }
    }

    pub fn target(&self) -> &EntityRef {
        &self.target
    }

    pub fn kind(&self) -> AdjustKind {
        self.kind
    }

    /// The value the bubble shows (0–100).
    pub fn value(&self) -> f32 {
        self.value
    }

    fn cmd(&mut self, v: f32) -> Option<Command> {
        let v = v.round();
        if self.sent == Some(v) {
            return None;
        }
        self.sent = Some(v);
        Some(adjust_command(self.kind, &self.target, v))
    }

    /// The finger is `dy` logical px above the press (negative: below). Returns a command
    /// when one may go out now.
    pub fn drag(&mut self, dy: f32, now_ms: u64) -> Option<Command> {
        self.value = (self.start + dy / PX_FULL_RANGE * 100.0)
            .clamp(0.0, 100.0)
            .round();
        let v = self.throttle.offer(self.value, now_ms)?;
        self.cmd(v)
    }

    /// When [`AdjustSession::poll`] must run to send a held-back value.
    pub fn next_due_ms(&self) -> Option<u64> {
        self.throttle.next_due_ms()
    }

    /// Sends a held-back value once its interval has passed (the finger rests).
    pub fn poll(&mut self, now_ms: u64) -> Option<Command> {
        let v = self.throttle.flush_due(now_ms)?;
        self.cmd(v)
    }

    /// The drag ended: the final value, unless it already went out.
    pub fn finish(&mut self) -> Option<Command> {
        let _ = self.throttle.finish();
        let v = self.value;
        self.cmd(v)
    }
}

#[cfg(test)]
mod tests {
    use floorlight_protocol::SourceId;

    use super::*;

    fn r(id: &str) -> EntityRef {
        EntityRef::new(SourceId(0), id)
    }

    fn st(state: &str, attrs: Vec<(&str, AttrValue)>) -> EntityState {
        EntityState {
            state: state.into(),
            attributes: attrs.into_iter().map(|(k, v)| (k.into(), v)).collect(),
            last_changed: 0.0,
            last_updated: 0.0,
        }
    }

    fn data(c: &Command) -> (String, Vec<(Box<str>, AttrValue)>) {
        let Command::CallService { service, data, .. } = c;
        (service.to_string(), data.clone())
    }

    #[test]
    fn kinds_follow_the_entity() {
        let dim = st("on", vec![("brightness", AttrValue::Num(10.0))]);
        assert_eq!(
            adjust_kind(&r("light.a"), &dim),
            Some(AdjustKind::Brightness)
        );
        assert_eq!(
            adjust_kind(&r("light.b"), &st("on", vec![])),
            None,
            "on/off only"
        );
        let blind = st("open", vec![("supported_features", AttrValue::Num(15.0))]);
        assert_eq!(
            adjust_kind(&r("cover.c"), &blind),
            Some(AdjustKind::CoverPosition)
        );
        let garage = st("open", vec![("supported_features", AttrValue::Num(3.0))]);
        assert_eq!(adjust_kind(&r("cover.g"), &garage), None, "open/close only");
        assert_eq!(adjust_kind(&r("switch.s"), &st("on", vec![])), None);
        assert_eq!(adjust_kind(&r("light.x"), &st("unavailable", vec![])), None);
    }

    #[test]
    fn drag_maps_200_px_to_the_full_range() {
        let mut s = AdjustSession::new(r("light.a"), AdjustKind::Brightness, 50.0);
        s.drag(100.0, 0);
        assert_eq!(s.value(), 100.0);
        s.drag(-150.0, 1000);
        assert_eq!(s.value(), 0.0);
        s.drag(-20.0, 2000);
        assert_eq!(s.value(), 40.0);
    }

    /// At most 5 calls per second while the finger moves, and the final value on release.
    #[test]
    fn calls_are_throttled_and_the_last_value_goes_out() {
        let mut s = AdjustSession::new(r("light.a"), AdjustKind::Brightness, 0.0);
        let mut sent = Vec::new();
        for i in 0..60u64 {
            // a drag step every 16 ms for ~1 s
            if let Some(c) = s.drag(i as f32 * 3.0, i * 16) {
                sent.push(c);
            }
        }
        assert!(sent.len() <= 5, "{} calls in one second", sent.len());
        let last = s.finish().expect("the final value");
        assert_eq!(
            data(&last),
            (
                "turn_on".into(),
                vec![("brightness_pct".into(), AttrValue::Num(89.0))]
            )
        );
        assert!(s.finish().is_none(), "sent once");
    }

    #[test]
    fn a_resting_finger_still_gets_its_value_out() {
        let mut s = AdjustSession::new(r("cover.c"), AdjustKind::CoverPosition, 20.0);
        assert!(s.drag(10.0, 0).is_some());
        assert!(s.drag(40.0, 50).is_none(), "held back");
        let due = s.next_due_ms().unwrap();
        assert!(s.poll(due - 1).is_none());
        let c = s.poll(due).expect("sent after the interval");
        assert_eq!(
            data(&c),
            (
                "set_cover_position".into(),
                vec![("position".into(), AttrValue::Num(40.0))]
            )
        );
    }

    #[test]
    fn zero_brightness_turns_the_light_off_optimistically() {
        let c = adjust_command(AdjustKind::Brightness, &r("light.a"), 0.4);
        let Command::CallService {
            service,
            optimistic,
            ..
        } = &c;
        assert_eq!(&**service, "turn_off");
        assert_eq!(optimistic.as_ref().unwrap().state.as_deref(), Some("off"));
    }

    #[test]
    fn start_values() {
        let on = st("on", vec![("brightness", AttrValue::Num(127.5))]);
        assert_eq!(current_value(AdjustKind::Brightness, &on), 50.0);
        assert_eq!(
            current_value(AdjustKind::Brightness, &st("off", vec![])),
            0.0
        );
        let blind = st("open", vec![("current_position", AttrValue::Num(70.0))]);
        assert_eq!(current_value(AdjustKind::CoverPosition, &blind), 70.0);
    }
}
