//! Detail panel frame v2 (P8.4.1, design spec §5.2): header with kind and position, prev /
//! next through the same kind, room sensor rows, "changed … ago", docked left on Desktop,
//! a bottom sheet on Compact and Phone.

mod common;

use common::*;
use floorlight_house::ObjectId;
use floorlight_ui::I18n;
use floorlight_ui::panel::changed_ago;

const LAMPS: &str = r#"                Object(id: "lamp2", kind: Lamp(Pendant), pos: (1.0, 1.0, 2.0), yaw: 0.0, size: (0.3, 0.3, 0.4), entity: Some(Entity("light.b"))),
                Object(id: "lamp3", kind: Lamp(Spot), pos: (2.0, 1.0, 2.2), yaw: 0.0, size: (0.1, 0.1, 0.1), entity: Some(Entity("light.c"))),
                Object(id: "t_in", kind: Sensor(Climate), pos: (2.0, 2.0, 1.0), yaw: 0.0, size: (0.1, 0.1, 0.1), entity: Some(Entity("sensor.inside"))),
                Object(id: "t_out", kind: Sensor(Climate), pos: (9.0, 9.0, 1.0), yaw: 0.0, size: (0.1, 0.1, 0.1), entity: Some(Entity("sensor.outside"))),"#;

fn light(
    id: &str,
    name: &str,
) -> (
    floorlight_protocol::EntityRef,
    floorlight_protocol::EntityState,
) {
    (eref(id), state("on", &[("friendly_name", name)]))
}

fn temp(
    id: &str,
    v: &str,
) -> (
    floorlight_protocol::EntityRef,
    floorlight_protocol::EntityState,
) {
    (
        eref(id),
        state(
            v,
            &[
                ("device_class", "temperature"),
                ("unit_of_measurement", "°C"),
                ("friendly_name", id),
            ],
        ),
    )
}

fn entities() -> Vec<(
    floorlight_protocol::EntityRef,
    floorlight_protocol::EntityState,
)> {
    vec![
        light("light.demo", "Alpha"),
        light("light.b", "Bravo"),
        light("light.c", "Charlie"),
        temp("sensor.inside", "21.4"),
        temp("sensor.outside", "5.0"),
    ]
}

fn open(size: (u32, u32)) -> (floorlight_ui::app::shell::Shell, FakeHost) {
    let (mut shell, server, mut host) =
        shell_with(house_with_objects(LAMPS), size, entities(), "en");
    std::mem::forget(server);
    settle(&mut shell, &mut host);
    shell.ui.panel = Some(floorlight_ui::DetailPanel::new("lamp1".into()));
    for i in 0..20 {
        shell.ui_pass_for_test(100 + i * 33, &mut host);
    }
    (shell, host)
}

#[test]
fn prev_next_cycles_same_kind_and_wraps() {
    let (shell, _) = open((1440, 900));
    let house = &shell.scene.house;
    let next = |id: &str, dir| {
        shell
            .state
            .kind_cycle(house, &ObjectId::from(id), dir)
            .map(|o| o.to_string())
    };
    // lamps by room, then name: Alpha (lamp1), Bravo (lamp2), Charlie (lamp3); sensors skipped
    assert_eq!(next("lamp1", 1).as_deref(), Some("lamp2"));
    assert_eq!(next("lamp2", 1).as_deref(), Some("lamp3"));
    assert_eq!(next("lamp3", 1).as_deref(), Some("lamp1"), "wraps");
    assert_eq!(next("lamp1", -1).as_deref(), Some("lamp3"), "wraps back");
}

#[test]
fn position_label_counts_kind() {
    let (mut shell, mut host) = open((1440, 900));
    let out = shell.ui_pass_for_test(2_000, &mut host);
    let t = texts(&out);
    assert!(t.iter().any(|t| t == "Light 1 of 3"), "{t:?}");
    // the ▶ button moves to the next lamp
    let next = shell.ui.panel_next_rect.expect("next button");
    click(&mut shell, &mut host, next.center(), 2_100);
    shell.ui_pass_for_test(2_200, &mut host);
    assert_eq!(shell.ui.panel.as_ref().unwrap().object.as_str(), "lamp2");
}

