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
        area: None,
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

/// The device class an entity id hints at (the tests' stand-in for the replica).
fn dc_of(e: &EntityRef) -> Option<&'static str> {
    let id = e.id.as_str();
    [
        "temperature",
        "humidity",
        "pressure",
        "wind_speed",
        "battery",
    ]
    .into_iter()
    .find(|c| id.ends_with(c))
}

/// A HydroNode station, a weather station device, a weather entity without a device and
/// two other devices.
fn station_list() -> Vec<EntityInfo> {
    let hn = Some(("hn", "Garden"));
    let ws = Some(("ws", "Balcony station"));
    let mut v = vec![
        info("sensor.a_power", "Plug power", Some(("plug", "Alpha plug"))),
        info(
            "sensor.garden_bme_temperature",
            "Garden BME Temperature",
            hn,
        ),
        info("sensor.garden_incidents_open", "Garden Incidents open", hn),
        info("sensor.garden_bme_analysis", "Garden BME Analysis", hn),
        info("sensor.balcony_wind_speed", "Wind", ws),
        info("sensor.balcony_temperature", "Temperature", ws),
        info("sensor.balcony_humidity", "Humidity", ws),
        info("sensor.balcony_pressure", "Pressure", ws),
        info("sensor.balcony_battery", "Battery", ws),
        info("weather.forecast_home", "Forecast Home", None),
        info("sensor.b_x", "B", Some(("zz", "Beta"))),
    ];
    for e in &mut v {
        if e.device_id.as_deref() == Some("hn") {
            e.platform = Some("hydronode".into());
        }
        if e.id.id.as_str() == "sensor.balcony_battery" {
            e.category = Some("diagnostic".into());
        }
    }
    v
}

/// F5: HydroNode stations first, then weather stations (a `weather.*` entity or a device
/// with temperature, humidity, pressure and wind), then every other device.
#[test]
fn station_choices_put_hydronode_and_weather_first() {
    use floorlight_ui::editor::picker::{StationGroup, station_choices};
    let list = station_list();
    let c = station_choices(&list, &dc_of);
    let got: Vec<(StationGroup, &str)> = c.iter().map(|c| (c.group, &*c.id)).collect();
    assert_eq!(
        got,
        [
            (StationGroup::HydroNode, "hn"),
            (StationGroup::Weather, "ws"),
            (StationGroup::Weather, "entity:weather.forecast_home"),
            (StationGroup::Other, "plug"),
            (StationGroup::Other, "zz"),
        ]
    );
    assert_eq!(&*c[0].name, "Garden");
    assert_eq!(&*c[2].name, "Forecast Home");
}

/// Review M10: HydroNode over MQTT may split its station across sibling devices (or
/// deviceless entities) sharing the `<station>_` prefix; sibling devices group under
/// HydroNode, while a non-HydroNode device keeps its `*_analysis` sensor.
#[test]
fn hydronode_mqtt_siblings_and_non_hydronode_analysis() {
    use floorlight_ui::editor::picker::{StationGroup, station_choices, station_values};
    let mut list = vec![
        info(
            "sensor.terrace_incidents_open",
            "Terrace Incidents open",
            Some(("mqtt_inc", "Terrace Hub")),
        ),
        info(
            "sensor.terrace_bme_temperature",
            "Terrace BME Temperature",
            Some(("mqtt_bme", "Terrace BME")),
        ),
        info(
            "sensor.terrace_bme_analysis",
            "Terrace BME Analysis",
            Some(("mqtt_bme", "Terrace BME")),
        ),
        info(
            "sensor.pool_analysis",
            "Pool Analysis",
            Some(("pool_dev", "Pool")),
        ),
        info(
            "sensor.pool_temperature",
            "Pool Temperature",
            Some(("pool_dev", "Pool")),
        ),
    ];
    for e in &mut list[..3] {
        e.platform = Some("mqtt".into());
    }
    let choices = station_choices(&list, &dc_of);
    let groups: Vec<(StationGroup, &str)> = choices.iter().map(|c| (c.group, &*c.id)).collect();
    assert_eq!(
        groups,
        [
            (StationGroup::HydroNode, "mqtt_bme"),
            (StationGroup::HydroNode, "mqtt_inc"),
            (StationGroup::Other, "pool_dev"),
        ],
        "both MQTT sibling devices belong to HydroNode"
    );
    // HydroNode drops its `_analysis` sensor from shown values
    let hn_shown = station_values(
        &list,
        &[
            r("sensor.terrace_bme_temperature"),
            r("sensor.terrace_bme_analysis"),
        ],
        &dc_of,
    );
    assert_eq!(hn_shown, [r("sensor.terrace_bme_temperature")]);
    // a non-HydroNode device keeps its `_analysis` sensor
    let pool_shown = station_values(
        &list,
        &[r("sensor.pool_temperature"), r("sensor.pool_analysis")],
        &dc_of,
    );
    assert_eq!(
        pool_shown,
        [r("sensor.pool_temperature"), r("sensor.pool_analysis")]
    );
}

