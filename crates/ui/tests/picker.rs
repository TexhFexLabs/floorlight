//! The entity picker (P2.2.7): search by name, id or domain; filtered to what the object
//! accepts; prefix matches first.

use floorlight_house::{LampKind, ObjectKind, SensorKind};
use floorlight_protocol::{EntityInfo, EntityRef, SourceId};
use floorlight_ui::editor::picker::{EntityPicker, Target, accepts};

fn info(id: &str, name: &str) -> EntityInfo {
    EntityInfo {
        id: EntityRef::new(SourceId(0), id),
        name: name.into(),
        device: None,
        device_id: None,
        platform: None,
        category: None,
        hidden: false,
        area: None,
    }
}

fn items() -> Vec<EntityInfo> {
    vec![
        info("light.kitchen", "Kitchen ceiling"),
        info("switch.kettle", "Kettle"),
        info("light.living", "Living room"),
        info("sensor.kitchen_temp", "Kitchen temperature"),
        info("binary_sensor.front_door", "Front door"),
    ]
}

fn ids(list: &[EntityInfo], found: &[usize]) -> Vec<String> {
    found
        .iter()
        .map(|&i| list[i].id.id.as_str().to_owned())
        .collect()
}

#[test]
fn ranks_prefix_first() {
    let list = items();
    let all = |_: &str| true;
    // "kit": id prefix (none), name prefix (Kitchen …), then other matches
    let found = EntityPicker::filter(&list, "kit", &all);
    assert_eq!(ids(&list, &found), ["light.kitchen", "sensor.kitchen_temp"]);
    // "door": no prefix match, found inside the name
    let found = EntityPicker::filter(&list, "door", &all);
    assert_eq!(ids(&list, &found), ["binary_sensor.front_door"]);
    // id prefix beats name prefix
    let found = EntityPicker::filter(&list, "light", &all);
    assert_eq!(ids(&list, &found), ["light.kitchen", "light.living"]);
    // case-insensitive, matches the domain too
    let found = EntityPicker::filter(&list, "SWITCH", &all);
    assert_eq!(ids(&list, &found), ["switch.kettle"]);
    // empty query lists everything accepted
    assert_eq!(EntityPicker::filter(&list, "", &all).len(), 5);
}

#[test]
fn filters_by_domain() {
    let list = items();
    let lamp = accepts(&Target::Object(ObjectKind::Lamp(LampKind::Ceiling)));
    assert_eq!(
        ids(&list, &EntityPicker::filter(&list, "", &*lamp)),
        ["light.kitchen", "switch.kettle", "light.living"]
    );
    let contact = accepts(&Target::OpeningContact);
    assert_eq!(
        ids(&list, &EntityPicker::filter(&list, "", &*contact)),
        ["binary_sensor.front_door"]
    );
    let climate = accepts(&Target::Object(ObjectKind::Sensor(SensorKind::Climate)));
    assert_eq!(
        ids(&list, &EntityPicker::filter(&list, "", &*climate)),
        ["sensor.kitchen_temp", "binary_sensor.front_door"]
    );
    let block = accepts(&Target::Object(ObjectKind::Box));
    let found = ids(&list, &EntityPicker::filter(&list, "", &*block));
    assert!(found.contains(&"switch.kettle".to_string()));
    assert!(!found.iter().any(|f| f.starts_with("sensor.")));
}

/// F4: door and window contacts (for both opening kinds) are suggested by their device
/// class; lamps get lights and switches; media objects get media players.
#[test]
fn suggests_by_object_kind() {
    use floorlight_ui::editor::picker::suggests;
    let opening = Target::OpeningContact;
    for dc in ["door", "window", "opening", "garage_door"] {
        assert!(suggests(&opening, "binary_sensor", Some(dc)), "{dc}");
    }
    assert!(!suggests(&opening, "binary_sensor", Some("motion")));
    assert!(!suggests(&opening, "binary_sensor", None));
    let contact = Target::Object(ObjectKind::Sensor(SensorKind::Contact));
    assert!(suggests(&contact, "binary_sensor", Some("window")));
    let lamp = Target::Object(ObjectKind::Lamp(LampKind::FloorLamp));
    assert!(suggests(&lamp, "light", None));
    assert!(suggests(&lamp, "switch", None));
    assert!(!suggests(&lamp, "media_player", None));
    assert!(accepts(&lamp)("switch"), "a lamp on a smart plug");
    let tv = Target::Object(ObjectKind::Preset("tv".into()));
    assert!(suggests(&tv, "media_player", None));
    assert!(!suggests(&tv, "light", None));
    let climate = Target::Object(ObjectKind::Sensor(SensorKind::Climate));
    assert!(suggests(&climate, "sensor", Some("temperature")));
    assert!(suggests(&climate, "sensor", Some("humidity")));
    assert!(!suggests(&climate, "sensor", Some("power")));
    let presence = Target::Occupancy;
    assert!(suggests(&presence, "binary_sensor", Some("motion")));
    assert!(!suggests(&Target::Object(ObjectKind::Box), "switch", None));
}

