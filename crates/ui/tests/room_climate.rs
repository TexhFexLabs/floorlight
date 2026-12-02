//! Rooms take their climate from sensor objects inside them (phase 6 plan, Task 5.F.3).

mod common;

use common::*;
use floorlight_core::Replica;
use floorlight_protocol::{EntityRef, EntityState, ServerMsg};
use floorlight_render::heat::HeatValue;
use floorlight_ui::app::redraw::RedrawPolicy;
use floorlight_ui::climate::effective_climate;
use floorlight_ui::heat::HeatState;

fn obj(id: &str, x: f32, y: f32, entity: &str) -> String {
    format!(
        r#"                Object(id: "{id}", kind: Sensor(Climate), pos: ({x}, {y}, 1.0), yaw: 0.0, size: (0.1, 0.1, 0.1), entity: Some(Entity("{entity}"))),"#
    )
}

fn replica(entities: Vec<(EntityRef, EntityState)>) -> Replica {
    let mut r = Replica::new();
    r.apply(&ServerMsg::Snapshot { entities }, 0);
    r
}

fn temp(id: &str, v: &str) -> (EntityRef, EntityState) {
    (
        eref(id),
        state(
            v,
            &[
                ("device_class", "temperature"),
                ("unit_of_measurement", "°C"),
            ],
        ),
    )
}

#[test]
fn sensor_inside_room_counts() {
    let house = house_with_objects(&obj("t1", 2.0, 2.0, "sensor.a"));
    let v = effective_climate(&house, &replica(vec![temp("sensor.a", "20")]));
    assert_eq!(v.len(), 1);
    assert_eq!((v[0].floor, v[0].room), (0, 0));
    assert_eq!(v[0].temperature, Some(eref("sensor.a")));
}

#[test]
fn explicit_room_climate_wins() {
    let mut house = house_with_objects(&obj("t1", 2.0, 2.0, "sensor.a"));
    house.floors[0].rooms[0].climate = Some(floorlight_house::RoomClimate {
        temperature: Some(floorlight_house::Entity("sensor.explicit".into())),
        ..Default::default()
    });
    let v = effective_climate(
        &house,
        &replica(vec![temp("sensor.a", "20"), temp("sensor.explicit", "21")]),
    );
    assert_eq!(v[0].temperature, Some(eref("sensor.explicit")));
}

#[test]
fn sensor_outside_rooms_has_no_room() {
    let house = house_with_objects(&obj("t1", 9.0, 9.0, "sensor.a"));
    let v = effective_climate(&house, &replica(vec![temp("sensor.a", "20")]));
    assert!(v.is_empty(), "{:?}", v.len());
}

#[test]
fn two_sensors_first_id_wins() {
    let house = house_with_objects(&format!(
        "{}\n{}",
        obj("t2", 2.0, 2.0, "sensor.b"),
        obj("t1", 3.0, 2.0, "sensor.a")
    ));
    let v = effective_climate(
        &house,
        &replica(vec![temp("sensor.a", "20"), temp("sensor.b", "22")]),
    );
    assert_eq!(v[0].temperature, Some(eref("sensor.a")));
}

#[test]
fn humidity_and_co2_by_class_or_unit() {
    let house = house_with_objects(&format!(
        "{}\n{}\n{}",
        obj("h1", 2.0, 2.0, "sensor.h"),
        obj("c1", 2.5, 2.0, "sensor.c"),
        obj("b1", 3.0, 2.0, "sensor.battery")
    ));
    let v = effective_climate(
        &house,
        &replica(vec![
            (
                eref("sensor.h"),
                state(
                    "45",
                    &[("device_class", "humidity"), ("unit_of_measurement", "%")],
                ),
            ),
            (
                eref("sensor.c"),
                state("800", &[("unit_of_measurement", "ppm")]),
            ),
            (
                eref("sensor.battery"),
                state(
                    "80",
                    &[("device_class", "battery"), ("unit_of_measurement", "%")],
                ),
            ),
        ]),
    );
    assert_eq!(v[0].humidity, Some(eref("sensor.h")));
    assert_eq!(v[0].co2, Some(eref("sensor.c")));
    assert_eq!(v[0].temperature, None);
}

#[test]
fn heatmap_fills_from_sensor_objects() {
    let house = house_with_objects(&obj("t1", 2.0, 2.0, "sensor.a"));
    let r = replica(vec![temp("sensor.a", "17")]);
    let mut policy = RedrawPolicy::new();
    let mut h = HeatState::default();
    h.configure(&house, Some(HeatValue::Temperature), &r, &mut policy);
    assert_eq!(h.sources(), 1);
    assert!(policy.is_visible(&eref("sensor.a")));
}

#[test]
fn heat_menu_explains_missing_sources() {
    for (lang, needle) in [
        ("en", "No room has a temperature sensor"),
        ("de", "Kein Raum hat einen Temperatursensor"),
    ] {
        let (mut shell, _server, mut host) =
            shell_with(minimal_house(), (1920, 1080), vec![], lang);
        host.prefs.heatmap = Some(HeatValue::Temperature);
        settle(&mut shell, &mut host);
        let out = shell.ui_pass_for_test(64, &mut host);
        assert!(
            texts(&out).iter().any(|t| t.contains(needle)),
            "{lang}: {:?}",
            texts(&out)
        );
    }
}

#[test]
fn room_badge_appears_from_a_sensor_object() {
    let house = house_with_objects(&obj("t1", 2.0, 2.0, "sensor.a"));
    let (mut shell, _server, mut host) =
        shell_with(house, (1920, 1080), vec![temp("sensor.a", "19.5")], "en");
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(64, &mut host);
    // the room badge shows the room name with the value under it
    let t = texts(&out);
    assert!(t.iter().any(|t| t == "LIVING"), "eyebrow caps: {t:?}");
    assert!(
        t.iter().filter(|t| *t == "19.5 °C").count() >= 2,
        "badge + room badge: {t:?}"
    );
}

/// Owner's choice B6 (after P8.9.5): the room tag is the eyebrow name over the values in
/// mono, the units faint and no " · " between them; one tag per room (no separate name
/// label), standing in the room's back corner as seen from the camera.
#[test]
fn room_tag_shows_name_and_values() {
    let house = house_with_objects(&format!(
        "{}\n{}",
        obj("t1", 2.0, 2.0, "sensor.a"),
        obj("h1", 2.5, 2.0, "sensor.h")
    ));
    let humidity = (
        eref("sensor.h"),
        state(
            "48",
            &[("device_class", "humidity"), ("unit_of_measurement", "%")],
        ),
    );
    let (mut shell, _server, mut host) = shell_with(
        house,
        (1920, 1080),
        vec![temp("sensor.a", "21.4"), humidity],
        "de",
    );
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(64, &mut host);
    let t = texts(&out);
    // one tag for the room: every "LIVING" galley is the same tag (with its halo copies
    // 1.5 px around it), no separate name label elsewhere
    let mut at = Vec::new();
    for c in &out.shapes {
        if let egui::Shape::Text(s) = &c.shape
            && s.galley.text() == "LIVING"
        {
            at.push(s.pos);
        }
    }
    assert!(!at.is_empty(), "{t:?}");
    assert!(
        at.iter().all(|p| p.distance(at[0]) < 4.0),
        "one tag: {at:?}"
    );
    assert!(t.iter().any(|t| t == "21,4 °C  48 %"), "{t:?}");
    assert!(
        !t.iter().any(|t| t.contains("°C ·")),
        "no dot separator: {t:?}"
    );
}
