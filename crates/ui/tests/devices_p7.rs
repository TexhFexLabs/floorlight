//! Phase 7 device kinds: cover, climate, fan, lock, triggers (WP7.1).

use floorlight_core::Replica;
use floorlight_house::ObjectKind;
use floorlight_protocol::{
    AttrValue, Command, EntityDiff, EntityRef, EntityState, ServerMsg, SourceId,
};
use floorlight_ui::devices::DeviceRegistry;

fn r(id: &str) -> EntityRef {
    EntityRef::new(SourceId(0), id)
}

fn st(state: &str, attrs: &[(&str, AttrValue)]) -> EntityState {
    let mut attributes: Vec<(Box<str>, AttrValue)> = attrs
        .iter()
        .map(|(k, v)| ((*k).into(), v.clone()))
        .collect();
    attributes.sort_by(|a, b| a.0.cmp(&b.0));
    EntityState {
        state: state.into(),
        attributes,
        last_changed: 0.0,
        last_updated: 0.0,
    }
}

fn replica_with(id: &str, state: EntityState) -> Replica {
    let mut rep = Replica::new();
    rep.apply(
        &ServerMsg::EntityDelta(vec![EntityDiff::Add { id: r(id), state }]),
        0,
    );
    rep
}

fn service(c: &Command) -> (&str, &str) {
    let Command::CallService {
        domain, service, ..
    } = c;
    (domain, service)
}

fn optimistic_state(c: &Command) -> Option<&str> {
    let Command::CallService { optimistic, .. } = c;
    optimistic.as_ref()?.state.as_deref()
}

fn kind_of(id: &str, state: &EntityState) -> &'static str {
    let reg = DeviceRegistry::builtin();
    let e = r(id);
    reg.resolve(None, e.domain(), state, &ObjectKind::Box).id()
}

#[test]
fn cover_resolves_and_taps_open_close() {
    assert_eq!(kind_of("cover.blind", &st("closed", &[])), "cover");
    let reg = DeviceRegistry::builtin();
    let cover = reg.by_id("cover").unwrap();
    let rep = replica_with("cover.blind", st("closed", &[]));
    let c = cover.on_tap(&rep, &r("cover.blind")).unwrap();
    assert_eq!(service(&c), ("cover", "open_cover"));
    assert_eq!(optimistic_state(&c), Some("open"));
    let rep = replica_with("cover.blind", st("open", &[]));
    let c = cover.on_tap(&rep, &r("cover.blind")).unwrap();
    assert_eq!(service(&c), ("cover", "close_cover"));
}

#[test]
fn garage_cover_requires_confirmation() {
    let reg = DeviceRegistry::builtin();
    let cover = reg.by_id("cover").unwrap();
    let garage = st(
        "closed",
        &[("device_class", AttrValue::Str("garage".into()))],
    );
    let gate = st("closed", &[("device_class", AttrValue::Str("gate".into()))]);
    let blind = st(
        "closed",
        &[("device_class", AttrValue::Str("blind".into()))],
    );
    assert!(cover.requires_confirmation(&garage));
    assert!(cover.requires_confirmation(&gate));
    assert!(!cover.requires_confirmation(&blind));
}

#[test]
fn cover_position_command_is_optimistic() {
    let c = floorlight_ui::devices::cover_position_command(&r("cover.blind"), 42.4);
    let Command::CallService {
        service,
        data,
        optimistic,
        ..
    } = &c;
    assert_eq!(service.as_ref(), "set_cover_position");
    assert_eq!(*data, vec![("position".into(), AttrValue::Num(42.0))]);
    let patch = optimistic.as_ref().unwrap();
    assert_eq!(
        patch.set_attrs,
        vec![("current_position".into(), AttrValue::Num(42.0))]
    );
}

#[test]
fn fan_resolves_and_percentage_is_optimistic() {
    assert_eq!(kind_of("fan.ceiling", &st("on", &[])), "fan");
    let c = floorlight_ui::devices::fan_percentage_command(&r("fan.ceiling"), 0.2);
    assert_eq!(service(&c), ("fan", "set_percentage"));
    assert_eq!(optimistic_state(&c), Some("off"), "0 % is off");
    let c = floorlight_ui::devices::fan_percentage_command(&r("fan.ceiling"), 49.6);
    assert_eq!(optimistic_state(&c), Some("on"));
}

