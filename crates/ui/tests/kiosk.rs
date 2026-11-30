//! Kiosk idle, dim and night in the shell (phase 6 plan, Task 6.3.2).

mod common;

use common::*;
use floorlight_protocol::{ClientMsg, EntityDiff, ServerMsg};
use floorlight_ui::{PointerButton, PointerEvent};

fn kiosk_shell() -> (
    floorlight_ui::app::shell::Shell,
    floorlight_core::ServerEnd,
    FakeHost,
) {
    let (mut shell, server, mut host) = shell_with(
        minimal_house(),
        (800, 480),
        vec![(eref("light.demo"), state("off", &[]))],
        "en",
    );
    shell.ui.kiosk = true;
    // the idle timers start with the first timer call
    shell.timer(0, &mut host);
    (shell, server, host)
}

#[test]
fn idle_kiosk_draws_one_frame_per_transition() {
    let (mut shell, _s, mut host) = kiosk_shell();
    assert_eq!(shell.next_wake_ms(), Some(120_000));
    let before = host.redraws;
    shell.timer(120_000, &mut host);
    assert_eq!(host.redraws, before + 1, "home: one frame");
    assert_eq!(shell.next_wake_ms(), Some(300_000));
    shell.timer(300_000, &mut host);
    assert_eq!(host.redraws, before + 2, "dim: one frame");
    assert!(
        shell.ui.dim_alpha > 0.7,
        "software dim: {}",
        shell.ui.dim_alpha
    );
    assert_eq!(shell.next_wake_ms(), None, "nothing pending while dimmed");
}

#[test]
fn wake_touch_does_not_toggle_a_lamp() {
    let (mut shell, server, mut host) = kiosk_shell();
    shell.timer(120_000, &mut host);
    shell.timer(300_000, &mut host);
    drain(&server);
    // a tap where the lamp is would toggle it; on a dim screen it only wakes
    let pos = glam::Vec2::new(400.0, 240.0);
    shell.pointer(
        PointerEvent::Down {
            id: 1,
            pos,
            button: PointerButton::Touch,
        },
        400_000,
        &mut host,
    );
    shell.pointer(PointerEvent::Up { id: 1, pos }, 400_050, &mut host);
    shell.timer(400_600, &mut host);
    assert_eq!(shell.ui.dim_alpha, 0.0);
    assert!(
        !drain(&server)
            .iter()
            .any(|m| matches!(m, ClientMsg::Command { .. }))
    );
}

#[test]
fn live_updates_while_off_draw_nothing() {
    // a night window around the FakeHost's clock (Unix 0 → 00:00 UTC)
    let (mut shell, server, mut host) = shell_with(
        minimal_house(),
        (800, 480),
        vec![(eref("light.demo"), state("off", &[]))],
        "en",
    );
    host.device.kiosk.night = Some((23 * 60, 6 * 60));
    shell.ui.kiosk = true;
    shell.timer(0, &mut host);
    shell.timer(120_000, &mut host);
    shell.timer(300_000, &mut host);
    assert_eq!(shell.ui.dim_alpha, 1.0, "off at night");
    let before = host.redraws;
    server
        .send(ServerMsg::EntityDelta(vec![EntityDiff::Change {
            id: eref("light.demo"),
            state: Some("on".into()),
            set_attrs: vec![],
            remove_attrs: vec![],
            last_changed: None,
            last_updated: None,
        }]))
        .unwrap();
    shell.wake(310_000, &mut host);
    assert_eq!(host.redraws, before, "no frame while the screen is off");
    // a touch wakes it and the first frame shows the new state
    let pos = glam::Vec2::new(10.0, 10.0);
    shell.pointer(
        PointerEvent::Down {
            id: 1,
            pos,
            button: PointerButton::Touch,
        },
        320_000,
        &mut host,
    );
    assert!(host.redraws > before);
    assert_eq!(shell.ui.dim_alpha, 0.0);
}
