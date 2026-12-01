//! The motion pass (P8.8.3, design spec §4.4): every animation of the shell settles, and
//! afterwards the UI asks for no more frames.

mod common;

use common::*;
use floorlight_protocol::{AttrValue, EntityState};
use floorlight_ui::app::page::Page;
use floorlight_ui::ds::MotionMode;

fn on() -> EntityState {
    EntityState {
        state: "on".into(),
        attributes: vec![("brightness".into(), AttrValue::Num(200.0))],
        last_changed: 0.0,
        last_updated: 0.0,
    }
}

/// A desktop shell with `mode`, settled.
fn shell(mode: MotionMode) -> (floorlight_ui::app::shell::Shell, FakeHost) {
    let (mut shell, server, mut host) = shell_with(
        minimal_house(),
        (1440, 900),
        vec![(eref("light.demo"), on())],
        "en",
    );
    std::mem::forget(server);
    host.prefs.motion = mode;
    settle(&mut shell, &mut host);
    (shell, host)
}

fn idle(out: &egui::FullOutput) -> bool {
    out.viewport_output[&egui::ViewportId::ROOT].repaint_delay > std::time::Duration::from_secs(1)
}

/// Runs passes for about one second and returns the last output.
fn run_out(
    shell: &mut floorlight_ui::app::shell::Shell,
    host: &mut FakeHost,
    from: u64,
) -> egui::FullOutput {
    let mut out = shell.ui_pass_for_test(from, host);
    for i in 1..70 {
        out = shell.ui_pass_for_test(from + i * 16, host);
    }
    out
}

#[test]
fn panel_page_and_camera_settle_to_idle_in_every_mode() {
    for mode in [
        MotionMode::Expressive,
        MotionMode::Subtle,
        MotionMode::Reduced,
    ] {
        let (mut shell, mut host) = shell(mode);
        assert_eq!(floorlight_ui::ds::tokens(shell.egui_ctx()).motion, mode);
        // the panel slides in
        shell.ui.panel = Some(floorlight_ui::DetailPanel::new("lamp1".into()));
        let first = shell.ui_pass_for_test(100, &mut host);
        assert!(!idle(&first), "{mode:?}: the panel moves");
        assert!(
            idle(&run_out(&mut shell, &mut host, 116)),
            "{mode:?}: panel settled"
        );
        // the list page staggers its rows (Expressive) and the dashboard counts up
        shell.ui.page = Page::List;
        assert!(
            idle(&run_out(&mut shell, &mut host, 1300)),
            "{mode:?}: list settled"
        );
        shell.ui.page = Page::Dashboard;
        assert!(
            idle(&run_out(&mut shell, &mut host, 2500)),
            "{mode:?}: dashboard settled"
        );
        shell.ui.page = Page::Scene3d;
        // a camera flight: 450 ms, or a cut when Reduced
        shell.state.camera.face_north();
        assert!(shell.state.camera.is_moving());
        let out = run_out(&mut shell, &mut host, 3700);
        assert!(!shell.state.camera.is_moving(), "{mode:?}: flight ended");
        assert!(idle(&out), "{mode:?}: idle after the flight");
    }
}
