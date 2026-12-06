//! UI size per device (P10.6.2).

mod common;

use common::*;
use floorlight_ui::app::settings::UiScale;
use floorlight_ui::ds::layout::Breakpoint;

#[test]
fn ui_scale_sets_zoom_factor() {
    let (mut shell, _s, mut host) = shell_with(minimal_house(), (1280, 800), vec![], "en");
    host.device.ui_scale = UiScale::new(120);
    shell.ui_pass_for_test(16, &mut host);
    assert!((shell.egui_ctx().zoom_factor() - 1.2).abs() < 1e-6);
    assert!(
        (shell.scale() - 1.2).abs() < 1e-6,
        "pointer px convert to egui points"
    );
    // back to 100 %
    let mut d = host.device.clone();
    d.ui_scale = UiScale::default();
    host.device = d;
    shell.set_ui_scale(UiScale::default());
    shell.ui_pass_for_test(32, &mut host);
    assert_eq!(shell.egui_ctx().zoom_factor(), 1.0);
    assert_eq!(shell.scale(), 1.0);
}

/// A 1100 px wide window is a desktop at 100 % and compact at 130 % (846 points).
#[test]
fn compact_breakpoint_uses_scaled_width() {
    let (mut shell, _s, mut host) = shell_with(minimal_house(), (1100, 700), vec![], "en");
    settle(&mut shell, &mut host);
    let size = shell.egui_ctx().content_rect().size();
    assert_eq!(Breakpoint::of(size), Breakpoint::Desktop);
    host.device.ui_scale = UiScale::new(130);
    shell.set_ui_scale(host.device.ui_scale);
    host.zoom = Some(shell.ui_zoom());
    settle(&mut shell, &mut host);
    let size = shell.egui_ctx().content_rect().size();
    assert!((size.x - 1100.0 / 1.3).abs() < 1.0, "{size:?}");
    assert_eq!(Breakpoint::of(size), Breakpoint::Compact);
}

/// Safe-area insets come in logical px and shrink with the UI size.
#[test]
fn insets_follow_the_ui_scale() {
    let (mut shell, _s, _host) = shell_with(minimal_house(), (390, 844), vec![], "en");
    shell.set_insets(floorlight_ui::app::shell::Insets {
        top: 48.0,
        bottom: 34.0,
        ..Default::default()
    });
    shell.set_ui_scale(UiScale::new(120));
    assert!((shell.ui.insets.top - 40.0).abs() < 1e-4);
    shell.set_ui_scale(UiScale::default());
    assert_eq!(shell.ui.insets.top, 48.0);
}
