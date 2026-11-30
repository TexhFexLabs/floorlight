//! Taps that ask first: the confirmation prompt (P7.1.1, P7.1.3).

mod common;

use common::*;
use floorlight_protocol::{ClientMsg, Command};

const GARAGE: &str = r#"                Object(id: "garage", kind: Preset("garage_door"), pos: (1.5, 1.0, 0.0), yaw: 0.0, size: (2.5, 0.08, 2.1), entity: Some(Entity("cover.garage"))),"#;

fn garage_shell() -> (
    floorlight_ui::app::shell::Shell,
    floorlight_core::ServerEnd,
    FakeHost,
) {
    let garage = (
        eref("cover.garage"),
        state(
            "closed",
            &[("device_class", "garage"), ("friendly_name", "Garage")],
        ),
    );
    let (mut shell, server, mut host) =
        shell_with(house_with_objects(GARAGE), (1280, 800), vec![garage], "en");
    shell.ui.confirm = Some("garage".into());
    settle(&mut shell, &mut host);
    drain(&server);
    (shell, server, host)
}

fn services(msgs: &[ClientMsg]) -> Vec<String> {
    msgs.iter()
        .filter_map(|m| match m {
            ClientMsg::Command {
                cmd: Command::CallService { service, .. },
                ..
            } => Some(service.to_string()),
            _ => None,
        })
        .collect()
}

#[test]
fn prompt_names_the_device_and_the_action() {
    let (mut shell, _server, mut host) = garage_shell();
    let out = shell.ui_pass_for_test(48, &mut host);
    assert!(
        texts(&out).iter().any(|t| t == "Garage: Open?"),
        "{:?}",
        texts(&out)
    );
}

#[test]
fn ok_runs_the_tap_cancel_does_not() {
    let (mut shell, server, mut host) = garage_shell();
    let out = shell.ui_pass_for_test(48, &mut host);
    let ok = text_pos(&out, "OK").expect("OK button");
    tap(&mut shell, &mut host, ok, 64);
    shell.ui_pass_for_test(120, &mut host);
    assert_eq!(services(&drain(&server)), ["open_cover"]);
    assert!(shell.ui.confirm.is_none());

    let (mut shell, server, mut host) = garage_shell();
    let out = shell.ui_pass_for_test(48, &mut host);
    let cancel = text_pos(&out, "Cancel").expect("Cancel button");
    tap(&mut shell, &mut host, cancel, 64);
    shell.ui_pass_for_test(120, &mut host);
    assert!(services(&drain(&server)).is_empty());
    assert!(shell.ui.confirm.is_none());
}
