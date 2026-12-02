//! Screen layout of the 2D chrome, run headless (phase 6 plan, WP5.F).

mod common;

use common::*;

#[test]
fn ui_pass_runs_without_gpu() {
    let (mut shell, _server, mut host) = shell_with(minimal_house(), (800, 480), vec![], "en");
    let out = shell.ui_pass_for_test(16, &mut host);
    assert!(!out.shapes.is_empty());
    assert!(area_rect(&shell, "scene-tools").is_some());
    assert!(area_rect(&shell, "scene-tools").is_some());
}

const SIZES: [(u32, u32); 2] = [(800, 480), (1920, 1080)];

fn inside(r: egui::Rect, size: (u32, u32)) -> bool {
    r.min.x >= 0.0 && r.min.y >= 0.0 && r.max.x <= size.0 as f32 && r.max.y <= size.1 as f32
}

#[test]
fn hud_legend_and_floor_switcher_do_not_overlap() {
    for size in SIZES {
        let (mut shell, _server, mut host) = shell_with(two_floor_house(), size, vec![], "en");
        host.prefs.heatmap = Some(floorlight_render::heat::HeatValue::Temperature);
        shell.key(
            floorlight_ui::app::shell::Key::F3,
            false,
            false,
            0,
            &mut host,
        );
        settle(&mut shell, &mut host);
        let hud = area_rect(&shell, "floorlight-debug-hud").expect("hud");
        let legend = area_rect(&shell, "heat-scale").expect("heat mini scale");
        let bar = area_rect(&shell, "scene-floor-stack").expect("floor stack");
        for (a, b, what) in [
            (hud, legend, "hud/legend"),
            (hud, bar, "hud/stack"),
            (legend, bar, "legend/stack"),
        ] {
            assert!(disjoint(a, b), "{what} overlap at {size:?}: {a:?} {b:?}");
        }
        for r in [hud, legend, bar] {
            assert!(inside(r, size), "{r:?} outside {size:?}");
        }
    }
}

#[test]
fn top_left_menus_do_not_overlap() {
    for size in SIZES {
        let (mut shell, _server, mut host) = shell_with(two_floor_house(), size, vec![], "en");
        settle(&mut shell, &mut host);
        let title = area_rect(&shell, "scene-title").expect("scene title");
        let tools = area_rect(&shell, "scene-tools").expect("scene tools");
        let bar = area_rect(&shell, "scene-floor-stack").expect("floor stack");
        assert!(disjoint(title, tools), "{title:?} {tools:?}");
        assert!(disjoint(title, bar), "{title:?} {bar:?}");
        assert!(inside(title, size), "{title:?} outside {size:?}");
    }
}

#[test]
fn top_right_menus_do_not_overlap() {
    for size in SIZES {
        let (mut shell, _server, mut host) = shell_with(two_floor_house(), size, vec![], "en");
        settle(&mut shell, &mut host);
        let tools = area_rect(&shell, "scene-tools").expect("scene tools");
        let bar = area_rect(&shell, "scene-floor-stack").expect("floor stack");
        assert!(disjoint(tools, bar), "{tools:?} {bar:?}");
        assert!(inside(tools, size), "{tools:?} outside {size:?}");
        if let Some(status) = shell.ui.scene_chrome.status_rect {
            assert!(disjoint(tools, status), "{tools:?} {status:?}");
            assert!(disjoint(bar, status), "{bar:?} {status:?}");
            assert!(inside(status, size), "{status:?} outside {size:?}");
        }
    }
}

#[test]
fn climate_badges_appear_for_bound_rooms() {
    let mut house = minimal_house();
    house.floors[0].rooms[0].climate = Some(floorlight_house::RoomClimate {
        temperature: Some(floorlight_house::Entity("sensor.living_temperature".into())),
        ..Default::default()
    });
    let (mut shell, _server, mut host) = shell_with(
        house,
        (1920, 1080),
        vec![(
            eref("sensor.living_temperature"),
            state("21.5", &[("unit_of_measurement", "°C")]),
        )],
        "en",
    );
    settle(&mut shell, &mut host);
    let out = shell.ui_pass_for_test(48, &mut host);
    assert!(
        texts(&out).iter().any(|t| t.contains("21.5")),
        "{:?}",
        texts(&out)
    );
}
