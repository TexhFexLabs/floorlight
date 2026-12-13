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

/// Touches through the host's real routing (`input::kiosk_gate` before egui, then
/// `input::window_event`), as the native host does (phase 6 review C1).
#[cfg(feature = "winit")]
mod routed {
    use super::*;
    use floorlight_ui::app::input;
    use winit::dpi::PhysicalPosition;
    use winit::event::{Force, Touch, TouchPhase, WindowEvent};

    fn touch(phase: TouchPhase, x: f64, y: f64) -> WindowEvent {
        WindowEvent::Touch(Touch {
            device_id: winit::event::DeviceId::dummy(),
            phase,
            location: PhysicalPosition::new(x, y),
            force: None::<Force>,
            id: 7,
        })
    }

    /// Returns whether the host must drop the event (egui never sees it).
    fn route(
        shell: &mut floorlight_ui::app::shell::Shell,
        host: &mut FakeHost,
        ev: &WindowEvent,
        now: u64,
    ) -> bool {
        if input::kiosk_gate(shell, ev, now, host) {
            return true;
        }
        input::window_event(shell, ev, false, now, host);
        false
    }

    #[test]
    fn touches_on_a_panel_keep_the_kiosk_awake() {
        let (mut shell, _s, mut host) = kiosk_shell();
        shell.ui.settings.open = true;
        settle(&mut shell, &mut host);
        // a touch on the open settings window every minute for 6 minutes
        let p = area_rect(&shell, "settings-window").map_or((400.0, 240.0), |r| {
            (f64::from(r.center().x), f64::from(r.center().y))
        });
        for m in 1..=6u64 {
            let t = m * 60_000;
            assert!(!route(
                &mut shell,
                &mut host,
                &touch(TouchPhase::Started, p.0, p.1),
                t
            ));
            assert!(!route(
                &mut shell,
                &mut host,
                &touch(TouchPhase::Ended, p.0, p.1),
                t + 50
            ));
            shell.timer(t + 100, &mut host);
        }
        assert!(shell.ui.settings.open, "the panel stays open while in use");
        assert_eq!(shell.ui.dim_alpha, 0.0, "no dim while in use");
        assert!(shell.ui.last_touch);
    }

    #[test]
    fn wake_touch_on_a_panel_never_reaches_egui() {
        let (mut shell, _s, mut host) = kiosk_shell();
        shell.timer(120_000, &mut host);
        shell.timer(300_000, &mut host);
        assert!(shell.ui.dim_alpha > 0.0);
        shell.ui.settings.open = true;
        // the whole wake gesture (press, move, release) is dropped
        assert!(route(
            &mut shell,
            &mut host,
            &touch(TouchPhase::Started, 400.0, 240.0),
            400_000
        ));
        assert!(route(
            &mut shell,
            &mut host,
            &touch(TouchPhase::Moved, 402.0, 240.0),
            400_020
        ));
        assert!(route(
            &mut shell,
            &mut host,
            &touch(TouchPhase::Ended, 402.0, 240.0),
            400_050
        ));
        assert_eq!(shell.ui.dim_alpha, 0.0, "awake");
        // the next touch is normal input again
        assert!(!route(
            &mut shell,
            &mut host,
            &touch(TouchPhase::Started, 400.0, 240.0),
            401_000
        ));
    }
}

/// Runs frames for two seconds so a camera flight lands.
fn land(shell: &mut floorlight_ui::app::shell::Shell, host: &mut FakeHost, from_ms: u64) {
    for i in 1..=60 {
        shell.ui_pass_for_test(from_ms + i * 33, host);
    }
}

/// P10.6.1: a device with a location room starts framed on it.
#[test]
fn start_camera_frames_location_room() {
    let (mut shell, _s, mut host) = shell_with(minimal_house(), (800, 480), vec![], "en");
    host.device.location_room = Some("r1".into());
    shell.ui_pass_for_test(16, &mut host);
    let p = shell.state.camera.pose();
    assert_eq!(p.target, glam::Vec3::new(2.5, 2.0, 0.0), "room centre");
    assert!((p.distance - 11.2).abs() < 0.5, "{}", p.distance);
    assert!((p.pitch_deg - 60.0).abs() < 1e-3);
}

/// P10.6.1: the kiosk's return home flies to the location room, not the house's home view.
#[test]
fn kiosk_idle_returns_to_location_room() {
    let (mut shell, _s, mut host) = shell_with(
        minimal_house(),
        (800, 480),
        vec![(eref("light.demo"), state("off", &[]))],
        "en",
    );
    host.device.location_room = Some("r1".into());
    shell.ui.kiosk = true;
    shell.ui_pass_for_test(16, &mut host);
    shell.timer(0, &mut host);
    // the user looked elsewhere
    shell.state.camera.set_pose(floorlight_render::CameraPose {
        target: glam::Vec3::new(0.0, 0.0, 0.0),
        yaw_deg: 10.0,
        pitch_deg: 40.0,
        distance: 20.0,
    });
    shell.timer(120_000, &mut host);
    land(&mut shell, &mut host, 120_000);
    let p = shell.state.camera.pose();
    assert!(
        (p.target - glam::Vec3::new(2.5, 2.0, 0.0)).length() < 1e-3,
        "{:?}",
        p.target
    );
    assert!((p.pitch_deg - 60.0).abs() < 1e-3);
}

