//! Room labels, climate badges and value formatting (P4.1.3).

use floorlight_core::Replica;
use floorlight_house::{Entity, RoomClimate, from_ron_str};
use floorlight_protocol::{AttrValue, EntityRef, EntityState, SourceId};
use floorlight_render::{CameraPose, OrbitCamera};
use floorlight_ui::DeviceRegistry;
use floorlight_ui::app::redraw::{Class, Redraw, Vis};
use floorlight_ui::app::state::{AppState, house_bounds};
use floorlight_ui::overlay::format::{ValueKind, format_value};
use floorlight_ui::overlay::*;
use glam::Vec2;

fn st(s: &str, unit: Option<&str>) -> EntityState {
    EntityState {
        state: s.into(),
        attributes: unit
            .map(|u| vec![("unit_of_measurement".into(), AttrValue::Str(u.into()))])
            .unwrap_or_default(),
        last_changed: 0.0,
        last_updated: 0.0,
    }
}

fn fmt(s: &EntityState, kind: ValueKind, lang: &str) -> String {
    let mut out = String::from("stale");
    format_value(&mut out, s, kind, lang);
    out
}

#[test]
fn formats_follow_locale_and_unit() {
    let t = st("21.456", Some("°C"));
    assert_eq!(fmt(&t, ValueKind::Temperature, "en"), "21.5 °C");
    assert_eq!(fmt(&t, ValueKind::Temperature, "de"), "21,5 °C");
    assert_eq!(fmt(&st("48.6", None), ValueKind::Humidity, "en"), "49 %");
    assert_eq!(
        fmt(&st("812.0", Some("ppm")), ValueKind::Co2, "en"),
        "812 ppm"
    );
    assert_eq!(
        fmt(&st("3.10", Some("kW")), ValueKind::Generic, "en"),
        "3.1 kW"
    );
    assert_eq!(
        fmt(&st("3.10", Some("kW")), ValueKind::Generic, "de"),
        "3,1 kW"
    );
    assert_eq!(fmt(&st("2.456", None), ValueKind::Generic, "en"), "2.46");
    assert_eq!(fmt(&st("7", None), ValueKind::Generic, "en"), "7");
    assert_eq!(
        fmt(&st("-0.04", None), ValueKind::Temperature, "en"),
        "0.0 °C"
    );
}

#[test]
fn unavailable_shows_a_dash() {
    for s in ["unavailable", "unknown", "", "NaN", "inf", "abc"] {
        assert_eq!(
            fmt(&st(s, Some("°C")), ValueKind::Temperature, "de"),
            "–",
            "{s:?}"
        );
    }
}

fn devices_with_climate() -> floorlight_house::House {
    let mut h = from_ron_str(include_str!("../../../examples/houses/devices.ron")).unwrap();
    h.floors[0].rooms[0].climate = Some(RoomClimate {
        temperature: Some(Entity("sensor.t".into())),
        humidity: Some(Entity("sensor.h".into())),
        co2: Some(Entity("sensor.co2".into())),
        values: vec![Entity("sensor.power".into())],
    });
    h
}

fn view(replica: &Replica, label_dist: f32) -> OverlayView<'_> {
    OverlayView {
        replica,
        density: MarkerDensity::All,
        active_floor: None,
        exploded: false,
        max_dist: OVERLAY_MAX_DIST_M,
        label_dist,
    }
}

#[test]
fn label_appears_only_when_close() {
    // a room without sensors: with them, the badge (which shows the room name) wins
    let house = from_ron_str(include_str!("../../../examples/houses/devices.ron")).unwrap();
    let mut set = OverlaySet::from_house(&house, &DeviceRegistry::builtin());
    let label = set
        .iter()
        .find(|(_, w)| w.needs_zoom())
        .map(|(id, _)| id)
        .expect("a room label");
    let anchor = set.widget(label).anchor();
    let mut camera = OrbitCamera::framing(house_bounds(&house).unwrap());
    let replica = Replica::new();
    let vp = Vec2::new(1280.0, 800.0);
    let shown = |set: &mut OverlaySet, camera: &OrbitCamera| {
        set.update(camera, vp, view(&replica, 12.0))
            .iter()
            .any(|p| p.id == label)
    };
    for (distance, want) in [(15.0, false), (10.0, true)] {
        camera.set_pose(CameraPose {
            target: anchor,
            yaw_deg: 30.0,
            pitch_deg: 50.0,
            distance,
        });
        assert_eq!(shown(&mut set, &camera), want, "at {distance} m");
    }
}

#[test]
fn badge_binds_numeric() {
    let house = devices_with_climate();
    let set = OverlaySet::from_house(&house, &DeviceRegistry::builtin());
    let badge = set
        .iter()
        .find(|(_, w)| w.entities().len() == 4)
        .map(|(_, w)| w)
        .expect("one climate badge");
    assert_eq!(badge.class(), Class::Numeric);
    let mut app = AppState::new(OrbitCamera::framing(house_bounds(&house).unwrap()));
    app.bind_overlays(&set);
    for id in ["sensor.t", "sensor.h", "sensor.co2", "sensor.power"] {
        let e = EntityRef::new(SourceId(0), id);
        assert!(app.policy.is_bound(&e), "{id}");
        app.policy.set_visible(&e, Vis::OVERLAY, true);
        app.policy.on_change(&e, Some(&st("1", None)), 0);
    }
    app.policy.frame_drawn(0);
    let t = EntityRef::new(SourceId(0), "sensor.t");
    assert_eq!(
        app.policy.on_change(&t, Some(&st("2", None)), 10),
        Redraw::At(1_000),
        "numeric cadence"
    );
}

#[test]
fn badge_is_important_at_high_co2() {
    let house = devices_with_climate();
    let set = OverlaySet::from_house(&house, &DeviceRegistry::builtin());
    let (_, badge) = set.iter().find(|(_, w)| w.entities().len() == 4).unwrap();
    let mut replica = Replica::new();
    let snap = |v: &str| floorlight_protocol::ServerMsg::Snapshot {
        entities: vec![(
            EntityRef::new(SourceId(0), "sensor.co2"),
            st(v, Some("ppm")),
        )],
    };
    replica.apply(&snap("900"), 0);
    assert_eq!(badge.importance(&replica), Importance::Normal);
    replica.apply(&snap("1400"), 0);
    assert_eq!(badge.importance(&replica), Importance::Important);
    replica.apply(&snap("unavailable"), 0);
    assert_eq!(badge.importance(&replica), Importance::Normal);
}
