//! 3D view chrome tests (P8.3.2): camera tool buttons, layers popover, bottom segmented bar
//! and wall cutaway cycling.

mod common;

use common::*;
use floorlight_house::View;
use floorlight_render::views::WallMode;
use floorlight_ui::scene_chrome::SceneTool;

fn step_frames(
    shell: &mut floorlight_ui::app::shell::Shell,
    host: &mut FakeHost,
    start_ms: u64,
    frames: u64,
) -> egui::FullOutput {
    let mut out = shell.ui_pass_for_test(start_ms, host);
    for i in 1..frames {
        out = shell.ui_pass_for_test(start_ms + i * 16, host);
    }
    out
}

#[test]
fn zoom_buttons_change_distance() {
    let (mut shell, _s, mut host) = shell_with(minimal_house(), (1280, 720), vec![], "en");
    settle(&mut shell, &mut host);

    let d0 = shell.state.camera.pose().distance;
    let zin = shell
        .ui
        .scene_chrome
        .tool_rect(SceneTool::ZoomIn)
        .expect("zoom in button");
    tap(&mut shell, &mut host, zin.center(), 48);
    step_frames(&mut shell, &mut host, 80, 40);
    let d1 = shell.state.camera.pose().distance;
    assert!(
        d1 < d0 * 0.9,
        "zoom in should decrease distance: before={d0}, after={d1}"
    );

    let zout = shell
        .ui
        .scene_chrome
        .tool_rect(SceneTool::ZoomOut)
        .expect("zoom out button");
    tap(&mut shell, &mut host, zout.center(), 800);
    step_frames(&mut shell, &mut host, 832, 40);
    let d2 = shell.state.camera.pose().distance;
    assert!(
        d2 > d1 * 1.1,
        "zoom out should increase distance: before={d1}, after={d2}"
    );
}

#[test]
fn north_sets_yaw_zero_after_animation() {
    let (mut shell, _s, mut host) = shell_with(minimal_house(), (1280, 720), vec![], "en");
    // Orbit away from north first so yaw != 0.
    shell.state.camera.orbit(90.0, 0.0);
    settle(&mut shell, &mut host);
    assert!(
        shell.state.camera.pose().yaw_deg.abs() > 5.0,
        "expected non-zero yaw before clicking North: {}",
        shell.state.camera.pose().yaw_deg
    );

    let north = shell
        .ui
        .scene_chrome
        .tool_rect(SceneTool::North)
        .expect("north button");
    tap(&mut shell, &mut host, north.center(), 48);
    step_frames(&mut shell, &mut host, 80, 50);

    let yaw = shell.state.camera.pose().yaw_deg.rem_euclid(360.0);
    let dist_to_zero = yaw.min(360.0 - yaw);
    assert!(
        dist_to_zero < 1.0,
        "North should animate yaw to 0 deg, got {}",
        shell.state.camera.pose().yaw_deg
    );
}

#[test]
fn layers_popover_has_markers_roof_exploded_views_quality() {
    let mut house = two_floor_house();
    house.views.push(View {
        name: "Sofa corner".into(),
        floor: house.floors[0].id.clone(),
        target: (0.0, 0.0, 0.0),
        yaw: 30.0,
        pitch: 40.0,
        dist: 8.0,
        home: true,
    });
    let (mut shell, _s, mut host) = shell_with(house, (1280, 720), vec![], "en");
    settle(&mut shell, &mut host);

    let layers = shell
        .ui
        .scene_chrome
        .tool_rect(SceneTool::Layers)
        .expect("layers button");
    tap(&mut shell, &mut host, layers.center(), 48);
    let out = shell.ui_pass_for_test(96, &mut host);
    assert!(
        shell.ui.scene_chrome.layers_open,
        "layers popover should open"
    );

    let all = texts(&out);
    for expected in [
        "Markers",
        "Roof",
        "Exploded",
        "Quality",
        "VIEWS",
        "Sofa corner",
    ] {
        assert!(
            all.iter().any(|t| t.contains(expected)),
            "missing '{expected}' in layers popover texts: {all:?}"
        );
    }
}

#[test]
fn bottom_bar_floor_selects_floor() {
    let (mut shell, _s, mut host) = shell_with(two_floor_house(), (1280, 720), vec![], "en");
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(48, &mut host);
    assert_eq!(shell.state.active_floor(), None);

    let og_pos = text_pos(&out, "OG").expect("OG segment in bottom bar");
    tap(&mut shell, &mut host, og_pos, 64);
    assert_eq!(shell.state.active_floor(), Some(1));

    let out = shell.ui_pass_for_test(112, &mut host);
    let eg_pos = text_pos(&out, "EG").expect("EG segment in bottom bar");
    tap(&mut shell, &mut host, eg_pos, 128);
    assert_eq!(shell.state.active_floor(), Some(0));

    let out = shell.ui_pass_for_test(176, &mut host);
    let all_pos = text_pos(&out, "All").expect("All segment in bottom bar");
    tap(&mut shell, &mut host, all_pos, 192);
    assert_eq!(shell.state.active_floor(), None);
}

#[test]
fn walls_button_cycles_auto_high_low() {
    let (mut shell, _s, mut host) = shell_with(minimal_house(), (1280, 720), vec![], "en");
    settle(&mut shell, &mut host);
    assert_eq!(shell.ui.wall_mode, WallMode::Auto);

    let walls = shell
        .ui
        .scene_chrome
        .tool_rect(SceneTool::Walls)
        .expect("walls button");
    tap(&mut shell, &mut host, walls.center(), 48);
    assert_eq!(shell.ui.wall_mode, WallMode::AllHigh);

    tap(&mut shell, &mut host, walls.center(), 96);
    assert_eq!(shell.ui.wall_mode, WallMode::AllLow);

    tap(&mut shell, &mut host, walls.center(), 144);
    assert_eq!(shell.ui.wall_mode, WallMode::Auto);
}

/// Spec §5.2: on Compact the bottom bar wraps into rows instead of running off the stage.
#[test]
fn bottom_bar_wraps_on_compact() {
    let (mut shell, _s, mut host) = shell_with(two_floor_house(), (820, 1000), vec![], "en");
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(48, &mut host);
    let bar = shell.ui.scene_chrome.bar_rect.expect("bottom bar");
    assert!(bar.max.x <= 820.0 && bar.min.x >= 0.0, "{bar:?}");
    for label in ["All", "Temperature", "CO₂", "Auto", "Low"] {
        let p = text_pos(&out, label).unwrap_or_else(|| panic!("{label} painted"));
        assert!(bar.contains(p), "{label} at {p:?} inside {bar:?}");
    }
    assert!(bar.height() > 50.0, "two rows: {bar:?}");
}