#[test]
fn climate_setpoint_and_mode_commands() {
    assert_eq!(kind_of("climate.living", &st("heat", &[])), "climate");
    let reg = DeviceRegistry::builtin();
    let climate = reg.by_id("climate").unwrap();
    assert!(
        climate.tap_opens_panel(),
        "a tap opens the thermostat panel"
    );
    let c =
        floorlight_ui::devices::climate_temperature_command(&r("climate.living"), 21.0 + 0.5, 0.5);
    let Command::CallService {
        service: svc, data, ..
    } = &c;
    assert_eq!(svc.as_ref(), "set_temperature");
    assert_eq!(*data, vec![("temperature".into(), AttrValue::Num(21.5))]);
    let c = floorlight_ui::devices::climate_temperature_command(&r("climate.living"), 21.3, 0.5);
    let Command::CallService { data, .. } = &c;
    assert_eq!(
        *data,
        vec![("temperature".into(), AttrValue::Num(21.5))],
        "rounded to the step"
    );
    let c = floorlight_ui::devices::climate_mode_command(&r("climate.living"), "cool");
    assert_eq!(service(&c), ("climate", "set_hvac_mode"));
    assert_eq!(optimistic_state(&c), Some("cool"));
}

/// Review M2: the climate panel formats numbers through the shared formatter (decimal
/// comma in German).
#[test]
fn climate_panel_uses_german_decimal_comma() {
    use floorlight_ui::devices::PanelCtx;
    use floorlight_ui::panel::PanelMemory;
    fn walk(s: &egui::Shape, out: &mut Vec<String>) {
        match s {
            egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let reg = DeviceRegistry::builtin();
    let climate = reg.by_id("climate").unwrap();
    let id = r("climate.living");
    let state = st(
        "heat",
        &[
            ("current_temperature", AttrValue::Num(21.5)),
            ("temperature", AttrValue::Num(22.5)),
            ("temperature_unit", AttrValue::Str("°C".into())),
        ],
    );
    let rep = replica_with("climate.living", state.clone());
    let i18n = floorlight_ui::I18n::new("de");
    let mut mem = PanelMemory::default();
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let mut pctx = PanelCtx {
            id: &id,
            state: &state,
            replica: Some(&rep),
            i18n: &i18n,
            memory: &mut mem,
            now_ms: 0,
            enabled: true,
            artwork: None,
            object_remote: None,
            camera: None,
        };
        climate.panel(ui, &mut pctx);
    });
    out.textures_delta.clear();
    let mut texts = Vec::new();
    for c in &out.shapes {
        walk(&c.shape, &mut texts);
    }
    assert!(
        texts.iter().any(|t| t.contains("21,5 °C")),
        "current temp in DE: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t == "22,5 °C"),
        "setpoint in DE: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t == "22,5"),
        "stepper in DE: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .all(|t| !t.contains("21.5") && !t.contains("22.5")),
        "no English dots in DE: {texts:?}"
    );
}

#[test]
fn lock_asks_and_toggles() {
    assert_eq!(kind_of("lock.front", &st("locked", &[])), "lock");
    let reg = DeviceRegistry::builtin();
    let lock = reg.by_id("lock").unwrap();
    for s in ["locked", "unlocked", "jammed"] {
        assert!(lock.requires_confirmation(&st(s, &[])), "{s}");
    }
    let rep = replica_with("lock.front", st("locked", &[]));
    let c = lock.on_tap(&rep, &r("lock.front")).unwrap();
    assert_eq!(service(&c), ("lock", "unlock"));
    assert_eq!(optimistic_state(&c), Some("unlocking"));
    assert_eq!(lock.tap_label(&st("locked", &[])), Some("lock-unlock"));
    let rep = replica_with("lock.front", st("unlocked", &[]));
    let c = lock.on_tap(&rep, &r("lock.front")).unwrap();
    assert_eq!(service(&c), ("lock", "lock"));
    assert_eq!(lock.tap_label(&st("unlocked", &[])), Some("lock-lock"));
    let rep = replica_with("lock.front", st("unavailable", &[]));
    assert!(lock.on_tap(&rep, &r("lock.front")).is_none());
}

#[test]
fn trigger_services_by_domain() {
    let reg = DeviceRegistry::builtin();
    for (id, domain, svc) in [
        ("scene.movie", "scene", "turn_on"),
        ("script.goodnight", "script", "turn_on"),
        ("button.doorbell_test", "button", "press"),
        ("input_button.reset", "input_button", "press"),
    ] {
        let s = st("2026-11-30T10:00:00+00:00", &[]);
        assert_eq!(kind_of(id, &s), "trigger", "{id}");
        let rep = replica_with(id, s.clone());
        let t = reg.by_id("trigger").unwrap();
        assert!(!t.requires_confirmation(&s));
        let c = t.on_tap(&rep, &r(id)).unwrap();
        assert_eq!(service(&c), (domain, svc), "{id}");
        assert_eq!(
            optimistic_state(&c),
            None,
            "a trigger has no state to predict"
        );
    }
}
