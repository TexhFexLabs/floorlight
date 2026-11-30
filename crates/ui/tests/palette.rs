//! The command palette in the shell (P8.5.3): ⌘K / Ctrl+K, typing, Enter runs the result.

mod common;

use common::*;
use floorlight_protocol::{ClientMsg, Command};
use floorlight_ui::app::page::Page;
use floorlight_ui::app::shell::{Key, Modifiers, Shell};

fn shell() -> (Shell, floorlight_core::ServerEnd, FakeHost) {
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
        .send(floorlight_protocol::ServerMsg::Welcome {
            role: floorlight_protocol::Role::Admin,
            house_rev: 1,
            device: None,
        })
        .unwrap();
    shell.wake(1, &mut host);
    settle(&mut shell, &mut host);
    (shell, server, host)
}

fn ctrl_k(shell: &mut Shell, host: &mut FakeHost, now: u64) {
    shell.set_modifiers(
        Modifiers {
            ctrl: true,
            ..Default::default()
        },
        host,
    );
    shell.key(Key::Char("k"), false, false, now, host);
    shell.set_modifiers(Modifiers::default(), host);
}

/// Opens the palette, types `q` and presses Enter.
fn run(shell: &mut Shell, host: &mut FakeHost, q: &str) {
    ctrl_k(shell, host, 40);
    shell.ui_pass_for_test(48, host);
    shell.ui_pass_for_test(64, host);
    host.events.push(egui::Event::Text(q.into()));
    shell.ui_pass_for_test(80, host);
    shell.ui_pass_for_test(96, host);
    host.events.push(egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    });
    shell.ui_pass_for_test(112, host);
}

#[test]
fn ctrl_k_opens() {
    let (mut shell, _s, mut host) = shell();
    ctrl_k(&mut shell, &mut host, 40);
    assert!(shell.ui.palette.open);
    // a new egui area measures itself in its first pass, invisible
    shell.ui_pass_for_test(48, &mut host);
    let out = shell.ui_pass_for_test(56, &mut host);
    assert!(texts(&out).iter().any(|t| t == "Esc"), "{:?}", texts(&out));
    ctrl_k(&mut shell, &mut host, 60);
    assert!(!shell.ui.palette.open, "a second ⌘K closes it");
}

#[test]
fn enter_on_light_toggles() {
    let (mut shell, server, mut host) = shell();
    drain(&server);
    run(&mut shell, &mut host, "floor lamp");
    let sent: Vec<_> = drain(&server)
        .into_iter()
        .filter_map(|m| match m {
            ClientMsg::Command {
                cmd:
                    Command::CallService {
                        service, target, ..
                    },
                ..
            } => Some((service.to_string(), target.id.as_str().to_owned())),
            _ => None,
        })
        .collect();
    assert_eq!(sent, [("turn_off".to_owned(), "light.demo".to_owned())]);
    assert!(!shell.ui.palette.open);
}

#[test]
fn enter_on_room_flies() {
    let (mut shell, _s, mut host) = shell();
    let before = shell.state.camera.pose();
    run(&mut shell, &mut host, "living");
    for t in 0..40 {
        shell.ui_pass_for_test(200 + t * 16, &mut host);
        shell.timer(200 + t * 16, &mut host);
    }
    // the one room's centre is the house's: the flight shows in pitch and distance
    let after = shell.state.camera.pose();
    assert!(
        (after.pitch_deg - before.pitch_deg).abs() > 1.0
            || (after.distance - before.distance).abs() > 0.5,
        "the camera flies to the room: {before:?} → {after:?}"
    );
}

#[test]
fn settings_page_result_navigates() {
    let (mut shell, _s, mut host) = shell();
    run(&mut shell, &mut host, "settings hub");
    assert_eq!(
        shell.ui.page,
        Page::Settings(floorlight_ui::panels::settings::Tab::Hub)
    );
}

/// Review focus 2: after the palette closes, nothing keeps drawing and the 3D scene is
/// not rendered again.
#[test]
fn palette_close_then_idle() {
    let (mut shell, _s, mut host) = shell();
    for i in 0..10 {
        shell.ui_pass_for_test(40 + i * 16, &mut host);
    }
    let renders = shell.scene_renders();
    ctrl_k(&mut shell, &mut host, 300);
    shell.ui_pass_for_test(316, &mut host);
    shell.key(Key::Escape, false, false, 330, &mut host);
    assert!(!shell.ui.palette.open);
    let mut out = shell.ui_pass_for_test(346, &mut host);
    for i in 0..20 {
        out = shell.ui_pass_for_test(362 + i * 16, &mut host);
    }
    let delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert!(
        delay > std::time::Duration::from_secs(1),
        "idle after closing: {delay:?}"
    );
    assert_eq!(shell.scene_renders(), renders, "the scene cache is reused");
}
