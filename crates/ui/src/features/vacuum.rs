//! Robot vacuums (1.3, ADR 0067): a vacuum object stands at the dock and shows the
//! robot's state as a badge; a tap starts or pauses it; a room with a configured segment
//! id gets "Clean this room" in its sheet.
//!
//! Room cleaning is not standardised in Home Assistant. The command is generic and
//! optional: `vacuum.send_command` with `command: app_segment_clean` and the segment id
//! (Roborock and Xiaomi map rooms this way); rooms without a segment id offer nothing.

use std::sync::Arc;

use floorlight_house::{House, ObjectKind};
use floorlight_protocol::{AttrValue, Command, EntityRef, EntityState, OptimisticPatch};

/// What the robot is doing, from HA's vacuum states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VacuumState {
    Cleaning,
    Returning,
    Docked,
    Paused,
    Idle,
    Error,
    Unknown,
}

impl VacuumState {
    pub fn of(state: &str) -> Self {
        match state {
            "cleaning" => Self::Cleaning,
            "returning" => Self::Returning,
            "docked" => Self::Docked,
            "paused" => Self::Paused,
            "idle" => Self::Idle,
            "error" => Self::Error,
            _ => Self::Unknown,
        }
    }

    /// The Fluent key of the badge text.
    pub fn key(self) -> &'static str {
        match self {
            Self::Cleaning => "vacuum-cleaning",
            Self::Returning => "vacuum-returning",
            Self::Docked => "vacuum-docked",
            Self::Paused => "vacuum-paused",
            Self::Idle => "vacuum-idle",
            Self::Error => "vacuum-error",
            Self::Unknown => "vacuum-unknown",
        }
    }

    /// Whether the robot is out of its dock working (glow, a pause on tap).
    pub fn is_busy(self) -> bool {
        matches!(self, Self::Cleaning | Self::Returning)
    }
}

fn call(
    vacuum: &EntityRef,
    service: &str,
    data: Vec<(Box<str>, AttrValue)>,
    next: Option<&str>,
) -> Command {
    Command::CallService {
        domain: "vacuum".into(),
        service: service.into(),
        target: vacuum.clone(),
        data,
        optimistic: next.map(|s| OptimisticPatch {
            state: Some(Arc::from(s)),
            set_attrs: Vec::new(),
        }),
    }
}

/// A tap: pause while cleaning, start otherwise (optimistic).
pub fn tap_command(vacuum: &EntityRef, state: &EntityState) -> Option<Command> {
    match VacuumState::of(&state.state) {
        VacuumState::Cleaning => Some(call(vacuum, "pause", Vec::new(), Some("paused"))),
        VacuumState::Unknown => None,
        _ => Some(call(vacuum, "start", Vec::new(), Some("cleaning"))),
    }
}

/// Back to the dock (optimistic "returning").
pub fn return_command(vacuum: &EntityRef) -> Command {
    call(vacuum, "return_to_base", Vec::new(), Some("returning"))
}

/// Cleans one room: `vacuum.send_command` / `app_segment_clean` with the segment id (a
/// number when it reads as one, as the Roborock and Xiaomi integrations expect).
pub fn clean_room_command(vacuum: &EntityRef, segment: &str) -> Command {
    let seg = segment.trim();
    let id = seg
        .parse::<f64>()
        .map_or_else(|_| AttrValue::Str(seg.into()), AttrValue::Num);
    call(
        vacuum,
        "send_command",
        vec![
            ("command".into(), AttrValue::Str("app_segment_clean".into())),
            ("params".into(), AttrValue::List(vec![id])),
        ],
        Some("cleaning"),
    )
}

/// The house's first vacuum (its object's entity).
pub fn house_vacuum(house: &House) -> Option<EntityRef> {
    house
        .floors
        .iter()
        .flat_map(|f| &f.objects)
        .find(|o| o.kind == ObjectKind::Vacuum)
        .and_then(|o| o.entity.as_ref())
        .map(|e| e.to_ref())
        .filter(|e| e.domain() == "vacuum")
}

#[cfg(test)]
mod tests {
    use floorlight_house::{Entity, from_ron_str};
    use floorlight_protocol::SourceId;

    use super::*;

    fn r(id: &str) -> EntityRef {
        EntityRef::new(SourceId(0), id)
    }

    fn st(state: &str) -> EntityState {
        EntityState {
            state: state.into(),
            attributes: vec![],
            last_changed: 0.0,
            last_updated: 0.0,
        }
    }

    type Parts = (String, floorlight_protocol::Attributes, Option<String>);

    fn parts(c: &Command) -> Parts {
        let Command::CallService {
            service,
            data,
            optimistic,
            ..
        } = c;
        (
            service.to_string(),
            data.clone(),
            optimistic
                .as_ref()
                .and_then(|o| o.state.as_deref().map(str::to_owned)),
        )
    }

    #[test]
    fn states_and_badges() {
        assert_eq!(VacuumState::of("cleaning"), VacuumState::Cleaning);
        assert!(VacuumState::Cleaning.is_busy());
        assert!(!VacuumState::of("docked").is_busy());
        assert_eq!(VacuumState::of("weird"), VacuumState::Unknown);
        assert_eq!(VacuumState::Error.key(), "vacuum-error");
    }

    #[test]
    fn tap_starts_or_pauses() {
        let v = r("vacuum.robo");
        assert_eq!(parts(&tap_command(&v, &st("docked")).unwrap()).0, "start");
        let pause = parts(&tap_command(&v, &st("cleaning")).unwrap());
        assert_eq!(
            (pause.0.as_str(), pause.2.as_deref()),
            ("pause", Some("paused"))
        );
        assert!(tap_command(&v, &st("unavailable")).is_none());
        assert_eq!(parts(&return_command(&v)).0, "return_to_base");
    }

    #[test]
    fn room_cleaning_sends_the_segment() {
        let v = r("vacuum.robo");
        let (service, data, next) = parts(&clean_room_command(&v, "16"));
        assert_eq!(service, "send_command");
        assert_eq!(data[0].1, AttrValue::Str("app_segment_clean".into()));
        assert_eq!(data[1].1, AttrValue::List(vec![AttrValue::Num(16.0)]));
        assert_eq!(next.as_deref(), Some("cleaning"));
        let (_, data, _) = parts(&clean_room_command(&v, "kitchen"));
        assert_eq!(
            data[1].1,
            AttrValue::List(vec![AttrValue::Str("kitchen".into())])
        );
    }

    #[test]
    fn the_house_vacuum_is_its_first_vacuum_object() {
        let mut h = from_ron_str(include_str!("../../../../examples/houses/minimal.ron")).unwrap();
        assert_eq!(house_vacuum(&h), None);
        let mut o = h.floors[0].objects[0].clone();
        o.id = "robo".into();
        o.kind = ObjectKind::Vacuum;
        o.entity = Some(Entity("vacuum.robo".into()));
        h.floors[0].objects.push(o);
        assert_eq!(house_vacuum(&h), Some(r("vacuum.robo")));
    }
}
