//! The floating info card (P8.4.4, design spec §5.2): a callout opens it top right, "Hide"
//! closes it, "Open dashboard" switches to the server's dashboard page.

mod common;

use common::*;
use floorlight_protocol::ServerMsg;
use floorlight_protocol::dash::{Dashboards, Metric, ServerDash, Tile};
use floorlight_ui::app::page::Page;
use floorlight_ui::app::shell::Shell;
use floorlight_ui::info_card::InfoTarget;

fn dashboards() -> Dashboards {
    Dashboards {
        servers: vec![ServerDash {
            id: "zima".into(),
            name: "ZimaBoard".into(),
            tiles: vec![
                Tile::new(Metric::CpuPercent, vec![eref("sensor.zima_cpu")]),
                Tile::new(Metric::RamPercent, vec![eref("sensor.zima_ram")]),
                Tile::new(Metric::Temperature, vec![eref("sensor.zima_temp")]),
            ],
        }],
    }
}

fn server_shell() -> (Shell, floorlight_core::ServerEnd, FakeHost) {
    let house = house_with_objects(
        r#"Object(id: "srv1", kind: Server, pos: (2.5, 2.0, 0.0), yaw: 0.0, size: (0.6, 0.8, 1.2), server: Some("zima")),"#,
    );
    let mut temp = state("71", &[("unit_of_measurement", "°C")]);
    temp.attributes.sort_by(|a, b| a.0.cmp(&b.0));
    let (mut shell, server, mut host) = shell_with(
        house,
        (1440, 900),
        vec![
            (eref("sensor.zima_cpu"), state("37", &[])),
            (eref("sensor.zima_ram"), state("58", &[])),
            (eref("sensor.zima_temp"), temp),
        ],
        "en",
    );
    server.send(ServerMsg::Dashboards(dashboards())).unwrap();
    shell.wake(1, &mut host);
    settle(&mut shell, &mut host);
    (shell, server, host)
}

/// Opens the server's card through its callout; returns the next pass's output.
fn open_card(shell: &mut Shell, host: &mut FakeHost) -> egui::FullOutput {
    let out = shell.ui_pass_for_test(48, host);
    let at = text_pos(&out, "ZimaBoard").expect("the server callout");
    click(shell, host, at, 64);
    shell.ui_pass_for_test(120, host);
    shell.ui_pass_for_test(140, host)
}

#[test]
fn callout_click_opens_card() {
    let (mut shell, _server, mut host) = server_shell();
    let out = open_card(&mut shell, &mut host);
    assert_eq!(shell.ui.info_card, Some(InfoTarget::Server("zima".into())));
    let t = texts(&out);
    for want in ["Open dashboard", "Hide", "Temperature"] {
        assert!(t.iter().any(|x| x == want), "{want}: {t:?}");
    }
    // a callout click opens the card, not the dashboard page any more
    assert_eq!(shell.ui.page, Page::Scene3d);
}

#[test]
fn hide_closes_card() {
    let (mut shell, _server, mut host) = server_shell();
    let out = open_card(&mut shell, &mut host);
    let hide = text_pos(&out, "Hide").expect("the hide action");
    click(&mut shell, &mut host, hide, 200);
    shell.ui_pass_for_test(260, &mut host);
    assert_eq!(shell.ui.info_card, None);
    assert_eq!(shell.ui.page, Page::Scene3d);
}

#[test]
fn open_dashboard_switches_page() {
    let (mut shell, _server, mut host) = server_shell();
    let out = open_card(&mut shell, &mut host);
    let open = text_pos(&out, "Open dashboard").expect("the dashboard action");
    click(&mut shell, &mut host, open, 200);
    shell.ui_pass_for_test(260, &mut host);
    assert_eq!(shell.ui.page, Page::Dashboard);
    assert_eq!(shell.ui.info_card, None);
}

/// P8.4.4: a door contact gets a callout only while it is open ("Open for 4 min"), and
/// its card names it a door with the open time as the big value.
#[test]
fn open_door_shows_callout_and_card() {
    use floorlight_ui::info_card::card_model;
    use floorlight_ui::overlay::{MarkerDensity, OverlaySet, OverlayView};
    // the door (the first opening) only
    let src = include_str!("../../../examples/houses/minimal.ron").replacen(
        "hinge: Left, swing: Inward),\n",
        "hinge: Left, swing: Inward, contact: Some(Entity(\"binary_sensor.door\"))),\n",
        1,
    );
    let house = floorlight_house::from_ron_str(&src).unwrap();
    let set = OverlaySet::from_house(&house, &floorlight_ui::DeviceRegistry::builtin());
    let now_ms: u64 = 1_000_000_000_000;
    let door = |s: &str| {
        let mut st = state(s, &[("friendly_name", "Front door")]);
        st.last_changed = now_ms as f64 / 1000.0 - 4.0 * 60.0;
        let mut r = floorlight_core::Replica::new();
        r.apply(
            &ServerMsg::Snapshot {
                entities: vec![(eref("binary_sensor.door"), st)],
            },
            0,
        );
        r
    };
    let shown = |r: &floorlight_core::Replica| {
        let view = OverlayView {
            replica: r,
            density: MarkerDensity::All,
            active_floor: None,
            exploded: false,
            max_dist: 50.0,
            label_dist: 12.0,
        };
        set.iter()
            .filter(|(_, w)| w.priority() == floorlight_ui::overlay::contact::CONTACT_PRIORITY)
            .filter(|(_, w)| OverlaySet::selected(*w, &view))
            .count()
    };
    let (open, closed) = (door("on"), door("off"));
    assert_eq!(shown(&open), 1);
    assert_eq!(shown(&closed), 0);
    let i18n = floorlight_ui::I18n::new("en");
    let card = card_model(
        &InfoTarget::Contact(eref("binary_sensor.door")),
        &open,
        &house,
        &i18n,
        now_ms,
    )
    .unwrap();
    assert_eq!(card.title, "Front door");
    assert_eq!(card.sub, "Door");
    assert_eq!(card.value, Some(("4".into(), "min".into())));
    assert_eq!(card.pill.as_deref(), Some("Open"));
}

#[test]
fn door_callout_click_opens_its_card() {
    let src = include_str!("../../../examples/houses/minimal.ron").replacen(
        "hinge: Left, swing: Inward),\n",
        "hinge: Left, swing: Inward, contact: Some(Entity(\"binary_sensor.door\"))),\n",
        1,
    );
    let house = floorlight_house::from_ron_str(&src).unwrap();
    let mut st = state("on", &[("friendly_name", "Front door")]);
    st.last_changed = 1.0;
    let (mut shell, _server, mut host) = shell_with(
        house,
        (1440, 900),
        vec![(eref("binary_sensor.door"), st)],
        "en",
    );
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(48, &mut host);
    let at = text_pos(&out, "Front door").expect("the door callout");
    // through the real pointer routing, as the window delivers it
    mouse_drag(&mut shell, &mut host, at, at, 64);
    shell.ui_pass_for_test(120, &mut host);
    assert_eq!(
        shell.ui.info_card,
        Some(InfoTarget::Contact(eref("binary_sensor.door")))
    );
}
