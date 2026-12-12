//! 3D view chrome tests (P8.3.2, P8.9.4): camera tool buttons, the walls, heatmap and
//! layers popovers and the floor stack.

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
        shell.ui.scene_chrome.layers_open(),
        "layers popover should open"
    );

    let all = texts(&out);
    for expected in [
        "Markers",
        "Roof",
        "Exploded",
        "Quality",
        "Views",
        "Sofa corner",
    ] {
        assert!(
            all.iter().any(|t| t.contains(expected)),
            "missing '{expected}' in layers popover texts: {all:?}"
        );
    }
}

#[test]
fn floor_stack_selects_floor() {
    let (mut shell, _s, mut host) = shell_with(two_floor_house(), (1280, 720), vec![], "en");
    settle(&mut shell, &mut host);
    assert_eq!(shell.state.active_floor(), None);
    let og = shell.ui.scene_chrome.floor_stack.plates[1];
    tap(&mut shell, &mut host, og.center(), 64);
    assert_eq!(shell.state.active_floor(), Some(1));
    shell.ui_pass_for_test(600, &mut host);
    let eg = shell.ui.scene_chrome.floor_stack.plates[0];
    tap(&mut shell, &mut host, eg.center(), 700);
    assert_eq!(shell.state.active_floor(), Some(0));
    shell.ui_pass_for_test(1300, &mut host);
    let all = shell.ui.scene_chrome.floor_stack.all.expect("All tile");
    tap(&mut shell, &mut host, all.center(), 1400);
    assert_eq!(shell.state.active_floor(), None);
}

/// U25: the top tile picks "All", a double-click on the stack toggles the exploded view,
/// and a house with one floor has no stack.
#[test]
fn floor_stack_all_and_exploded() {
    let (mut shell, _s, mut host) = shell_with(two_floor_house(), (1280, 720), vec![], "en");
    settle(&mut shell, &mut host);
    let stack = shell.ui.scene_chrome.floor_stack_rect().expect("stack");
    assert!(!shell.ui.exploded);
    let p = shell.ui.scene_chrome.floor_stack.plates[0].center();
    host.events.push(egui::Event::PointerMoved(p));
    shell.ui_pass_for_test(48, &mut host);
    click(&mut shell, &mut host, p, 64);
    click(&mut shell, &mut host, p, 160);
    assert!(shell.ui.exploded, "double-click explodes");
    // the stack spreads (one animation), then the second double-click
    for i in 0..20 {
        shell.ui_pass_for_test(200 + i * 16, &mut host);
    }
    let p = shell.ui.scene_chrome.floor_stack.plates[0].center();
    click(&mut shell, &mut host, p, 900);
    click(&mut shell, &mut host, p, 1000);
    assert!(!shell.ui.exploded, "and back");
    assert!(stack.max.x <= 1280.0 && stack.max.y <= 720.0, "{stack:?}");

    let (mut one, _s, mut host) = shell_with(minimal_house(), (1280, 720), vec![], "en");
    settle(&mut one, &mut host);
    assert!(one.ui.scene_chrome.floor_stack_rect().is_none());
}

#[test]
fn walls_popover_sets_mode() {
    let (mut shell, _s, mut host) = shell_with(minimal_house(), (1280, 720), vec![], "en");
    settle(&mut shell, &mut host);
    assert_eq!(shell.ui.wall_mode, WallMode::Auto);
    let walls = shell
        .ui
        .scene_chrome
        .tool_rect(SceneTool::Walls)
        .expect("walls button");
    tap(&mut shell, &mut host, walls.center(), 48);
    let out = shell.ui_pass_for_test(96, &mut host);
    let high = text_pos(&out, "High").expect("High in the walls popover");
    tap(&mut shell, &mut host, high, 112);
    assert_eq!(shell.ui.wall_mode, WallMode::AllHigh);
    let out = shell.ui_pass_for_test(160, &mut host);
    let low = text_pos(&out, "Low").expect("Low");
    tap(&mut shell, &mut host, low, 176);
    assert_eq!(shell.ui.wall_mode, WallMode::AllLow);
}

#[test]
fn heatmap_popover_sets_value() {
    use floorlight_render::heat::HeatValue;
    let (mut shell, _s, mut host) = shell_with(two_floor_house(), (1280, 720), vec![], "en");
    settle(&mut shell, &mut host);
    assert_eq!(host.prefs.heatmap, None);
    let heat = shell
        .ui
        .scene_chrome
        .tool_rect(SceneTool::Heatmap)
        .expect("heatmap button");
    tap(&mut shell, &mut host, heat.center(), 48);
    let out = shell.ui_pass_for_test(96, &mut host);
    let hum = text_pos(&out, "Humidity").expect("Humidity in the heatmap popover");
    tap(&mut shell, &mut host, hum, 112);
    assert_eq!(host.prefs.heatmap, Some(HeatValue::Humidity));
    // one popover at a time: opening walls closes the heatmap popover
    let walls = shell.ui.scene_chrome.tool_rect(SceneTool::Walls).unwrap();
    tap(&mut shell, &mut host, walls.center(), 200);
    assert_eq!(
        shell.ui.scene_chrome.popover,
        floorlight_ui::scene_chrome::ToolPopover::Walls
    );
}

/// ADR 0061: a click outside a popover only closes it; it does not also land on the
/// scene below.
#[test]
fn outside_click_closes_the_popover_and_stays_there() {
    let (mut shell, _s, mut host) = shell_with(two_floor_house(), (1280, 720), vec![], "en");
    settle(&mut shell, &mut host);
    let layers = shell
        .ui
        .scene_chrome
        .tool_rect(SceneTool::Layers)
        .expect("layers button");
    tap(&mut shell, &mut host, layers.center(), 48);
    assert!(shell.ui.scene_chrome.layers_open());
    let scene_at = egui::pos2(640.0, 420.0);
    tap(&mut shell, &mut host, scene_at, 120);
    shell.ui_pass_for_test(160, &mut host);
    assert!(!shell.ui.scene_chrome.layers_open(), "closed");
    assert!(shell.ui.panel.is_none(), "nothing under the click opened");
}
