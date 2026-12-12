//! The detail panel (P2.1.5): layout, mode-aware light controls, commands and fit.

use floorlight_protocol::{AttrValue, Command, EntityRef, EntityState, OptimisticPatch, SourceId};
use floorlight_ui::I18n;
use floorlight_ui::devices::{DeviceRegistry, LightControls, light_command, light_controls};
use floorlight_ui::panel::{DetailPanel, PanelLayout, PanelTarget};

fn light(modes: Option<&[&str]>, extra: Vec<(&str, AttrValue)>) -> EntityState {
    let mut attributes: Vec<(Box<str>, AttrValue)> =
        extra.into_iter().map(|(k, v)| (k.into(), v)).collect();
    if let Some(m) = modes {
        attributes.push((
            "supported_color_modes".into(),
            AttrValue::List(m.iter().map(|s| AttrValue::Str((*s).into())).collect()),
        ));
    }
    attributes.sort_by(|a, b| a.0.cmp(&b.0));
    EntityState {
        state: "on".into(),
        attributes,
        last_changed: 0.0,
        last_updated: 0.0,
    }
}

/// P8.4.1: docked on Desktop, a sheet on Compact (the kiosk's 800 × 480) and Phone.
#[test]
fn layout() {
    assert_eq!(PanelLayout::for_size(1440.0, 900.0), PanelLayout::Side);
    assert_eq!(
        PanelLayout::for_size(800.0, 480.0),
        PanelLayout::BottomSheet
    );
    assert_eq!(
        PanelLayout::for_size(390.0, 844.0),
        PanelLayout::BottomSheet
    );
    assert_eq!(
        PanelLayout::for_size(1200.0, 500.0),
        PanelLayout::BottomSheet
    );
}

#[test]
fn controls_follow_modes() {
    let none = LightControls::default();
    assert_eq!(light_controls(&light(Some(&["onoff"]), vec![])), none);
    // review focus 1: no attribute at all → toggle only
    assert_eq!(light_controls(&light(None, vec![])), none);
    assert_eq!(
        light_controls(&light(Some(&["brightness"]), vec![])),
        LightControls {
            brightness: true,
            ..none
        }
    );
    let both = light_controls(&light(
        Some(&["color_temp", "hs"]),
        vec![
            ("min_color_temp_kelvin", AttrValue::Num(2200.0)),
            ("max_color_temp_kelvin", AttrValue::Num(6000.0)),
        ],
    ));
    assert_eq!(
        both,
        LightControls {
            brightness: true,
            color_temp: Some((2200.0, 6000.0)),
            wheel: true,
        }
    );
    // colour temperature without a range falls back to 2000–6500 K
    let ct = light_controls(&light(Some(&["color_temp"]), vec![]));
    assert_eq!(ct.color_temp, Some((2000.0, 6500.0)));
    for m in ["xy", "rgb", "rgbw", "rgbww"] {
        assert!(light_controls(&light(Some(&[m]), vec![])).wheel, "{m}");
    }
}

#[test]
fn slider_commands_are_optimistic() {
    let id = EntityRef::new(SourceId(0), "light.a");
    let Command::CallService {
        domain,
        service,
        data,
        optimistic,
        ..
    } = light_command(
        &id,
        floorlight_ui::devices::LightChange::BrightnessPct(50.0),
    );
    assert_eq!((&*domain, &*service), ("light", "turn_on"));
    assert_eq!(&*data[0].0, "brightness_pct");
    assert_eq!(
        optimistic,
        Some(OptimisticPatch {
            state: Some("on".into()),
            set_attrs: vec![("brightness".into(), AttrValue::Num(128.0))],
        })
    );
    let Command::CallService { data, .. } =
        light_command(&id, floorlight_ui::devices::LightChange::Hs(120.0, 80.0));
    assert_eq!(&*data[0].0, "hs_color");
}

/// Renders the panel headless at a logical screen size; returns the panel's rect.
fn panel_rect(w: f32, h: f32, modes: &[&str]) -> egui::Rect {
    let ctx = egui::Context::default();
    let registry = DeviceRegistry::builtin();
    let i18n = I18n::new("en");
    let id = EntityRef::new(SourceId(0), "light.a");
    let state = light(
        Some(modes),
        vec![("friendly_name", AttrValue::Str("Living room".into()))],
    );
    let mut panel = DetailPanel::new("lamp1".into());
    let mut rect = egui::Rect::NOTHING;
    // a second of frames: the panel's slide-in animation has settled
    for i in 0..30 {
        let raw = egui::RawInput {
            time: Some(f64::from(i) * 0.033),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(w, h),
            )),
            ..Default::default()
        };
        let mut full = ctx.run_ui(raw, |ui| {
            let out = panel.show(
                ui,
                PanelLayout::for_size(w, h),
                Some(PanelTarget {
                    id: &id,
                    state: &state,
                    kind: registry.by_id("light").unwrap(),
                    artwork: None,
                    replica: None,
                    object_remote: None,
                    camera: None,
                }),
                &Default::default(),
                &i18n,
                0,
                true,
            );
            rect = out.rect;
        });
        full.textures_delta.clear();
    }
    rect
}

