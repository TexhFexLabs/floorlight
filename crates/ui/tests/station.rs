//! The station widget (P4.3.1): device or manual binding, chosen values in order, current
//! values only, indoors or outdoors.

use floorlight_core::Replica;
use floorlight_house::{
    Entity, Object, ObjectKind, SensorKind, StationBinding, from_ron_str, validate,
};
use floorlight_protocol::{AttrValue, EntityInfo, EntityRef, EntityState, ServerMsg, SourceId};
use floorlight_ui::DeviceRegistry;
use floorlight_ui::editor::picker::{station_devices, station_entities};
use floorlight_ui::overlay::OverlaySet;
use floorlight_ui::overlay::station::station_lines;

fn r(id: &str) -> EntityRef {
    EntityRef::new(SourceId(0), id)
}

fn info(id: &str, name: &str, device: Option<(&str, &str)>) -> EntityInfo {
    EntityInfo {
        id: r(id),
        name: name.into(),
        device: device.map(|(_, n)| n.into()),
        device_id: device.map(|(d, _)| d.into()),
        platform: None,
        category: None,
        hidden: false,
    }
}

fn st(state: &str, attrs: Vec<(&str, AttrValue)>) -> EntityState {
    let mut attributes: Vec<(Box<str>, AttrValue)> =
        attrs.into_iter().map(|(k, v)| (k.into(), v)).collect();
    attributes.sort_by(|a, b| a.0.cmp(&b.0));
    EntityState {
        state: state.into(),
        attributes,
        last_changed: 0.0,
        last_updated: 0.0,
    }
}

#[test]
fn device_binding_lists_its_entities_sorted() {
    let st_ = Some(("dev1", "Garden station"));
    let list = vec![
        info("sensor.wind", "Wind", st_),
        info("sensor.other", "Other", Some(("dev2", "Other device"))),
        info("sensor.temp", "Air temperature", st_),
    ];
    let got = station_entities(&list, "dev1");
    assert_eq!(
        got,
        vec![r("sensor.temp"), r("sensor.wind")],
        "sorted by name"
    );
    let devices = station_devices(&list);
    assert_eq!(devices.len(), 2);
    assert_eq!(&*devices[0].1, "Garden station");
}

#[test]
fn states_fallback_offers_the_manual_list() {
    let list = vec![
        info("sensor.wind", "Wind", None),
        info("weather.home", "Home", None),
    ];
    assert!(
        station_devices(&list).is_empty(),
        "no devices without the registry: the editor offers the manual list"
    );
}

fn replica(entities: Vec<(&str, EntityState)>) -> Replica {
    let mut rep = Replica::new();
    rep.apply(
        &ServerMsg::Snapshot {
            entities: entities.into_iter().map(|(id, s)| (r(id), s)).collect(),
        },
        0,
    );
    rep
}

fn binding(shown: &[&str]) -> StationBinding {
    StationBinding {
        device: None,
        entities: shown.iter().map(|e| Entity((*e).into())).collect(),
        shown: shown.iter().map(|e| Entity((*e).into())).collect(),
        profile: None,
    }
}

#[test]
fn shown_order_is_kept() {
    let rep = replica(vec![
        (
            "sensor.temp",
            st(
                "12.34",
                vec![
                    ("device_class", AttrValue::Str("temperature".into())),
                    ("friendly_name", AttrValue::Str("Temperature".into())),
                ],
            ),
        ),
        (
            "sensor.wind",
            st(
                "3.5",
                vec![
                    ("unit_of_measurement", AttrValue::Str("m/s".into())),
                    ("friendly_name", AttrValue::Str("Wind".into())),
                ],
            ),
        ),
    ]);
    let lines = station_lines(&rep, &binding(&["sensor.wind", "sensor.temp"]), "en");
    assert_eq!(lines, ["Wind: 3.5 m/s", "Temperature: 12.3 °C"]);
}

