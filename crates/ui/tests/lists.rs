//! Side lists are never empty without a reason (phase 6 plan, Task 5.F.5).

mod common;

use common::*;
use floorlight_protocol::ServerMsg;
use floorlight_ui::lists::object_rows;

#[test]
fn unknown_entity_panel_is_not_blank() {
    // the lamp's entity is not in the snapshot
    let (mut shell, _s, mut host) = shell_with(minimal_house(), (1920, 1080), vec![], "en");
    shell.ui.panel = Some(floorlight_ui::DetailPanel::new("lamp1".into()));
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(64, &mut host);
    let t = texts(&out);
    assert!(t.iter().any(|t| t.contains("light.demo")), "{t:?}");
    assert!(t.iter().any(|t| t.contains("not available")), "{t:?}");
}

#[test]
fn refused_entity_list_is_explained() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1920, 1080), vec![], "en");
    server
        .send(ServerMsg::Refused {
            what: "list-entities".into(),
        })
        .unwrap();
    shell.wake(10, &mut host);
    assert!(shell.state.entities_refused());
}

#[test]
fn object_list_shows_every_object() {
    let house = minimal_house();
    let r = floorlight_core::Replica::new();
    let rows = object_rows(&house, &r, "");
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter().any(|r| r.name == "light.demo"),
        "{:?}",
        rows.iter().map(|r| r.name.to_string()).collect::<Vec<_>>()
    );
}

#[test]
fn object_list_filters_case_insensitively() {
    let house = minimal_house();
    let r = floorlight_core::Replica::new();
    assert_eq!(object_rows(&house, &r, "LIGHT").len(), 1);
    assert_eq!(
        object_rows(&house, &r, "living").len(),
        2,
        "room name matches"
    );
    assert_eq!(object_rows(&house, &r, "zzz").len(), 0);
}

#[test]
fn friendly_name_is_the_row_name() {
    let house = minimal_house();
    let mut r = floorlight_core::Replica::new();
    r.apply(
        &ServerMsg::Snapshot {
            entities: vec![(
                eref("light.demo"),
                state("on", &[("friendly_name", "Floor lamp")]),
            )],
        },
        0,
    );
    let rows = object_rows(&house, &r, "floor lamp");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Floor lamp");
}

#[test]
fn selecting_a_row_focuses_and_opens() {
    let (mut shell, _s, mut host) = shell_with(minimal_house(), (1920, 1080), vec![], "en");
    shell.ui.objects.open = true;
    settle(&mut shell, &mut host);
    let before = shell.state.camera.pose().target;
    let row = area_or_widget_rect(&shell, "lamp1");
    click(&mut shell, &mut host, row.center(), 64);
    assert_eq!(
        shell.ui.panel.as_ref().map(|p| p.object.as_str()),
        Some("lamp1")
    );
    for t in 0..40 {
        shell.ui_pass_for_test(100 + t * 16, &mut host);
        shell.timer(100 + t * 16, &mut host);
    }
    let after = shell.state.camera.pose().target;
    assert!(
        after.distance(glam::Vec3::new(4.2, 3.2, 0.8))
            < before.distance(glam::Vec3::new(4.2, 3.2, 0.8)),
        "{before:?} → {after:?}"
    );
}

#[test]
fn empty_house_shows_hint() {
    let mut house = minimal_house();
    house.floors[0].objects.clear();
    let (mut shell, _s, mut host) = shell_with(house, (1920, 1080), vec![], "en");
    shell.ui.objects.open = true;
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(64, &mut host);
    assert!(
        texts(&out).iter().any(|t| t.contains("No objects")),
        "{:?}",
        texts(&out)
    );
}

/// The rect of the object list row of `id` (stored by the list for tests and focus).
fn area_or_widget_rect(shell: &floorlight_ui::app::shell::Shell, id: &str) -> egui::Rect {
    shell
        .ui
        .objects
        .row_rect(id)
        .unwrap_or_else(|| panic!("no row for {id}"))
}

