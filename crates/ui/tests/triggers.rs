//! The trigger bar (P7.1.4).

mod common;

use common::*;
use floorlight_protocol::{ClientMsg, Command};

fn shell() -> (
    floorlight_ui::app::shell::Shell,
    floorlight_core::ServerEnd,
    FakeHost,
) {
    let mut house = minimal_house();
    house.triggers = vec![floorlight_house::Entity("scene.movie".into())];
    let scene = (
        eref("scene.movie"),
        state(
            "2026-11-30T10:00:00+00:00",
            &[("friendly_name", "Movie night")],
        ),
    );
    let (mut shell, server, mut host) = shell_with(house, (1280, 800), vec![scene], "en");
    settle(&mut shell, &mut host);
    drain(&server);
    (shell, server, host)
}

#[test]
fn trigger_bar_shows_and_runs_house_triggers() {
    let (mut shell, server, mut host) = shell();
    let out = shell.ui_pass_for_test(48, &mut host);
    let pos = text_pos(&out, "Movie night").expect("the trigger button");
    tap(&mut shell, &mut host, pos, 64);
    shell.ui_pass_for_test(120, &mut host);
    let services: Vec<String> = drain(&server)
        .iter()
        .filter_map(|m| match m {
            ClientMsg::Command {
                cmd:
                    Command::CallService {
                        domain, service, ..
                    },
                ..
            } => Some(format!("{domain}.{service}")),
            _ => None,
        })
        .collect();
    assert_eq!(services, ["scene.turn_on"]);
}

#[test]
fn trigger_bar_sits_below_the_header() {
    let (shell, _server, _host) = shell();
    let header = shell.ui.header_rect.expect("header");
    let bar = area_rect(&shell, "trigger-bar").expect("bar");
    assert!(disjoint(header, bar), "header {header:?} bar {bar:?}");
    assert!(bar.top() >= header.bottom());
}

#[test]
fn no_triggers_no_bar() {
    let (mut shell, _server, mut host) = shell_with(minimal_house(), (1280, 800), vec![], "en");
    settle(&mut shell, &mut host);
    assert!(area_rect(&shell, "trigger-bar").is_none());
}

#[test]
fn candidates_are_trigger_domains_not_yet_in_the_bar() {
    let info = |id: &str, name: &str| floorlight_protocol::EntityInfo {
        id: eref(id),
        name: name.into(),
        device: None,
        device_id: None,
        platform: None,
        category: None,
        hidden: false,
        area: None,
    };
    let list = vec![
        info("scene.movie", "Movie"),
        info("light.kitchen", "Kitchen"),
        info("script.night", "Good night"),
        info("button.bell", "Bell"),
    ];
    let current = vec![floorlight_house::Entity("scene.movie".into())];
    let names: Vec<&str> = floorlight_ui::editor::trigger_candidates(&list, &current)
        .iter()
        .map(|e| e.name.as_ref())
        .collect();
    assert_eq!(names, ["Bell", "Good night"]);
}