#[test]
fn only_current_values() {
    let forecast = AttrValue::List(vec![AttrValue::Map(vec![(
        "temperature".into(),
        AttrValue::Num(30.0),
    )])]);
    let rep = replica(vec![(
        "weather.home",
        st(
            "sunny",
            vec![
                ("forecast", forecast),
                ("friendly_name", AttrValue::Str("Home".into())),
                ("temperature", AttrValue::Num(18.0)),
            ],
        ),
    )]);
    let lines = station_lines(&rep, &binding(&["weather.home"]), "en");
    assert_eq!(lines, ["Home: sunny"]);
    assert!(lines.iter().all(|l| !l.contains("30")), "no forecast");
}

#[test]
fn outdoor_station_is_placed_outside_the_walls() {
    let mut h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    h.floors[0].objects.push(Object {
        id: "garden".into(),
        kind: ObjectKind::Sensor(SensorKind::Station),
        pos: (-4.0, -4.0, 0.0),
        yaw: 0.0,
        size: (0.3, 0.3, 1.5),
        entity: None,
        overlay: None,
        fov: None,
        device: None,
        points: vec![],
        remote: None,
        station: Some(binding(&["sensor.wind"])),
        look: None,
        server: None,
        targets: vec![],
    });
    assert!(validate(&h).is_ok());
    let set = OverlaySet::from_house(&h, &DeviceRegistry::builtin());
    assert!(
        set.iter()
            .any(|(_, w)| w.entities().contains(&r("sensor.wind"))),
        "the station gets an overlay"
    );
}

/// P8.4.4: the station's panel uses the panel frame: a KPI tile per bound value (the
/// number and its unit apart), under the "Station" title.
#[test]
fn station_panel_shows_kpi_tiles_in_the_panel_frame() {
    use floorlight_ui::I18n;
    use floorlight_ui::overlay::station::station_body;
    use floorlight_ui::panel::{DetailPanel, PanelInfo, PanelLayout};
    use floorlight_ui::profiles::ProfileRegistry;
    fn walk(s: &egui::Shape, out: &mut Vec<String>) {
        match s {
            egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let rep = replica(vec![
        (
            "sensor.temp",
            st(
                "12.34",
                vec![
                    ("device_class", AttrValue::Str("temperature".into())),
                    ("friendly_name", AttrValue::Str("Temperature".into())),
                ],
            ),
        ),
        (
            "sensor.wind",
            st(
                "3.5",
                vec![
                    ("unit_of_measurement", AttrValue::Str("m/s".into())),
                    ("friendly_name", AttrValue::Str("Wind".into())),
                ],
            ),
        ),
    ]);
    let b = binding(&["sensor.wind", "sensor.temp"]);
    let profiles = ProfileRegistry::builtin();
    let i18n = I18n::new("en");
    let ctx = egui::Context::default();
    let mut panel = DetailPanel::new("station".into());
    let mut texts = Vec::new();
    // past the panel slide and the KPI count-up (300 ms, P8.8.3)
    for i in 0..12 {
        let raw = egui::RawInput {
            time: Some(f64::from(i) * 0.033),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1440.0, 900.0),
            )),
            ..Default::default()
        };
        let mut full = ctx.run_ui(raw, |ui| {
            panel.show_custom(
                ui,
                PanelLayout::Side,
                "Station",
                &PanelInfo::default(),
                &i18n,
                &mut |ui| station_body(ui, &i18n, &rep, &b, &profiles),
            );
        });
        full.textures_delta.clear();
        texts.clear();
        for c in &full.shapes {
            walk(&c.shape, &mut texts);
        }
    }
    // KPI labels are plain text since preview 6 (the mockup), no longer caps eyebrows
    for want in ["Station", "Wind", "3.5", "m/s", "Temperature", "12.3", "°C"] {
        assert!(texts.iter().any(|x| x == want), "{want}: {texts:?}");
    }
}