/// P10.6.1: the location room's lamp leads the quick pill.
#[test]
fn location_room_entities_lead_the_quick_pill() {
    let (mut shell, _s, mut host) = shell_with(minimal_house(), (800, 480), vec![], "en");
    host.device.location_room = Some("r1".into());
    shell.ui_pass_for_test(16, &mut host);
    assert_eq!(shell.ui.quick_bar.room_first, [eref("light.demo")]);
}

/// P10.6.1: the first profile can arrive after the first frame (no cached profile yet); it
/// still frames the location room, unless the user already moved the camera.
#[test]
fn late_profile_frames_location_room_until_the_user_moves() {
    let (mut shell, _s, mut host) = shell_with(minimal_house(), (800, 480), vec![], "en");
    shell.ui_pass_for_test(16, &mut host);
    let mut d = host.device.clone();
    d.location_room = Some("r1".into());
    shell.apply_device_settings_for_test(&d);
    assert_eq!(
        shell.state.camera.pose().target,
        glam::Vec3::new(2.5, 2.0, 0.0)
    );
    // after a touch, a changed setting leaves the camera alone
    let pos = glam::Vec2::new(10.0, 10.0);
    shell.pointer(
        floorlight_ui::PointerEvent::Down {
            id: 1,
            pos,
            button: floorlight_ui::PointerButton::Touch,
        },
        100,
        &mut host,
    );
    shell.pointer(
        floorlight_ui::PointerEvent::Up { id: 1, pos },
        150,
        &mut host,
    );
    let before = shell.state.camera.pose();
    d.location_room = None;
    shell.apply_device_settings_for_test(&d);
    assert_eq!(shell.state.camera.pose(), before);
}

/// The screensaver orbit (1.3): after `orbit_s` the house turns at 30 FPS, a touch stops it
/// at once, and a dimmed screen never turns.
#[test]
fn screensaver_orbit_turns_after_the_idle_time_and_stops_on_touch() {
    let (mut shell, _server, mut host) = shell_with(
        minimal_house(),
        (800, 480),
        vec![(eref("light.demo"), state("off", &[]))],
        "en",
    );
    host.device.kiosk.orbit_s = Some(30);
    shell.ui.kiosk = true;
    shell.timer(0, &mut host);
    assert_eq!(
        shell.next_wake_ms(),
        Some(30_000),
        "the orbit is the first wake-up"
    );
    let yaw0 = shell.state.camera.yaw_deg;
    let frames0 = host.redraws;
    let mut t = 30_000;
    while t <= 40_000 {
        shell.timer(t, &mut host);
        t = shell.next_wake_ms().unwrap();
    }
    let turned = (shell.state.camera.yaw_deg - yaw0).abs();
    assert!(
        (35.0..=45.0).contains(&turned),
        "4°/s for 10 s, got {turned}"
    );
    assert!(host.redraws - frames0 > 250, "about 30 frames per second");
    // a touch stops it; the next step is a full idle time away
    shell.pointer(
        PointerEvent::Down {
            id: 1,
            pos: glam::Vec2::new(10.0, 10.0),
            button: PointerButton::Touch,
        },
        t,
        &mut host,
    );
    shell.pointer(
        PointerEvent::Up {
            id: 1,
            pos: glam::Vec2::new(10.0, 10.0),
        },
        t + 50,
        &mut host,
    );
    let yaw1 = shell.state.camera.yaw_deg;
    shell.timer(t + 5_000, &mut host);
    assert_eq!(
        shell.state.camera.yaw_deg, yaw1,
        "no turn right after the touch"
    );
}

#[test]
fn screensaver_orbit_is_off_by_default_and_outside_kiosk_mode() {
    let (mut shell, _server, mut host) = kiosk_shell();
    assert_eq!(shell.next_wake_ms(), Some(120_000), "no orbit configured");
    let (mut plain, _s2, mut host2) = shell_with(
        minimal_house(),
        (800, 480),
        vec![(eref("light.demo"), state("off", &[]))],
        "en",
    );
    host2.device.kiosk.orbit_s = Some(10);
    plain.timer(0, &mut host2);
    assert_eq!(plain.next_wake_ms(), None, "no kiosk, no orbit");
    shell.timer(1, &mut host);
}