/// Review I1: a room's climate slot suggests only its own sensor type (by device class,
/// or by unit when the sensor has no class); a generic value slot takes every climate
/// class.
#[test]
fn climate_slots_suggest_only_their_sensor_type() {
    use floorlight_house::edit::ClimateSlot;
    use floorlight_ui::editor::picker::{class_hint, suggests};
    let t = Target::Climate(ClimateSlot::Temperature);
    assert!(suggests(&t, "sensor", Some("temperature")));
    assert!(!suggests(&t, "sensor", Some("humidity")), "no hygrometer");
    assert!(!suggests(&t, "sensor", Some("carbon_dioxide")));
    let h = Target::Climate(ClimateSlot::Humidity);
    assert!(suggests(&h, "sensor", Some("humidity")));
    assert!(!suggests(&h, "sensor", Some("temperature")));
    let c = Target::Climate(ClimateSlot::Co2);
    assert!(suggests(&c, "sensor", Some("carbon_dioxide")));
    assert!(!suggests(&c, "sensor", Some("humidity")));
    let v = Target::Climate(ClimateSlot::Value(0));
    for class in ["temperature", "humidity", "carbon_dioxide"] {
        assert!(suggests(&v, "sensor", Some(class)), "{class}");
    }
    assert!(!suggests(&v, "sensor", Some("power")));
    // a sensor without a device class is read by its unit
    assert_eq!(class_hint(None, Some("°C")), Some("temperature"));
    assert_eq!(class_hint(None, Some("ppm")), Some("carbon_dioxide"));
    assert_eq!(class_hint(None, Some("%")), Some("humidity"));
    assert_eq!(class_hint(Some("battery"), Some("%")), Some("battery"));
    assert_eq!(class_hint(Some("window"), None), Some("window"));
    assert_eq!(class_hint(None, Some("W")), None);
}

/// F4: the suggested entities come first, then every other accepted one; a search keeps
/// the split and ranks inside each part.
#[test]
fn suggested_section_first_and_kept_while_searching() {
    let list = vec![
        info("binary_sensor.hall_motion", "Hall motion"),
        info("binary_sensor.kitchen_window", "Kitchen window"),
        info("binary_sensor.front_door", "Front door"),
        info("binary_sensor.kitchen_leak", "Kitchen leak"),
    ];
    let dc = |e: &EntityInfo| match e.id.id.as_str() {
        "binary_sensor.kitchen_window" => Some("window"),
        "binary_sensor.front_door" => Some("door"),
        "binary_sensor.hall_motion" => Some("motion"),
        _ => None,
    };
    let target = Target::OpeningContact;
    let acc = accepts(&target);
    let sug =
        |e: &EntityInfo| floorlight_ui::editor::picker::suggests(&target, e.id.domain(), dc(e));
    let s = EntityPicker::sections(&list, "", &*acc, &sug);
    assert_eq!(
        ids(&list, &s.suggested),
        ["binary_sensor.kitchen_window", "binary_sensor.front_door"]
    );
    assert_eq!(
        ids(&list, &s.other),
        ["binary_sensor.hall_motion", "binary_sensor.kitchen_leak"]
    );
    let s = EntityPicker::sections(&list, "kitchen", &*acc, &sug);
    assert_eq!(ids(&list, &s.suggested), ["binary_sensor.kitchen_window"]);
    assert_eq!(ids(&list, &s.other), ["binary_sensor.kitchen_leak"]);
}

/// Runs `frames` passes of the picker window at `size`; returns the dialog's rect and
/// last output.
fn picker_pass(
    e: &mut floorlight_ui::editor::Editor,
    ctx: &egui::Context,
    items: &[EntityInfo],
    replica: Option<&floorlight_core::Replica>,
    size: egui::Vec2,
    frames: usize,
) -> (egui::Rect, egui::FullOutput) {
    let i18n = floorlight_ui::I18n::new("de");
    let mut last = None;
    for _ in 0..frames {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            },
            |ui| {
                e.show_picker(
                    ui.ctx(),
                    &i18n,
                    Some((floorlight_protocol::ListSource::Registry, items)),
                    false,
                    replica,
                )
            },
        );
        out.textures_delta.clear();
        last = Some(out);
    }
    let id = egui::Id::unique("ds-dialog").with("entity-picker");
    let rect = ctx.memory(|m| m.area_rect(id)).expect("the picker");
    (rect, last.expect("at least one frame"))
}

fn picker_rect(
    e: &mut floorlight_ui::editor::Editor,
    ctx: &egui::Context,
    items: &[EntityInfo],
    size: egui::Vec2,
    frames: usize,
) -> egui::Rect {
    picker_pass(e, ctx, items, None, size, frames).0
}