/// F5: choosing a device shows all of its values at once (diagnostics and HydroNode's
/// incident and analysis entities stay bound for the profile, but are not listed as
/// values); a weather entity binds alone.
#[test]
fn choosing_a_station_shows_all_its_values() {
    use floorlight_ui::editor::station_form::StationForm;
    let list = station_list();
    let mut f = StationForm::new("eg".into(), "st".into(), None);
    f.choose(&list, "ws", &dc_of);
    assert_eq!(f.device.as_deref(), Some("ws"));
    assert_eq!(
        f.shown,
        [
            r("sensor.balcony_temperature"),
            r("sensor.balcony_humidity"),
            r("sensor.balcony_pressure"),
            r("sensor.balcony_wind_speed"),
        ],
        "every value, in the weather order"
    );
    assert!(f.entities.contains(&r("sensor.balcony_battery")));
    f.choose(&list, "hn", &dc_of);
    assert_eq!(f.shown, [r("sensor.garden_bme_temperature")]);
    assert_eq!(
        f.entities.len(),
        3,
        "incidents and analysis for the profile"
    );
    f.choose(&list, "entity:weather.forecast_home", &dc_of);
    assert_eq!(f.device, None);
    assert_eq!(f.entities, [r("weather.forecast_home")]);
    assert_eq!(f.shown, [r("weather.forecast_home")]);
}

/// F5: a `weather.*` entity in the station panel shows its current values (never the
/// forecast) besides its condition.
#[test]
fn weather_entity_values_for_the_panel() {
    use floorlight_ui::overlay::station::weather_values;
    let s = st(
        "cloudy",
        vec![
            ("temperature", AttrValue::Num(4.5000001)),
            ("temperature_unit", AttrValue::Str("°C".into())),
            ("humidity", AttrValue::Num(81.0)),
            ("pressure", AttrValue::Num(1013.25)),
            ("pressure_unit", AttrValue::Str("hPa".into())),
            ("wind_speed", AttrValue::Num(12.3)),
            ("wind_speed_unit", AttrValue::Str("km/h".into())),
            ("forecast", AttrValue::List(vec![])),
        ],
    );
    let v = weather_values(&s, "de");
    let got: Vec<(&str, String, String)> = v
        .iter()
        .map(|w| (w.key, w.value.clone(), w.unit.clone()))
        .collect();
    assert_eq!(
        got,
        [
            ("temperature", "4,5".to_owned(), "°C".to_owned()),
            ("humidity", "81".to_owned(), "%".to_owned()),
            ("pressure", "1013,25".to_owned(), "hPa".to_owned()),
            ("wind_speed", "12,3".to_owned(), "km/h".to_owned()),
        ]
    );
    // Review M3: the weather condition tile is translated in DE and EN
    let rep = replica(vec![(
        "weather.home",
        st(
            "partlycloudy",
            vec![("friendly_name", AttrValue::Str("Wetter".into()))],
        ),
    )]);
    let de = floorlight_ui::I18n::new("de");
    let en = floorlight_ui::I18n::new("en");
    assert_eq!(
        station_lines(&rep, &binding(&["weather.home"]), &de),
        ["Wetter: Teilweise bewölkt"]
    );
    assert_eq!(
        station_lines(&rep, &binding(&["weather.home"]), &en),
        ["Wetter: Partly cloudy"]
    );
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
    let en = floorlight_ui::I18n::new("en");
    let lines = station_lines(&rep, &binding(&["sensor.wind", "sensor.temp"]), &en);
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
    let en = floorlight_ui::I18n::new("en");
    let lines = station_lines(&rep, &binding(&["weather.home"]), &en);
    assert_eq!(lines, ["Home: Sunny"]);
    assert!(lines.iter().all(|l| !l.contains("30")), "no forecast");
}

