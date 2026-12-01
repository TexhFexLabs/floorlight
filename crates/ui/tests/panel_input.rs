//! Pointer input on egui panels never reaches the camera (phase 6 plan, Task 5.F.4).

mod common;

use common::*;

fn lamp() -> (
    floorlight_protocol::EntityRef,
    floorlight_protocol::EntityState,
) {
    let mut s = state("on", &[]);
    s.attributes.push((
        "brightness".into(),
        floorlight_protocol::AttrValue::Num(128.0),
    ));
    s.attributes.push((
        "supported_color_modes".into(),
        floorlight_protocol::AttrValue::List(vec![floorlight_protocol::AttrValue::Str(
            "brightness".into(),
        )]),
    ));
    (eref("light.demo"), s)
}

/// A shell with the lamp's detail panel open (docked left at 1920×1080, P8.4.1).
fn open_panel() -> (
    floorlight_ui::app::shell::Shell,
    floorlight_core::ServerEnd,
    FakeHost,
) {
    let (mut shell, server, mut host) =
        shell_with(minimal_house(), (1920, 1080), vec![lamp()], "en");
    shell.ui.panel = Some(floorlight_ui::DetailPanel::new("lamp1".into()));
    settle(&mut shell, &mut host);
    (shell, server, host)
}

fn pose(shell: &floorlight_ui::app::shell::Shell) -> (f32, f32, f32) {
    let p = shell.state.camera.pose();
    (p.yaw_deg, p.pitch_deg, p.distance)
}

/// Inside the docked panel (330 px wide, right of the rail, P8.4.1).
const ON_PANEL: egui::Pos2 = egui::pos2(250.0, 600.0);

#[test]
fn drag_on_the_panel_does_not_orbit() {
    let (mut shell, _s, mut host) = open_panel();
    let before = pose(&shell);
    mouse_drag(
        &mut shell,
        &mut host,
        ON_PANEL,
        ON_PANEL + egui::vec2(-150.0, 120.0),
        100,
    );
    assert_eq!(pose(&shell), before);
}

#[test]
fn touch_drag_on_the_panel_does_not_orbit() {
    let (mut shell, _s, mut host) = open_panel();
    let before = pose(&shell);
    touch_drag(
        &mut shell,
        &mut host,
        ON_PANEL,
        ON_PANEL + egui::vec2(-150.0, 120.0),
        100,
    );
    assert_eq!(pose(&shell), before);
}

#[test]
fn drag_from_panel_into_scene_stays_with_egui() {
    let (mut shell, _s, mut host) = open_panel();
    let before = pose(&shell);
    mouse_drag(
        &mut shell,
        &mut host,
        ON_PANEL,
        egui::pos2(900.0, 500.0),
        100,
    );
    assert_eq!(pose(&shell), before);
}

#[test]
fn drag_in_free_scene_still_orbits() {
    let (mut shell, _s, mut host) = open_panel();
    let before = pose(&shell);
    mouse_drag(
        &mut shell,
        &mut host,
        egui::pos2(600.0, 500.0),
        egui::pos2(800.0, 560.0),
        100,
    );
    assert_ne!(pose(&shell), before);
}

#[test]
fn chrome_stays_clear_of_the_detail_panel() {
    for size in [(800u32, 480u32), (1920, 1080)] {
        let (mut shell, _s, mut host) = shell_with(two_floor_house(), size, vec![lamp()], "en");
        host.prefs.heatmap = Some(floorlight_render::heat::HeatValue::Temperature);
        shell.ui.panel = Some(floorlight_ui::DetailPanel::new("lamp1".into()));
        settle(&mut shell, &mut host);
        // the panel follows the title block (with the heat scale) one pass later
        shell.ui_pass_for_test(48, &mut host);
        let free = shell.ui.egui_free_rect.expect("free rect");
        let screen = size.0 as f32 * size.1 as f32;
        assert!(
            free.area() < 0.9 * screen,
            "the panel is not in the free rect: {free:?}"
        );
        let panel = shell.ui.panel_rect.expect("panel rect");
        for id in ["scene-tools", "scene-floor-stack"] {
            let r = area_rect(&shell, id).unwrap_or_else(|| panic!("{id}"));
            assert!(
                free.contains_rect(r),
                "{id} {r:?} outside the free rect {free:?} at {size:?}"
            );
        }
        // the title block keeps the stage's top left, above the docked panel (P8.4.1)
        let title = area_rect(&shell, "scene-title").expect("title");
        assert!(
            disjoint(title, panel),
            "title {title:?} on the panel {panel:?}"
        );
        // the heatmap's mini scale is part of the title block (P8.9.5)
        let scale = area_rect(&shell, "heat-scale").expect("heat mini scale");
        assert!(
            disjoint(scale, panel),
            "mini scale {scale:?} on the panel {panel:?}"
        );
    }
}