#[test]
fn room_rows_list_bound_sensors_of_room_only() {
    let (mut shell, mut host) = open((1440, 900));
    let out = shell.ui_pass_for_test(2_000, &mut host);
    let t = texts(&out);
    assert!(t.iter().any(|t| t == "In the room · Living"), "{t:?}");
    assert!(t.iter().any(|t| t == "21.4 °C"), "{t:?}");
    assert!(
        !t.iter().any(|t| t == "5.0 °C" || t == "5 °C"),
        "outside the room: {t:?}"
    );
}

#[test]
fn changed_ago_uses_last_changed() {
    let i = I18n::new("en");
    let now_ms = 1_800_000_000_000;
    let three_min = (now_ms as f64) / 1000.0 - 180.0;
    assert_eq!(
        changed_ago(&i, three_min, now_ms).as_deref(),
        Some("Changed 3 min ago")
    );
    assert_eq!(
        changed_ago(&i, (now_ms as f64) / 1000.0 - 20.0, now_ms).as_deref(),
        Some("Changed just now")
    );
    assert_eq!(
        changed_ago(&i, (now_ms as f64) / 1000.0 - 7_200.0, now_ms).as_deref(),
        Some("Changed 2 h ago")
    );
    assert_eq!(changed_ago(&i, 0.0, now_ms), None, "unknown");
    let de = I18n::new("de");
    assert_eq!(
        changed_ago(&de, three_min, now_ms).as_deref(),
        Some("Geändert vor 3 Min.")
    );
    // plurals (P8.8.5)
    let day = (now_ms as f64) / 1000.0 - 86_400.0 - 60.0;
    assert_eq!(
        changed_ago(&de, day, now_ms).as_deref(),
        Some("Geändert vor 1 Tag")
    );
    assert_eq!(
        changed_ago(&i, day, now_ms).as_deref(),
        Some("Changed 1 day ago")
    );
}

#[test]
fn desktop_docks_left_and_shifts_stage() {
    let (shell, _) = open((1440, 900));
    let free = shell.ui.egui_free_rect.expect("free rect");
    assert!(
        free.min.x >= 360.0,
        "the stage starts right of the panel: {free:?}"
    );
    let r = shell.ui.panel_rect.expect("panel rect");
    let rail = shell.ui.rail_rect.unwrap();
    assert!(
        (r.min.x - rail.max.x - 20.0).abs() < 1.0,
        "docked left: {r:?}"
    );
    assert!((r.width() - 330.0).abs() < 1.0, "{r:?}");
}

#[test]
fn compact_uses_sheet() {
    let (shell, _) = open((820, 1000));
    let r = shell.ui.panel_rect.expect("panel rect");
    assert!((r.max.y - 1000.0).abs() < 1.0, "at the bottom: {r:?}");
    assert!(r.width() > 700.0, "full width: {r:?}");
}

#[test]
fn resize_desktop_to_phone_keeps_panel_open_as_sheet() {
    let (mut shell, mut host) = open((1440, 900));
    shell.set_window((390, 844), 1.0);
    host.size = (390.0, 844.0);
    for i in 0..20 {
        shell.ui_pass_for_test(3_000 + i * 33, &mut host);
    }
    assert!(shell.ui.panel.is_some(), "still open");
    let r = shell.ui.panel_rect.expect("panel rect");
    assert!(
        r.max.y <= 844.5 && r.min.x >= -0.5 && r.max.x <= 390.5,
        "on screen: {r:?}"
    );
    assert!(r.width() > 380.0, "a sheet: {r:?}");
}

/// Preview 4: room labels and callouts stay behind the docked detail panel; the overlays
/// are clipped to the stage right of it.
#[test]
fn overlays_are_clipped_off_the_docked_panel() {
    let (mut shell, mut host) = open((1440, 900));
    let out = shell.ui_pass_for_test(2_000, &mut host);
    let panel = shell.ui.panel_rect.expect("docked panel");
    fn has_text(s: &egui::Shape, label: &str) -> bool {
        match s {
            egui::Shape::Text(t) => t.galley.text() == label,
            egui::Shape::Vec(v) => v.iter().any(|s| has_text(s, label)),
            _ => false,
        }
    }
    let labels: Vec<_> = out
        .shapes
        .iter()
        .filter(|c| has_text(&c.shape, "LIVING"))
        .collect();
    assert!(!labels.is_empty(), "the room label is drawn");
    for c in labels {
        assert!(
            c.clip_rect.min.x >= panel.max.x - 0.5,
            "room label clip {:?} reaches under the panel {panel:?}",
            c.clip_rect
        );
    }
}