#[test]
fn outdoor_station_is_placed_outside_the_walls() {
    let mut h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    h.floors[0].objects.push(Object {
        appliance: None,
        room_switch: true,
        motion: None,
        power: None,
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

/// Where the text `want` was painted (its centre).
fn painted(out: &egui::FullOutput, want: &str) -> Option<egui::Pos2> {
    fn walk(s: &egui::Shape, want: &str, found: &mut Option<egui::Pos2>) {
        match s {
            egui::Shape::Text(t) if t.galley.text() == want => {
                *found = Some(t.visual_bounding_rect().center());
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, want, found)),
            _ => {}
        }
    }
    let mut found = None;
    for c in &out.shapes {
        walk(&c.shape, want, &mut found);
    }
    found
}

/// F5 flow: the station form lists the stations by group; a click on the weather
/// station binds it whole, and OK stores every value.
#[test]
fn station_form_binds_a_whole_station_in_one_click() {
    use floorlight_house::edit::EditCommand;
    let house = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    let mut e = floorlight_ui::editor::Editor::new(&house, glam::Vec2::new(1440.0, 900.0));
    e.open_station_form("eg".into(), "st".into(), None);
    let list = station_list();
    let i18n = floorlight_ui::I18n::new("en");
    let ctx = egui::Context::default();
    let frame = |e: &mut floorlight_ui::editor::Editor, events: Vec<egui::Event>| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1440.0, 900.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                e.show_station_form(
                    ui.ctx(),
                    &i18n,
                    Some((floorlight_protocol::ListSource::Registry, &list)),
                    None,
                )
            },
        );
        out.textures_delta.clear();
        out
    };
    let click = |p: egui::Pos2, pressed: bool| egui::Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut e, vec![]);
    let out = frame(&mut e, vec![]);
    let hydro = painted(&out, "HydroNode").expect("the HydroNode group");
    let weather = painted(&out, "Weather stations").expect("the weather group");
    assert!(hydro.y < weather.y, "HydroNode first");
    let at = painted(&out, "Balcony station").expect("the weather station");
    frame(&mut e, vec![egui::Event::PointerMoved(at), click(at, true)]);
    frame(&mut e, vec![click(at, false)]);
    let form = e.station_form.as_ref().expect("still open");
    assert_eq!(form.device.as_deref(), Some("ws"));
    assert_eq!(form.shown.len(), 4);
    // Review N5: clicking the already-selected station keeps the user's customised values
    e.station_form
        .as_mut()
        .unwrap()
        .toggle_shown(&r("sensor.balcony_wind_speed"));
    assert_eq!(e.station_form.as_ref().unwrap().shown.len(), 3);
    let out = frame(&mut e, vec![]);
    let again = painted(&out, "Balcony station").expect("still listed");
    frame(
        &mut e,
        vec![egui::Event::PointerMoved(again), click(again, true)],
    );
    frame(&mut e, vec![click(again, false)]);
    assert_eq!(
        e.station_form.as_ref().unwrap().shown.len(),
        3,
        "re-clicking the selected station does not discard hidden values"
    );
    // Review N7: searching by integration name ("hydronode") finds its station
    e.station_form.as_mut().unwrap().query = "hydronode".into();
    let out = frame(&mut e, vec![]);
    assert!(
        painted(&out, "Garden").is_some(),
        "platform search finds HydroNode station"
    );
    assert!(painted(&out, "Balcony station").is_none());
    e.station_form.as_mut().unwrap().query.clear();
    // the dialog grew: one pass to measure it, one to place it
    frame(&mut e, vec![]);
    let out = frame(&mut e, vec![]);
    let ok = painted(&out, "OK").expect("OK");
    frame(&mut e, vec![egui::Event::PointerMoved(ok), click(ok, true)]);
    frame(&mut e, vec![click(ok, false)]);
    let Some(EditCommand::SetStation {
        binding: Some(b), ..
    }) = e.pending.pop()
    else {
        panic!("no SetStation queued");
    };
    assert_eq!(b.device.as_deref(), Some("ws"));
    assert_eq!(b.shown.len(), 3);
    assert_eq!(b.entities.len(), 5, "the battery stays bound");
}
