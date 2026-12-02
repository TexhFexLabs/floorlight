//! Review M6 (P8.F.6): a viewer's command surfaces are inactive. A quick access chip sends
//! nothing and flips nothing for a viewer; the same chip works for a controller.

mod common;

use common::*;
use floorlight_protocol::{ClientMsg, Role, ServerMsg};

fn shell_as(
    role: Role,
) -> (
    floorlight_ui::app::shell::Shell,
    floorlight_core::ServerEnd,
    FakeHost,
) {
    let (mut shell, server, mut host) = shell_with(
        minimal_house(),
        (1440, 900),
        vec![(
            eref("light.desk"),
            state("off", &[("friendly_name", "Desk lamp")]),
        )],
        "en",
    );
    server
        .send(ServerMsg::Welcome {
            role,
            house_rev: 1,
            device: None,
        })
        .unwrap();
    server
        .send(ServerMsg::QuickList(vec![eref("light.desk")]))
        .unwrap();
    shell.wake(5, &mut host);
    settle(&mut shell, &mut host);
    drain(&server);
    (shell, server, host)
}

fn tap_chip(shell: &mut floorlight_ui::app::shell::Shell, host: &mut FakeHost) {
    shell.ui_pass_for_test(100, host);
    let out = shell.ui_pass_for_test(116, host);
    let at = text_pos(&out, "Desk lamp").unwrap_or_else(|| panic!("chip: {:?}", texts(&out)));
    click(shell, host, at, 140);
    shell.ui_pass_for_test(200, host);
    shell.wake(220, host);
}

fn commands(server: &floorlight_core::ServerEnd) -> usize {
    drain(server)
        .into_iter()
        .filter(|m| matches!(m, ClientMsg::Command { .. }))
        .count()
}

#[test]
fn viewer_chip_sends_nothing_and_flips_nothing() {
    let (mut shell, server, mut host) = shell_as(Role::Viewer);
    assert!(!shell.state.can_command());
    assert!(shell.state.controls_enabled(), "the scene is not greyed");
    tap_chip(&mut shell, &mut host);
    assert_eq!(commands(&server), 0, "no command for a viewer");
    assert_eq!(
        shell
            .state
            .replica
            .view(&eref("light.desk"))
            .map(|s| &*s.state),
        Some("off"),
        "no optimistic flip"
    );
}

#[test]
fn controller_chip_toggles() {
    let (mut shell, server, mut host) = shell_as(Role::Controller);
    assert!(shell.state.can_command());
    tap_chip(&mut shell, &mut host);
    assert_eq!(commands(&server), 1);
    assert_eq!(
        shell
            .state
            .replica
            .view(&eref("light.desk"))
            .map(|s| &*s.state),
        Some("on")
    );
}
