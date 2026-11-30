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
