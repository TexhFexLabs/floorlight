//! The heatmap's mini scale in the title block (P8.9.5, U27, D32): one dot per room with a
//! value on a small ramp, only while the heatmap is on; hovering a dot outlines its room.

mod common;

use common::*;
use floorlight_house::{Entity, RoomClimate};
use floorlight_render::heat::HeatValue;

/// Two floors, one room each, both with a temperature sensor; the upper one has no value.
fn heated() -> (
    floorlight_house::House,
    Vec<(
        floorlight_protocol::EntityRef,
        floorlight_protocol::EntityState,
    )>,
) {
    let mut h = two_floor_house();
    for (f, id) in [(0, "sensor.t_eg"), (1, "sensor.t_og")] {
        h.floors[f].rooms[0].climate = Some(RoomClimate {
            temperature: Some(Entity(id.into())),
            ..Default::default()
        });
    }
    let states = vec![
        (eref("sensor.t_eg"), state("21.5", &[])),
        (eref("sensor.t_og"), state("unavailable", &[])),
    ];
    (h, states)
}

#[test]
fn legend_dots_one_per_room_with_value() {
    let (house, states) = heated();
    let (mut shell, _s, mut host) = shell_with(house, (1280, 720), states, "en");
    host.prefs.heatmap = Some(HeatValue::Temperature);
    settle(&mut shell, &mut host);
    let dots = &shell.ui.scene_chrome.heat_dots;
    assert_eq!(dots.len(), 1, "{dots:?}");
    assert_eq!(dots[0].0, (0, 0));
    let scale = area_rect(&shell, "heat-scale").expect("mini scale");
    let title = area_rect(&shell, "scene-title").expect("title");
    // the reported title block includes the scale (the docked panel starts below it)
    let block = shell.ui.scene_chrome.title_rect.expect("title block");
    assert!(block.contains_rect(scale), "{block:?} {scale:?}");
    assert!(
        scale.min.y >= title.max.y - 1.0,
        "under the title: {scale:?} {title:?}"
    );
    // 21.5 °C on the 16–28 °C scale sits just left of the middle
    let x = (dots[0].1.center().x - scale.min.x) / scale.width();
    assert!(x > 0.2 && x < 0.8, "{x}");
    assert!(
        area_rect(&shell, "heat-legend").is_none(),
        "the old legend box is gone"
    );
}

#[test]
fn legend_hidden_when_heatmap_off() {
    let (house, states) = heated();
    let (mut shell, _s, mut host) = shell_with(house, (1280, 720), states, "en");
    settle(&mut shell, &mut host);
    assert!(shell.ui.scene_chrome.heat_dots.is_empty());
    let out = shell.ui_pass_for_test(48, &mut host);
    // the scale's min and max labels are not painted
    let all = texts(&out);
    assert!(!all.iter().any(|t| t == "16 °C" || t == "28 °C"), "{all:?}");
}

#[test]
fn legend_hover_highlights_room() {
    let (house, states) = heated();
    let (mut shell, _s, mut host) = shell_with(house, (1280, 720), states, "en");
    host.prefs.heatmap = Some(HeatValue::Temperature);
    settle(&mut shell, &mut host);
    assert_eq!(shell.ui.scene_chrome.heat_hover, None);
    let dot = shell.ui.scene_chrome.heat_dots[0].1.center();
    host.events.push(egui::Event::PointerMoved(dot));
    shell.ui_pass_for_test(48, &mut host);
    let out = shell.ui_pass_for_test(64, &mut host);
    assert_eq!(shell.ui.scene_chrome.heat_hover, Some((0, 0)));
    // the room's outline in the accent: a closed path
    let accent = floorlight_ui::ds::tokens(shell.egui_ctx()).accent;
    let outlined = out.shapes.iter().any(|c| match &c.shape {
        egui::Shape::Path(p) => {
            p.closed
                && p.points.len() >= 4
                && p.stroke.color == egui::epaint::ColorMode::Solid(accent)
        }
        _ => false,
    });
    assert!(outlined, "no room outline painted");
}

/// The painted rect of the first text galley for which `pred` holds.
fn text_rect(out: &egui::FullOutput, pred: &dyn Fn(&str) -> bool) -> Option<egui::Rect> {
    fn walk(s: &egui::Shape, pred: &dyn Fn(&str) -> bool, found: &mut Option<egui::Rect>) {
        match s {
            egui::Shape::Text(t) if found.is_none() && pred(t.galley.text()) => {
                *found = Some(t.visual_bounding_rect());
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, pred, found)),
            _ => {}
        }
    }
    let mut found = None;
    for c in &out.shapes {
        walk(&c.shape, pred, &mut found);
    }
    found
}

/// F1: an outdoor area (a terrace in the frost) is not on the legend: no dot for it.
#[test]
fn outdoor_rooms_are_not_on_the_legend() {
    let (mut house, _) = heated();
    house.floors[0].rooms[0].outdoor = true;
    let states = vec![
        (eref("sensor.t_eg"), state("-1.35", &[])),
        (eref("sensor.t_og"), state("22", &[])),
    ];
    let (mut shell, _s, mut host) = shell_with(house, (1280, 720), states, "en");
    host.prefs.heatmap = Some(HeatValue::Temperature);
    settle(&mut shell, &mut host);
    let dots = &shell.ui.scene_chrome.heat_dots;
    assert_eq!(dots.len(), 1, "only the indoor room: {dots:?}");
    assert_eq!(dots[0].0, (1, 0));
}

/// F1: a house whose only sensor is outdoors gets the "no sensor" hint, and the hint sits
/// under the value's name, never across it.
#[test]
fn no_sources_hint_does_not_overlap_the_title() {
    for lang in ["en", "de"] {
        let mut house = two_floor_house();
        house.floors[0].rooms[0].outdoor = true;
        house.floors[0].rooms[0].climate = Some(RoomClimate {
            temperature: Some(Entity("sensor.t".into())),
            ..Default::default()
        });
        let states = vec![(eref("sensor.t"), state("-1.35", &[]))];
        let (mut shell, _s, mut host) = shell_with(house, (1280, 720), states, lang);
        host.prefs.heatmap = Some(HeatValue::Temperature);
        settle(&mut shell, &mut host);
        assert!(shell.ui.scene_chrome.heat_dots.is_empty());
        let out = shell.ui_pass_for_test(48, &mut host);
        let title = text_rect(&out, &|s| s == "TEMPERATURE" || s == "TEMPERATUR")
            .expect("the value's name");
        let hint =
            text_rect(&out, &|s| s.contains("sensor") || s.contains("Sensor")).expect("the hint");
        assert!(disjoint(title, hint), "{lang}: {title:?} {hint:?}");
        assert!(hint.min.y >= title.max.y - 0.5, "{lang}: under it");
    }
}
