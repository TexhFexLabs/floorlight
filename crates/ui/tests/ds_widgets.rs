//! The design system's input components (P8.1.7), headless: clicks, drags and keys go in as
//! raw egui events.

use egui::{Event, Pos2, Rect, pos2, vec2};
use floorlight_ui::ds::widgets::{
    Button, ButtonSize, CodeInput, IconButton, Segmented, Slider, Stepper, Switch, TextField,
};
use floorlight_ui::ds::{Density, icon::Icon};

struct Rig {
    ctx: egui::Context,
    t: f64,
    events: Vec<Event>,
}

impl Rig {
    fn new(density: Density) -> Self {
        let ctx = egui::Context::default();
        let mut t = floorlight_ui::style::Tokens::fallback();
        t.density = density;
        floorlight_ui::style::apply(&ctx, &t, egui::Visuals::dark());
        Self {
            ctx,
            t: 0.0,
            events: Vec::new(),
        }
    }

    /// One frame with the queued events; `add` draws the widgets in a central panel.
    fn frame(&mut self, mut add: impl FnMut(&mut egui::Ui)) {
        self.t += 1.0 / 60.0;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            time: Some(self.t),
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        let mut out = self.ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| add(ui));
        });
        out.textures_delta.clear();
    }

    fn press(&mut self, pos: Pos2, pressed: bool) {
        self.events.push(Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }

    /// Hover, press and release at `pos` over three frames.
    fn click(&mut self, pos: Pos2, mut add: impl FnMut(&mut egui::Ui)) {
        self.events.push(Event::PointerMoved(pos));
        self.frame(&mut add);
        self.press(pos, true);
        self.frame(&mut add);
        self.press(pos, false);
        self.frame(&mut add);
    }
}

#[test]
fn segmented_click_sets_value() {
    let mut r = Rig::new(Density::Mouse);
    let mut v = 0u8;
    let opts = [(0u8, "Auto"), (1, "Hoch"), (2, "Niedrig")];
    let mut rect = Rect::NOTHING;
    r.frame(|ui| rect = Segmented::new("walls", &mut v, &opts).show(ui).rect);
    // the last item ends at the right edge of the group
    let pos = pos2(rect.max.x - 8.0, rect.center().y);
    let mut changed = false;
    r.click(pos, |ui| {
        changed |= Segmented::new("walls", &mut v, &opts).show(ui).changed()
    });
    assert_eq!(v, 2);
    assert!(changed);
}

#[test]
fn switch_click_toggles() {
    let mut r = Rig::new(Density::Mouse);
    let mut on = false;
    let mut rect = Rect::NOTHING;
    r.frame(|ui| rect = Switch::new(&mut on).show(ui).rect);
    r.click(rect.center(), |ui| {
        Switch::new(&mut on).show(ui);
    });
    assert!(on);
    r.click(rect.center(), |ui| {
        Switch::new(&mut on).show(ui);
    });
    assert!(!on);
}

#[test]
fn slider_drag_sets_value_and_does_not_orbit() {
    let mut r = Rig::new(Density::Mouse);
    let mut v = 0.0f32;
    let mut rect = Rect::NOTHING;
    r.frame(|ui| rect = Slider::new(&mut v, 0.0..=100.0).width(400.0).show(ui).rect);
    let (a, b) = (
        pos2(rect.min.x + 20.0, rect.center().y),
        pos2(rect.max.x - 20.0, rect.center().y),
    );
    let mut draw = |ui: &mut egui::Ui| {
        Slider::new(&mut v, 0.0..=100.0).width(400.0).show(ui);
    };
    r.events.push(Event::PointerMoved(a));
    r.frame(&mut draw);
    r.press(a, true);
    r.frame(&mut draw);
    for i in 1..=10 {
        r.events
            .push(Event::PointerMoved(a + (b - a) * (i as f32 / 10.0)));
        r.frame(&mut draw);
    }
    // the slider owns the pointer: the shell does not orbit the 3D view under it
    assert!(r.ctx.egui_is_using_pointer(), "the drag belongs to egui");
    r.press(b, false);
    r.frame(&mut draw);
    drop(draw);
    assert!(v > 90.0, "{v}");
}

#[test]
fn stepper_clamps() {
    let mut r = Rig::new(Density::Mouse);
    let mut v = 29.5f32;
    let fmt = |x: f32| format!("{x:.1}");
    let mut rect = Rect::NOTHING;
    r.frame(|ui| rect = Stepper::new(&mut v, 0.5, 5.0..=30.0, &fmt).show(ui).rect);
    let plus = pos2(rect.max.x - 10.0, rect.center().y);
    let minus = pos2(rect.min.x + 10.0, rect.center().y);
    for _ in 0..3 {
        r.click(plus, |ui| {
            Stepper::new(&mut v, 0.5, 5.0..=30.0, &fmt).show(ui);
        });
    }
    assert_eq!(v, 30.0, "stops at the maximum");
    r.click(minus, |ui| {
        Stepper::new(&mut v, 0.5, 5.0..=30.0, &fmt).show(ui);
    });
    assert_eq!(v, 29.5);
}