fn run_once(f: impl FnMut(&egui::Context)) -> egui::FullOutput {
    let ctx = egui::Context::default();
    let mut f = f;
    let mut out = egui::FullOutput::default();
    for _ in 0..2 {
        out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 800.0),
                )),
                ..Default::default()
            },
            |ui| f(ui.ctx()),
        );
        out.textures_delta.clear();
    }
    out
}

#[test]
fn picker_shows_admin_only_hint() {
    let house = minimal_house();
    let mut e = floorlight_ui::editor::Editor::new(&house, glam::Vec2::new(1280.0, 800.0));
    e.open_picker(
        "eg".into(),
        floorlight_house::edit::EntityTarget::Object("lamp1".into()),
        floorlight_ui::editor::picker::Target::Object(floorlight_house::ObjectKind::Box),
    );
    let i18n = floorlight_ui::I18n::new("en");
    let out = run_once(|ctx| e.show_picker(ctx, &i18n, None, true, None));
    assert!(
        texts(&out)
            .iter()
            .any(|t| t.contains("Only an admin device")),
        "{:?}",
        texts(&out)
    );
}

#[test]
fn device_combo_falls_back_to_entities() {
    use floorlight_protocol::EntityInfo;
    let info = |id: &str| EntityInfo {
        id: eref(id),
        name: id.into(),
        device: None,
        device_id: None,
        platform: None,
        category: None,
        hidden: false,
        area: None,
    };
    let list = vec![
        info("sensor.zima_processor_use"),
        info("sensor.zima_memory_use_percent"),
        info("sensor.nas_cpu"),
    ];
    let g = floorlight_ui::dashboard::setup::group_devices(&list);
    assert_eq!(g.len(), 2, "{:?}", g.keys().collect::<Vec<_>>());
    let zima = g.values().find(|(n, _)| n == "zima").expect("zima group");
    assert_eq!(zima.1.len(), 2);
}

fn info(id: &str, name: &str, device: Option<&str>) -> floorlight_protocol::EntityInfo {
    floorlight_protocol::EntityInfo {
        id: eref(id),
        name: name.into(),
        device: device.map(Into::into),
        device_id: device.map(|d| format!("dev-{d}").into()),
        platform: None,
        category: None,
        hidden: false,
        area: None,
    }
}

/// Phase 6 plan, Task 6.6.2: devices group their entities, unplaced ones first.
#[test]
fn devices_group_and_mark_placed() {
    use floorlight_ui::lists::device_rows;
    let list = vec![
        info("light.demo", "Floor lamp", Some("Hue lamp")),
        info("sensor.t", "Temperature", Some("Climate box")),
        info("sensor.h", "Humidity", Some("Climate box")),
        info("switch.fan", "Fan", None),
    ];
    let house = minimal_house();
    let rows = device_rows(&list, &house, "");
    assert_eq!(
        rows.len(),
        3,
        "{:?}",
        rows.iter().map(|r| r.title.clone()).collect::<Vec<_>>()
    );
    assert!(!rows[0].placed && !rows[1].placed, "unplaced first");
    let hue = rows.iter().find(|r| r.title == "Hue lamp").unwrap();
    assert!(hue.placed);
    assert_eq!(hue.object.as_deref(), Some("lamp1"));
    let climate = rows.iter().find(|r| r.title == "Climate box").unwrap();
    assert_eq!(climate.entities.len(), 2);
    assert_eq!(
        device_rows(&list, &house, "humid").len(),
        1,
        "filter matches an entity name"
    );
    assert_eq!(
        device_rows(&list, &house, "switch.fan").len(),
        1,
        "or an id"
    );
}

#[test]
fn devices_tab_asks_for_the_entity_list_once() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1920, 1080), vec![], "en");
    server
        .send(ServerMsg::Welcome {
            role: floorlight_protocol::Role::Admin,
            house_rev: 1,
            device: None,
        })
        .unwrap();
    shell.wake(5, &mut host);
    shell.ui.objects.open = true;
    settle(&mut shell, &mut host);
    drain(&server);
    shell.ui.objects.tab = floorlight_ui::lists::ListTab::Devices;
    shell.ui_pass_for_test(100, &mut host);
    shell.ui_pass_for_test(116, &mut host);
    let asks = drain(&server)
        .into_iter()
        .filter(|m| matches!(m, floorlight_protocol::ClientMsg::ListEntities { .. }))
        .count();
    assert_eq!(asks, 1);
}

