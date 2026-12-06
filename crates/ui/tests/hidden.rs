//! Hidden floors and rooms per device (P10.6.3).

mod common;

use common::*;
use floorlight_protocol::{Alert, AlertRule, AlertSeverity, Role, ServerMsg};
use floorlight_ui::app::page::NavTarget;

#[test]
fn hidden_floor_not_in_stack() {
    let (mut shell, _s, mut host) = shell_with(two_floor_house(), (1280, 800), vec![], "en");
    settle(&mut shell, &mut host);
    assert_eq!(shell.ui.scene_chrome.floor_stack.plates.len(), 2);
    let mut d = host.device.clone();
    d.hidden_floors = vec!["og".into()];
    shell.apply_device_settings_for_test(&d);
    settle(&mut shell, &mut host);
    assert!(
        shell.ui.scene_chrome.floor_stack.plates.is_empty(),
        "one shown floor: no stack"
    );
    assert!(shell.ui.hidden.floor(1));
}

#[test]
fn hidden_room_not_in_lists_search_quick_or_alerts() {
    let (mut shell, server, mut host) = shell_with(
        minimal_house(),
        (1280, 800),
        vec![(eref("light.demo"), state("on", &[]))],
        "en",
    );
    host.device.hidden_rooms = vec!["r1".into()];
    server
        .send(ServerMsg::QuickList(vec![eref("light.demo")]))
        .unwrap();
    server
        .send(ServerMsg::Alerts(vec![Alert {
            key: "a".into(),
            severity: AlertSeverity::Warning,
            rule: AlertRule::Open,
            entity: eref("light.demo"),
            object: None,
            server: None,
            since_ms: 1,
            value: None,
        }]))
        .unwrap();
    shell.wake(10, &mut host);
    settle(&mut shell, &mut host);
    // lists: the object list works on the shown house
    let shown = shell.ui.shown_house.as_ref().expect("a filter");
    assert!(
        floorlight_ui::lists::object_rows(shown, &shell.state.replica, "").is_empty(),
        "the lamp is not listed"
    );
    // quick pill
    assert!(
        floorlight_ui::quick_bar::resolve(
            &shell.ui.quick_bar.choice,
            shell.state.replica.quick(),
            &shell.ui.quick_bar.room_first,
            &shell.ui.quick_bar.area,
        )
        .is_empty()
    );
    // alerts
    assert_eq!(
        floorlight_ui::alerts_ui::counts(shell.state.replica.alerts(), &shell.ui.alerts),
        (0, 0)
    );
    // the 3D view draws none of its objects
    assert_eq!(shell.state.instance_count(), 0);
}

#[test]
fn hidden_room_draws_no_instances() {
    let (mut shell, _s, mut host) = shell_with(minimal_house(), (800, 480), vec![], "en");
    settle(&mut shell, &mut host);
    let all = shell.state.instance_count();
    assert!(all > 0);
    // a saved setting applies the filter at once
    let mut d = host.device.clone();
    d.hidden_rooms = vec!["r1".into()];
    shell.apply_device_settings_for_test(&d);
    assert_eq!(shell.state.instance_count(), 0);
}

#[test]
fn editor_shows_hidden_rooms() {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    host.device.hidden_rooms = vec!["r1".into()];
    server
        .send(ServerMsg::Welcome {
            role: Role::Admin,
            house_rev: 1,
            device: None,
        })
        .unwrap();
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    assert_eq!(shell.state.instance_count(), 0);
    let r = shell
        .ui
        .nav_rect(NavTarget::Editor)
        .expect("editor rail item");
    click(&mut shell, &mut host, r.center(), 64);
    assert!(shell.editor().is_some());
    settle(&mut shell, &mut host);
    assert!(
        shell.state.instance_count() > 0,
        "the editor shows everything"
    );
}
