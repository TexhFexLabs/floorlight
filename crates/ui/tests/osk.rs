//! The on-screen keyboard in the shell (phase 6 plan, Task 6.3.1).

mod common;

use common::*;
use floorlight_protocol::{Role, ServerMsg};
use floorlight_ui::panels::settings::Tab;

/// The settings' night field (a text field) tapped at 1280×800.
fn tap_night_field(kiosk: bool) -> (floorlight_ui::app::shell::Shell, FakeHost) {
    let (mut shell, server, mut host) = shell_with(minimal_house(), (1280, 800), vec![], "en");
    shell.ui.kiosk = kiosk;
    server
        .send(ServerMsg::Welcome {
            role: Role::Viewer,
            house_rev: 1,
        })
        .unwrap();
    shell.wake(5, &mut host);
    shell.ui.settings_request = Some(Tab::Device);
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(60, &mut host);
    let pos = text_pos(&out, "22:00-06:00").expect("the night field's hint");
    tap(&mut shell, &mut host, pos, 80);
    settle(&mut shell, &mut host);
    (shell, host)
}

#[test]
fn kiosk_opens_the_keyboard_and_types() {
    let (mut shell, mut host) = tap_night_field(true);
    assert!(shell.ui.osk.target().is_some(), "the field has the focus");
    assert!(shell.ui.osk.open);
    let r = shell.ui.osk.rect();
    assert!(
        r.height() <= 800.0 * floorlight_ui::osk::MAX_HEIGHT_SHARE + 24.0,
        "{r:?}"
    );
    let out = shell.ui_pass_for_test(200, &mut host);
    let key = text_pos(&out, "?123").expect("the symbols key");
    tap(&mut shell, &mut host, key, 220);
    let out = shell.ui_pass_for_test(300, &mut host);
    let two = text_pos(&out, "2").expect("the 2 key");
    tap(&mut shell, &mut host, two, 320);
    shell.ui_pass_for_test(400, &mut host);
    // the typed key asked for one more frame, which shows the field's new text
    let out = shell.ui_pass_for_test(416, &mut host);
    // the key and the field both show it now
    assert!(
        texts(&out).iter().filter(|t| *t == "2").count() >= 2,
        "typed: {:?}",
        texts(&out)
    );
}

#[test]
fn mouse_desktop_never_shows_the_keyboard() {
    let (shell, _host) = tap_night_field(false);
    assert!(!shell.ui.osk.open);
}