/// P7.6.4: the device list's assign mode offers what the picker offers for the object.
#[test]
fn picker_and_list_share_filtering() {
    use floorlight_house::{LampKind, ObjectKind};
    use floorlight_ui::editor::picker::{EntityPicker, Target, accepts};
    use floorlight_ui::lists::assign_candidates;
    let list = vec![
        info("light.kitchen", "Kitchen", None),
        info("light.hall", "Hall", None),
        info("switch.fan", "Fan", None),
        info("sensor.temp", "Temperature", None),
    ];
    let lamp = ObjectKind::Lamp(LampKind::Ceiling);
    for q in ["", "kit", "zzz"] {
        let from_list: Vec<&str> = assign_candidates(&list, &lamp, q)
            .iter()
            .map(|e| e.id.id.as_str())
            .collect();
        let from_picker: Vec<&str> =
            EntityPicker::filter(&list, q, &*accepts(&Target::Object(lamp.clone())))
                .into_iter()
                .map(|i| list[i].id.id.as_str())
                .collect();
        assert_eq!(from_list, from_picker, "query {q:?}");
    }
    // lights and switches (a lamp on a smart plug, F4), no sensors
    assert_eq!(assign_candidates(&list, &lamp, "").len(), 3);
}

/// P7.6.4: with an object selected in the editor, a click on a device assigns it.
#[test]
fn click_device_with_object_selected_assigns() {
    use floorlight_house::{LampKind, ObjectKind};
    use floorlight_ui::lists::{ListAction, ListTab, ObjectList};
    let list = vec![info("light.kitchen", "Kitchen", None)];
    let house = minimal_house();
    let replica = floorlight_core::Replica::new();
    let i18n = floorlight_ui::I18n::new("en");
    let mut ol = ObjectList::default();
    ol.open = true;
    ol.tab = ListTab::Devices;
    let kind = ObjectKind::Lamp(LampKind::Ceiling);
    let ctx = egui::Context::default();
    let mut action = None;
    let mut pos = None;
    for pass in 0..3 {
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };
        if let Some(p) = pos {
            raw.events.push(egui::Event::PointerMoved(p));
            raw.events.push(egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed: pass == 1,
                modifiers: Default::default(),
            });
        }
        let mut out = ctx.run_ui(raw, |root| {
            if let Some(a) = ol.show(
                root,
                &i18n,
                &house,
                &replica,
                floorlight_ui::lists::DeviceSource {
                    entities: Some(&list),
                    refused: false,
                    assign_to: Some(("lamp1", &kind)),
                    hidden: None,
                },
            ) {
                action = Some(a);
            }
        });
        out.textures_delta.clear();
        if pos.is_none() {
            pos = text_pos(&out, "Kitchen\nlight.kitchen");
        }
    }
    assert_eq!(action, Some(ListAction::Assign(eref("light.kitchen"))));
}

// --- P8.6.4: the list page

fn list_page() -> (
    floorlight_ui::app::shell::Shell,
    floorlight_core::ServerEnd,
    FakeHost,
) {
    let (mut shell, server, mut host) = shell_with(
        minimal_house(),
        (1440, 900),
        vec![(
            eref("light.demo"),
            state("on", &[("friendly_name", "Floor lamp")]),
        )],
        "en",
    );
    server
        .send(ServerMsg::Welcome {
            role: floorlight_protocol::Role::Admin,
            house_rev: 1,
            device: None,
        })
        .unwrap();
    shell.wake(5, &mut host);
    shell.set_page(floorlight_ui::app::page::Page::List, &mut host);
    settle(&mut shell, &mut host);
    (shell, server, host)
}