#[test]
fn code_input_advances_and_backspaces() {
    let mut r = Rig::new(Density::Mouse);
    let mut code = String::new();
    let id = egui::Id::unique("code");
    let mut rect = Rect::NOTHING;
    r.frame(|ui| rect = CodeInput::new(&mut code, id).show(ui).rect);
    r.click(rect.center(), |ui| {
        CodeInput::new(&mut code, id).show(ui);
    });
    r.events.push(Event::Text("12a3".into()));
    r.frame(|ui| {
        CodeInput::new(&mut code, id).show(ui);
    });
    assert_eq!(code, "123", "digits only");
    r.events.push(Event::Key {
        key: egui::Key::Backspace,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    r.frame(|ui| {
        CodeInput::new(&mut code, id).show(ui);
    });
    assert_eq!(code, "12");
    r.events.push(Event::Text("345678".into()));
    r.frame(|ui| {
        CodeInput::new(&mut code, id).show(ui);
    });
    assert_eq!(code, "123456", "six at most");
}

#[test]
fn text_field_opens_osk_in_kiosk() {
    let mut r = Rig::new(Density::Touch);
    let mut osk = floorlight_ui::osk::Osk::default();
    let i18n = floorlight_ui::I18n::new("de");
    let id = egui::Id::unique("ds-field");
    let mut text = String::new();
    let mut rect = Rect::NOTHING;
    let mut draw = |ui: &mut egui::Ui, osk: &mut floorlight_ui::osk::Osk, rect: &mut Rect| {
        osk.begin_frame(ui.ctx());
        osk.show(ui, &i18n, true);
        *rect = TextField::new(&mut text).id(id).width(300.0).show(ui).rect;
        osk.end_frame(ui.ctx());
    };
    r.frame(|ui| draw(ui, &mut osk, &mut rect));
    let at = rect.center();
    r.click(at, |ui| draw(ui, &mut osk, &mut Rect::NOTHING.clone()));
    r.frame(|ui| draw(ui, &mut osk, &mut Rect::NOTHING.clone()));
    assert_eq!(osk.target(), Some(id), "the keyboard types into the field");
}

#[test]
fn touch_density_buttons_are_44() {
    let mut r = Rig::new(Density::Touch);
    let (mut b, mut i) = (Rect::NOTHING, Rect::NOTHING);
    r.frame(|ui| {
        b = Button::new("OK").size(ButtonSize::S).show(ui).rect;
        i = IconButton::new(Icon::X).size(28.0).show(ui).rect;
    });
    assert!(b.height() >= 44.0, "{b:?}");
    assert!(i.width() >= 44.0 && i.height() >= 44.0, "{i:?}");
    let mut r = Rig::new(Density::Mouse);
    r.frame(|ui| b = Button::new("OK").size(ButtonSize::S).show(ui).rect);
    assert_eq!(b.height(), 28.0);
}

/// P8.1.8: the dotted area fill is built once per data revision and size.
#[test]
fn area_chart_dot_mesh_is_cached_per_rev() {
    use floorlight_ui::ds::data::{AreaChart, DOT_MESH_BUILDS, Series};
    use std::sync::atomic::Ordering;
    let mut r = Rig::new(Density::Mouse);
    let mean: Vec<f32> = (0..96)
        .map(|i| 40.0 + (i as f32 * 0.2).sin() * 10.0)
        .collect();
    let min: Vec<f32> = mean.iter().map(|v| v - 5.0).collect();
    let max: Vec<f32> = mean.iter().map(|v| v + 5.0).collect();
    let mut rev = 1;
    let draw = |ui: &mut egui::Ui, rev: u64| {
        let s = Series {
            mean: &mean,
            min: &min,
            max: &max,
            rev,
        };
        AreaChart::new("cpu-test", s)
            .y_range(0.0, 100.0)
            .threshold(Some(80.0))
            .show(ui);
    };
    r.frame(|ui| draw(ui, rev));
    let built = DOT_MESH_BUILDS.load(Ordering::Relaxed);
    r.frame(|ui| draw(ui, rev));
    r.frame(|ui| draw(ui, rev));
    assert_eq!(
        DOT_MESH_BUILDS.load(Ordering::Relaxed),
        built,
        "same rev: from the cache"
    );
    rev += 1;
    r.frame(|ui| draw(ui, rev));
    assert_eq!(
        DOT_MESH_BUILDS.load(Ordering::Relaxed),
        built + 1,
        "a new rev rebuilds once"
    );
}

#[test]
fn dirty_bar_returns_actions() {
    use floorlight_ui::ds::surfaces::{DirtyAction, DirtyBar};
    let mut r = Rig::new(Density::Mouse);
    let mut out = DirtyAction::None;
    let mut bar_rect = Rect::NOTHING;
    r.frame(|ui| {
        let resp = ui.scope(|ui| {
            DirtyBar::new(true, "Ungespeicherte Änderungen", "Verwerfen", "Speichern").show(ui)
        });
        bar_rect = resp.response.rect;
    });
    assert!(bar_rect.is_positive());
    // the save button is the rightmost thing in the bar
    let save = egui::pos2(bar_rect.max.x - 40.0, bar_rect.center().y);
    r.click(save, |ui| {
        let a = DirtyBar::new(true, "Ungespeicherte Änderungen", "Verwerfen", "Speichern").show(ui);
        if a != DirtyAction::None {
            out = a;
        }
    });
    assert_eq!(out, DirtyAction::Save);
    let mut clean = DirtyAction::Save;
    r.frame(|ui| clean = DirtyBar::new(false, "x", "y", "z").show(ui));
    assert_eq!(clean, DirtyAction::None, "nothing while clean");
}

/// Owner, preview 1: the last item of a segmented bar ran past the bar's edge (the heads
/// were measured without their letter spacing).
#[test]
fn segmented_bar_fits_its_items() {
    use floorlight_ui::ds::widgets::SegmentedBar;
    let mut r = Rig::new(Density::Mouse);
    let (mut items, mut bar) = (Rect::NOTHING, Rect::NOTHING);
    let (mut a, mut b, mut c) = (0usize, 0usize, 0usize);
    r.frame(|ui| {
        let start = ui.next_widget_position();
        items = SegmentedBar::new("fit")
            .group(
                "Theme",
                &mut a,
                &["Obsidian", "Papier", "Graphit Lime", "Terminal"],
            )
            .group("Motion", &mut b, &["Subtle", "Expressive", "Reduced"])
            .group("Density", &mut c, &["Mouse", "Touch"])
            .show(ui)
            .rect;
        bar = Rect::from_min_max(start, ui.min_rect().max);
    });
    assert!(
        items.max.x <= bar.max.x - 2.0,
        "items {items:?} inside bar {bar:?}"
    );
    assert!(
        items.max.x >= bar.max.x - 6.0,
        "no big empty tail: {items:?} {bar:?}"
    );
}

/// P8.4.3: a popover under an anchor near the bottom edge opens above it instead.
#[test]
fn popover_flips_above_when_no_room_below() {
    use floorlight_ui::ds::surfaces::Popover;
    let ctx = egui::Context::default();
    let anchor = egui::Rect::from_min_max(egui::pos2(20.0, 400.0), egui::pos2(200.0, 434.0));
    let mut open = true;
    for i in 0..3 {
        let raw = egui::RawInput {
            time: Some(f64::from(i) * 0.033),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 480.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            Popover::new("flip", anchor).show(ui.ctx(), &mut open, |ui| {
                ui.allocate_space(egui::vec2(100.0, 150.0));
            });
        });
        out.textures_delta.clear();
    }
    let r = ctx
        .memory(|m| m.area_rect(egui::Id::unique("ds-popover").with("flip")))
        .expect("shown");
    assert!(r.max.y <= anchor.min.y, "{r:?} over {anchor:?}");
    assert!(r.min.y >= 0.0);
}

/// The number field is one 34-px box (44 at Touch), and a drag changes its value.
#[test]
fn number_field_has_input_height_and_drags() {
    use floorlight_ui::ds::widgets::NumberField;
    for (density, h) in [(Density::Mouse, 34.0), (Density::Touch, 44.0)] {
        let mut r = Rig::new(density);
        let mut v = 1.0_f32;
        let mut rect = Rect::NOTHING;
        r.frame(|ui| rect = NumberField::new(&mut v).suffix(" m").show(ui).rect);
        assert!((rect.height() - h).abs() < 0.5, "{density:?}: {rect:?}");
        assert!(rect.width() >= 100.0, "{rect:?}");
    }
    let mut r = Rig::new(Density::Mouse);
    let mut v = 1.0_f32;
    let mut rect = Rect::NOTHING;
    r.frame(|ui| rect = NumberField::new(&mut v).show(ui).rect);
    let c = rect.center();
    r.events.push(Event::PointerMoved(c));
    r.frame(|ui| {
        NumberField::new(&mut v).show(ui);
    });
    r.press(c, true);
    r.frame(|ui| {
        NumberField::new(&mut v).show(ui);
    });
    for dx in [10.0, 20.0, 30.0] {
        r.events.push(Event::PointerMoved(pos2(c.x + dx, c.y)));
        r.frame(|ui| {
            NumberField::new(&mut v).show(ui);
        });
    }
    r.press(pos2(c.x + 30.0, c.y), false);
    r.frame(|ui| {
        NumberField::new(&mut v).show(ui);
    });
    assert!(v > 1.1, "a drag to the right raises the value: {v}");
}