fn collect_texts(out: &egui::FullOutput) -> Vec<String> {
    fn walk(s: &egui::Shape, out: &mut Vec<String>) {
        match s {
            egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out_texts = Vec::new();
    for c in &out.shapes {
        walk(&c.shape, &mut out_texts);
    }
    out_texts
}

/// F3: the picker is at least 720 px wide (capped to the screen), shows at least eight
/// rows, and does not collapse to one row after a search is typed and cleared.
#[test]
fn picker_is_wide_and_tall_and_keeps_its_height() {
    let house =
        floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
            .unwrap();
    let items: Vec<EntityInfo> = (0..30)
        .map(|i| info(&format!("light.l{i:02}"), &format!("Lamp {i}")))
        .collect();
    let mut e = floorlight_ui::editor::Editor::new(&house, glam::Vec2::new(1280.0, 800.0));
    e.open_picker(
        "eg".into(),
        floorlight_house::edit::EntityTarget::Object("lamp1".into()),
        Target::Object(ObjectKind::Lamp(LampKind::Ceiling)),
    );
    let ctx = egui::Context::default();
    let big = egui::vec2(1280.0, 800.0);
    let full = picker_rect(&mut e, &ctx, &items, big, 3);
    assert!(full.width() >= 720.0, "{full:?}");
    let rows = 8.0 * floorlight_ui::ds::nav::palette::TWO_LINE_ROW_H;
    assert!(full.height() >= rows, "eight rows: {full:?}");
    // a search with one hit: short is fine
    e.picker.as_mut().unwrap().query = "l07".into();
    let one = picker_rect(&mut e, &ctx, &items, big, 3);
    assert!(one.height() < full.height(), "{one:?}");
    // cleared: back to the full height
    e.picker.as_mut().unwrap().query.clear();
    let again = picker_rect(&mut e, &ctx, &items, big, 3);
    assert!(
        (again.height() - full.height()).abs() < 1.0,
        "{again:?} vs {full:?}"
    );
    // a phone in portrait and landscape: never wider or taller than the screen (review M6)
    let small = egui::vec2(390.0, 700.0);
    let phone = picker_rect(&mut e, &ctx, &items, small, 3);
    assert!(
        phone.width() <= 390.0 && phone.height() <= 700.0,
        "{phone:?}"
    );
    let land = egui::vec2(844.0, 390.0);
    let phone_land = picker_rect(&mut e, &ctx, &items, land, 3);
    assert!(
        phone_land.width() <= 844.0 && phone_land.height() <= 390.0,
        "landscape phone: {phone_land:?}"
    );
}

/// Review M6, M7, N10: with a replica carrying a matching `device_class`, both section
/// headers render, and the dialog still fits a landscape phone viewport.
#[test]
fn picker_renders_suggested_headers_and_fits_landscape() {
    use floorlight_protocol::{AttrValue, EntityState, ServerMsg};
    let house =
        floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
            .unwrap();
    let items = vec![
        info("binary_sensor.win_1", "Living window"),
        info("binary_sensor.motion_1", "Hall motion"),
    ];
    let mut rep = floorlight_core::Replica::new();
    rep.apply(
        &ServerMsg::Snapshot {
            entities: vec![
                (
                    EntityRef::new(SourceId(0), "binary_sensor.win_1"),
                    EntityState {
                        state: "off".into(),
                        attributes: vec![("device_class".into(), AttrValue::Str("window".into()))],
                        last_changed: 0.0,
                        last_updated: 0.0,
                    },
                ),
                (
                    EntityRef::new(SourceId(0), "binary_sensor.motion_1"),
                    EntityState {
                        state: "off".into(),
                        attributes: vec![("device_class".into(), AttrValue::Str("motion".into()))],
                        last_changed: 0.0,
                        last_updated: 0.0,
                    },
                ),
            ],
        },
        0,
    );
    let mut e = floorlight_ui::editor::Editor::new(&house, glam::Vec2::new(1280.0, 800.0));
    e.open_picker(
        "eg".into(),
        floorlight_house::edit::EntityTarget::OpeningContact("w1".into(), "o1".into()),
        Target::OpeningContact,
    );
    let ctx = egui::Context::default();
    let (rect, out) = picker_pass(
        &mut e,
        &ctx,
        &items,
        Some(&rep),
        egui::vec2(844.0, 390.0),
        3,
    );
    assert!(rect.height() <= 390.0, "landscape with headers: {rect:?}");
    let texts = collect_texts(&out);
    assert!(
        texts.iter().any(|t| t == "PASSEND"),
        "suggested header: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t == "ALLE ANDEREN"),
        "other header: {texts:?}"
    );
}

#[test]
fn at_most_50_results() {
    let list: Vec<EntityInfo> = (0..80).map(|i| info(&format!("light.l{i}"), "x")).collect();
    assert_eq!(EntityPicker::filter(&list, "", &|_: &str| true).len(), 50);
}