#[test]
fn show_in_3d_switches_page_and_opens_panel() {
    let (mut shell, _s, mut host) = list_page();
    shell.ui_pass_for_test(40, &mut host);
    let out = shell.ui_pass_for_test(56, &mut host);
    // the button on the lamp's row
    let lamp = text_pos(&out, "Floor lamp").unwrap_or_else(|| panic!("{:?}", texts(&out)));
    let at = shell
        .ui
        .objects
        .row_rect("lamp1")
        .map(|r| egui::pos2(r.max.x - 50.0, lamp.y))
        .expect("the lamp row");
    click(&mut shell, &mut host, at, 80);
    shell.ui_pass_for_test(120, &mut host);
    assert_eq!(shell.ui.page, floorlight_ui::app::page::Page::Scene3d);
    assert_eq!(
        shell.ui.panel.as_ref().map(|p| p.object.as_str()),
        Some("lamp1")
    );
}

#[test]
fn unplaced_tab_lists_unbound() {
    let (mut shell, server, mut host) = list_page();
    drain(&server);
    shell.ui.objects.tab = floorlight_ui::lists::ListTab::Unplaced;
    shell.ui_pass_for_test(20, &mut host);
    shell.ui_pass_for_test(24, &mut host);
    let req = drain(&server)
        .into_iter()
        .find_map(|m| match m {
            floorlight_protocol::ClientMsg::ListEntities { req } => Some(req),
            _ => None,
        })
        .expect("the tab asks for the entity list");
    server
        .send(ServerMsg::EntityList {
            req,
            source: floorlight_protocol::ListSource::Registry,
            entities: vec![
                info("light.demo", "Floor lamp", Some("Hue lamp")),
                info("switch.fan", "Ceiling fan", None),
            ],
        })
        .unwrap();
    shell.wake(30, &mut host);
    shell.ui_pass_for_test(40, &mut host);
    let out = shell.ui_pass_for_test(56, &mut host);
    let t = texts(&out);
    assert!(t.iter().any(|x| x == "Ceiling fan"), "{t:?}");
    assert!(!t.iter().any(|x| x == "Hue lamp"), "placed: {t:?}");
}

#[test]
fn inline_switch_toggles() {
    let (mut shell, server, mut host) = list_page();
    shell.ui_pass_for_test(40, &mut host);
    shell.ui_pass_for_test(56, &mut host);
    drain(&server);
    let sw = shell
        .ui
        .objects
        .switch_rect("lamp1")
        .expect("the lamp's switch");
    click(&mut shell, &mut host, sw.center(), 80);
    shell.ui_pass_for_test(120, &mut host);
    let sent: Vec<String> = drain(&server)
        .into_iter()
        .filter_map(|m| match m {
            floorlight_protocol::ClientMsg::Command {
                cmd: floorlight_protocol::Command::CallService { service, .. },
                ..
            } => Some(service.to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(sent, ["turn_off"]);
    assert_eq!(
        shell.ui.page,
        floorlight_ui::app::page::Page::List,
        "the switch does not leave the page"
    );
}

/// Preview 3: "Show in 3D" frames the object's room (the object in the middle), not a
/// close-up of the object.
#[test]
fn show_in_3d_frames_the_room() {
    let (mut shell, _s, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    settle(&mut shell, &mut host);
    let house = minimal_house();
    let lamp = floorlight_house::ObjectId("lamp1".into());
    assert!(shell.state.focus_object(&house, &lamp));
    for t in 0..60 {
        shell.ui_pass_for_test(100 + t * 16, &mut host);
        shell.timer(100 + t * 16, &mut host);
    }
    let pose = shell.state.camera.pose();
    let room = &house.floors[0].rooms[0];
    let pts: Vec<(f32, f32)> = room
        .boundary
        .iter()
        .map(|n| house.floors[0].nodes[n])
        .collect();
    let w = pts.iter().map(|p| p.0).fold(f32::MIN, f32::max)
        - pts.iter().map(|p| p.0).fold(f32::MAX, f32::min);
    let d = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max)
        - pts.iter().map(|p| p.1).fold(f32::MAX, f32::min);
    assert!(
        pose.distance >= w.max(d) * 1.5,
        "room {w}×{d}, distance {}",
        pose.distance
    );
    assert!(
        (pose.target.x - 4.2).abs() < 0.2 && (pose.target.y - 3.2).abs() < 0.2,
        "{pose:?}"
    );
}
