//! Sensor objects show their value (phase 6 plan, Task 5.F.2).

mod common;

use common::*;
use floorlight_protocol::ClientMsg;
use floorlight_ui::overlay::OverlaySet;
use floorlight_ui::overlay::format::{Status, ValueKind, status};

const SENSOR: &str = r#"                Object(id: "t1", kind: Sensor(Climate), pos: (2.5, 1.0, 1.0), yaw: 0.0, size: (0.1, 0.1, 0.1), entity: Some(Entity("sensor.office_temperature"))),"#;

fn temp(
    v: &str,
) -> (
    floorlight_protocol::EntityRef,
    floorlight_protocol::EntityState,
) {
    (
        eref("sensor.office_temperature"),
        state(
            v,
            &[
                ("unit_of_measurement", "°C"),
                ("device_class", "temperature"),
            ],
        ),
    )
}

/// The badge's area: the overlay whose widget shows the sensor entity.
fn badge_rect(shell: &floorlight_ui::app::shell::Shell) -> egui::Rect {
    // the same set the shell builds: with the replica, so the room badge counts too
    let mut replica = floorlight_core::Replica::new();
    replica.apply(
        &floorlight_protocol::ServerMsg::Snapshot {
            entities: vec![temp("21.5")],
        },
        0,
    );
    let set = OverlaySet::from_house_with_dashboards(
        &house_with_objects(SENSOR),
        &floorlight_ui::DeviceRegistry::builtin(),
        None,
        Some(&replica),
    );
    let (id, _) = set
        .iter()
        .find(|(_, w)| w.priority() == floorlight_ui::overlay::sensor::SENSOR_BADGE_PRIORITY)
        .expect("sensor widget");
    shell
        .egui_ctx()
        .memory(|m| m.area_rect(floorlight_ui::overlay::area_id(id)))
        .expect("sensor badge area")
}

#[test]
fn sensor_object_gets_a_badge() {
    let house = house_with_objects(SENSOR);
    let set = OverlaySet::from_house(&house, &floorlight_ui::DeviceRegistry::builtin());
    let n = set
        .iter()
        .filter(|(_, w)| {
            w.entities()
                .iter()
                .any(|e| e.id.as_str() == "sensor.office_temperature")
        })
        .count();
    assert_eq!(n, 1);
    let (mut shell, _server, mut host) = shell_with(house, (1920, 1080), vec![temp("21.5")], "en");
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(64, &mut host);
    assert!(
        texts(&out).iter().any(|t| t == "21.5 °C"),
        "{:?}",
        texts(&out)
    );
}

#[test]
fn unbound_sensor_has_no_badge() {
    let house = house_with_objects(
        r#"                Object(id: "t1", kind: Sensor(Climate), pos: (2.5, 1.0, 1.0), yaw: 0.0, size: (0.1, 0.1, 0.1)),"#,
    );
    let set = OverlaySet::from_house(&house, &floorlight_ui::DeviceRegistry::builtin());
    let plain = OverlaySet::from_house(&minimal_house(), &floorlight_ui::DeviceRegistry::builtin());
    assert_eq!(set.len(), plain.len());
}

#[test]
fn status_thresholds() {
    assert_eq!(status(ValueKind::Co2, Some(999.0)), Status::Normal);
    assert_eq!(status(ValueKind::Co2, Some(1000.0)), Status::Warn);
    assert_eq!(status(ValueKind::Co2, Some(1400.0)), Status::Alert);
    assert_eq!(status(ValueKind::Humidity, Some(29.0)), Status::Warn);
    assert_eq!(status(ValueKind::Humidity, Some(45.0)), Status::Normal);
    assert_eq!(status(ValueKind::Temperature, Some(15.9)), Status::Warn);
    assert_eq!(status(ValueKind::Temperature, Some(21.0)), Status::Normal);
    assert_eq!(status(ValueKind::Generic, None), Status::Unknown);
}

#[test]
fn badge_click_opens_the_panel_and_requests_history_once() {
    let house = house_with_objects(SENSOR);
    let (mut shell, server, mut host) = shell_with(house, (1920, 1080), vec![temp("21.5")], "en");
    settle(&mut shell, &mut host);
    drain(&server);
    let r = badge_rect(&shell);
    click(&mut shell, &mut host, r.center(), 64);
    assert_eq!(
        shell.ui.panel.as_ref().map(|p| p.object.as_str()),
        Some("t1")
    );
    shell.ui_pass_for_test(80, &mut host);
    let asks: Vec<_> = drain(&server)
        .into_iter()
        .filter(|m| matches!(m, ClientMsg::GetHistory { entities } if entities.iter().any(|e| e.id.as_str() == "sensor.office_temperature")))
        .collect();
    assert_eq!(asks.len(), 1);
    // close and reopen: one more request
    shell.ui.panel = None;
    shell.ui_pass_for_test(96, &mut host);
    let r = badge_rect(&shell);
    click(&mut shell, &mut host, r.center(), 112);
    shell.ui_pass_for_test(128, &mut host);
    let again = drain(&server)
        .into_iter()
        .filter(|m| matches!(m, ClientMsg::GetHistory { .. }))
        .count();
    assert_eq!(again, 1);
}

#[test]
fn sensor_panel_shows_value_and_chart() {
    let house = house_with_objects(SENSOR);
    let (mut shell, _server, mut host) = shell_with(house, (1920, 1080), vec![temp("21.5")], "en");
    shell.ui.panel = Some(floorlight_ui::DetailPanel::new("t1".into()));
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(64, &mut host);
    let t = texts(&out);
    assert!(t.iter().any(|t| t == "21.5 °C"), "{t:?}");
    assert!(t.iter().any(|t| t.contains("No history yet")), "{t:?}");
}
