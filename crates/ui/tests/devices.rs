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
    assert_eq!(kind_id(&reg, None, "fan.a", "on"), "fan");
    assert_eq!(kind_id(&reg, None, "sensor.a", "21.5"), "generic");
}

#[test]
fn lamp_objects_resolve_to_light() {
    let reg = DeviceRegistry::builtin();
    let lamp = ObjectKind::Lamp(LampKind::Ceiling);
    assert_eq!(reg.resolve(None, "light", &st("on"), &lamp).id(), "light");
}

/// L2 (ADR 0052): a lamp on a smart plug (a lamp object bound to a `switch`) is a light
/// source too: on = warm white at full brightness (what the lamp light reads from the
/// emissive), off = no light. Other objects on a switch keep the accent.
#[test]
fn a_lamp_on_a_switch_lights_warm_white() {
    let reg = DeviceRegistry::builtin();
    let lamp = ObjectKind::Lamp(LampKind::FloorLamp);
    for domain in ["switch", "input_boolean"] {
        let k = reg.resolve(None, domain, &st("on"), &lamp);
        assert_eq!(k.id(), "switch", "still a switch (icon, panel)");
        let on = k.visual_on(&st("on"), &lamp);
        assert_eq!(on.emissive, [1.0, 0.82, 0.48, 1.0], "{domain}");
        assert_eq!(k.visual_on(&st("off"), &lamp).emissive[3], 0.0);
    }
    let plain = reg.resolve(None, "switch", &st("on"), &ObjectKind::Box);
    assert_eq!(
        plain.visual_on(&st("on"), &ObjectKind::Box),
        plain.visual(&st("on")),
        "a plug without a lamp keeps its accent"
    );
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

fn with_class(state: &str, class: &str) -> EntityState {
    let mut s = st(state);
    s.attributes = vec![(
        "device_class".into(),
        floorlight_protocol::AttrValue::Str(class.into()),
    )];
    s
}

#[test]
fn contacts_resolve_and_open() {
    let reg = DeviceRegistry::builtin();
    for class in ["door", "window", "opening", "garage_door"] {
        let k = reg.resolve(
            None,
            "binary_sensor",
            &with_class("on", class),
            &ObjectKind::Box,
        );
        assert_eq!(k.id(), "contact", "{class}");
        assert_eq!(k.visual(&with_class("on", class)).open, 1.0);
        assert_eq!(k.visual(&with_class("off", class)).open, 0.0);
        assert_eq!(k.visual(&with_class("unavailable", class)).open, 0.0);
    }
    let contact = reg.by_id("contact").unwrap();
    let rep = replica_with("binary_sensor.door", "off");
    assert!(
        contact.on_tap(&rep, &r("binary_sensor.door")).is_none(),
        "read-only"
    );
}

#[test]
fn read_only_on_off_entities_are_never_switchable() {
    let reg = DeviceRegistry::builtin();
    let k = reg.resolve(
        None,
        "binary_sensor",
        &with_class("on", "motion"),
        &ObjectKind::Box,
    );
    assert_eq!(k.id(), "generic");
    assert_eq!(kind_id(&reg, None, "binary_sensor.x", "on"), "generic");
}