#[test]
fn fits_small_and_portrait() {
    let mode_sets: [&[&str]; 4] = [
        &["onoff"],
        &["brightness"],
        &["color_temp"],
        &["color_temp", "hs"],
    ];
    for (w, h) in [(800.0, 480.0), (1080.0, 1920.0)] {
        for modes in mode_sets {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            let r = panel_rect(w, h, modes);
            assert!(r.is_positive(), "{w}×{h} {modes:?}: the panel was drawn");
            assert!(
                screen.expand(0.5).contains_rect(r),
                "{w}×{h} {modes:?}: {r:?}"
            );
        }
    }
}

/// Review focus 4: the connection drops while a slider is dragged. Nothing goes out, and
/// the pending final value is dropped, never sent after the reconnect.
#[test]
fn disconnect_drops_the_pending_slider_value() {
    let ctx = egui::Context::default();
    let registry = DeviceRegistry::builtin();
    let i18n = I18n::new("en");
    let id = EntityRef::new(SourceId(0), "light.a");
    let state = light(Some(&["brightness"]), vec![]);
    let mut panel = DetailPanel::new("lamp1".into());
    // a drag in progress: one value went out, the next is pending
    assert!(panel.memory.brightness.offer(40.0, 0).is_some());
    assert!(panel.memory.brightness.offer(45.0, 10).is_none());
    panel.memory.local_brightness = Some(45.0);
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(800.0, 480.0),
        )),
        ..Default::default()
    };
    let mut commands = None;
    let mut full = ctx.run_ui(raw, |ui| {
        let out = panel.show(
            ui,
            PanelLayout::Side,
            Some(PanelTarget {
                id: &id,
                state: &state,
                kind: registry.by_id("light").unwrap(),
                artwork: None,
                replica: None,
                object_remote: None,
                camera: None,
            }),
            &Default::default(),
            &i18n,
            20,
            false,
        );
        commands = Some(out.commands);
    });
    full.textures_delta.clear();
    assert_eq!(commands.unwrap().len(), 0);
    assert_eq!(
        panel.memory.brightness.finish(),
        None,
        "the pending value is gone"
    );
    assert_eq!(panel.memory.local_brightness, None);
}

fn panel_texts(state: &EntityState) -> Vec<String> {
    fn walk(s: &egui::Shape, out: &mut Vec<String>) {
        match s {
            egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let ctx = egui::Context::default();
    let registry = DeviceRegistry::builtin();
    let i18n = I18n::new("en");
    let id = EntityRef::new(SourceId(0), "light.a");
    let mut panel = DetailPanel::new("lamp1".into());
    let mut out = Vec::new();
    for i in 0..3 {
        let raw = egui::RawInput {
            time: Some(f64::from(i) * 0.033),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1440.0, 900.0),
            )),
            ..Default::default()
        };
        let mut full = ctx.run_ui(raw, |ui| {
            panel.show(
                ui,
                PanelLayout::Side,
                Some(PanelTarget {
                    id: &id,
                    state,
                    kind: registry.by_id("light").unwrap(),
                    artwork: None,
                    replica: None,
                    object_remote: None,
                    camera: None,
                }),
                &Default::default(),
                &i18n,
                0,
                true,
            );
        });
        full.textures_delta.clear();
        out.clear();
        for c in &full.shapes {
            walk(&c.shape, &mut out);
        }
    }
    out
}

/// P8.4.2: the colour temperature track is labelled with the light's own range, and the
/// on/off card names the action.
#[test]
fn light_kelvin_range_from_attributes() {
    let s = light(
        Some(&["color_temp", "hs"]),
        vec![
            ("min_color_temp_kelvin", AttrValue::Num(2200.0)),
            ("max_color_temp_kelvin", AttrValue::Num(6000.0)),
            ("color_temp_kelvin", AttrValue::Num(2700.0)),
            ("brightness", AttrValue::Num(199.0)),
        ],
    );
    let t = panel_texts(&s);
    for want in [
        "warm 2,200 K",
        "cold 6,000 K",
        "Turn off",
        "2,700 K",
        "78 %",
    ] {
        assert!(t.iter().any(|x| x == want), "{want}: {t:?}");
    }
}
