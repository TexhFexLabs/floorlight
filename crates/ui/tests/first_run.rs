//! The first-run page (P8.6.5, design spec §5.7): with no house and no Home Assistant the
//! app offers three ways in.

mod common;

use common::*;
use floorlight_protocol::{ConnectionState, ServerMsg};

fn empty_house() -> floorlight_house::House {
    let mut h = minimal_house();
    for f in &mut h.floors {
        f.walls.clear();
        f.rooms.clear();
        f.objects.clear();
    }
    h
}

#[test]
fn first_run_shows_three_paths_without_house_and_ha() {
    let (mut shell, server, mut host) = shell_with(empty_house(), (1440, 900), vec![], "en");
    server
        .send(ServerMsg::ConnectionState(ConnectionState::Disconnected))
        .unwrap();
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(48, &mut host);
    let t = texts(&out);
    for want in [
        "Connect to a hub",
        "Connect Home Assistant",
        "Import a house",
    ] {
        assert!(t.iter().any(|x| x == want), "{want}: {t:?}");
    }
    // a click on "Import a house" asks for the file
    let at = text_pos(&out, "Import a house").unwrap();
    click(&mut shell, &mut host, at, 80);
    shell.ui_pass_for_test(120, &mut host);
    assert_eq!(host.imports, 1);
}

#[test]
fn a_house_or_ha_hides_the_first_run_page() {
    let (mut shell, _server, mut host) = shell_with(minimal_house(), (1440, 900), vec![], "en");
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(48, &mut host);
    assert!(!texts(&out).iter().any(|x| x == "Import a house"));
}

fn welcome(server: &floorlight_core::ServerEnd, role: floorlight_protocol::Role) {
    server
        .send(ServerMsg::Welcome {
            role,
            house_rev: 1,
            device: None,
        })
        .unwrap();
}

/// P8.R.4 (the add-on's clean install): connected to a hub that has Home Assistant but no
/// house yet, an admin is offered to draw the house or import a plan; "Draw" opens the
/// editor. A controller sees no setup card.
#[test]
fn connected_admin_with_an_empty_house_can_set_it_up() {
    let (mut shell, server, mut host) = shell_with(empty_house(), (1440, 900), vec![], "en");
    welcome(&server, floorlight_protocol::Role::Admin);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(48, &mut host);
    let t = texts(&out);
    for want in ["Draw the house", "Import a house"] {
        assert!(t.iter().any(|x| x == want), "{want}: {t:?}");
    }
    assert!(
        !t.iter().any(|x| x == "Connect to a hub"),
        "already connected"
    );
    let at = text_pos(&out, "Draw the house").unwrap();
    click(&mut shell, &mut host, at, 80);
    settle(&mut shell, &mut host);
    assert_eq!(shell.ui.page, floorlight_ui::app::page::Page::Editor);

    let (mut shell, server, mut host) = shell_with(empty_house(), (1440, 900), vec![], "en");
    welcome(&server, floorlight_protocol::Role::Controller);
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(48, &mut host);
    assert!(!texts(&out).iter().any(|x| x == "Draw the house"));
}
