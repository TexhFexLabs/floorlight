//! Device kind resolution and tap behaviour (P2.1.1).

use std::sync::Arc;

use floorlight_core::Replica;
use floorlight_house::{LampKind, ObjectKind};
use floorlight_protocol::{
    Command, EntityDiff, EntityRef, EntityState, OptimisticPatch, ServerMsg, SourceId,
};
use floorlight_ui::devices::DeviceRegistry;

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

fn kind_id(reg: &DeviceRegistry, explicit: Option<&str>, id: &str, state: &str) -> &'static str {
    let e = r(id);
    reg.resolve(explicit, e.domain(), &st(state), &ObjectKind::Box)
        .id()
}

#[test]
fn explicit_kind_wins() {
    let reg = DeviceRegistry::builtin();
    assert_eq!(kind_id(&reg, Some("onoff"), "light.a", "on"), "onoff");
}

#[test]
fn first_match_wins() {
    let reg = DeviceRegistry::builtin();
    assert_eq!(kind_id(&reg, None, "light.a", "on"), "light");
    assert_eq!(kind_id(&reg, None, "switch.a", "on"), "switch");
    assert_eq!(kind_id(&reg, None, "input_boolean.a", "off"), "switch");
    assert_eq!(kind_id(&reg, None, "fan.a", "on"), "onoff");
    assert_eq!(kind_id(&reg, None, "sensor.a", "21.5"), "generic");
}

#[test]
fn lamp_objects_resolve_to_light() {
    let reg = DeviceRegistry::builtin();
    let lamp = ObjectKind::Lamp(LampKind::Ceiling);
    assert_eq!(reg.resolve(None, "light", &st("on"), &lamp).id(), "light");
}

#[test]
fn unknown_explicit_falls_back() {
    let reg = DeviceRegistry::builtin();
    assert!(reg.by_id("nope").is_none());
    assert_eq!(kind_id(&reg, Some("nope"), "switch.a", "on"), "switch");
}

fn replica_with(id: &str, state: &str) -> Replica {
    let mut rep = Replica::new();
    rep.apply(
        &ServerMsg::EntityDelta(vec![EntityDiff::Add {
            id: r(id),
            state: st(state),
        }]),
        0,
    );
    rep
}

#[test]
fn generic_is_display_only() {
    let reg = DeviceRegistry::builtin();
    let rep = replica_with("sensor.x", "21.5");
    let generic = reg.by_id("generic").unwrap();
    assert!(generic.on_tap(&rep, &r("sensor.x")).is_none());
}

#[test]
fn switch_tap_toggles_relative_to_view() {
    let reg = DeviceRegistry::builtin();
    let switch = reg.by_id("switch").unwrap();
    let rep = replica_with("switch.a", "on");
    let Some(Command::CallService {
        domain,
        service,
        optimistic,
        ..
    }) = switch.on_tap(&rep, &r("switch.a"))
    else {
        panic!("a switch toggles");
    };
    assert_eq!((&*domain, &*service), ("switch", "turn_off"));
    assert_eq!(
        optimistic,
        Some(OptimisticPatch {
            state: Some(Arc::from("off")),
            set_attrs: vec![],
        })
    );
    // review focus 1: unavailable does nothing
    let rep = replica_with("switch.a", "unavailable");
    assert!(switch.on_tap(&rep, &r("switch.a")).is_none());
}
