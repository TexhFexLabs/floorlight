//! `light`: real colour and brightness as emissive (SPEC §6); the panel shows only the
//! controls `supported_color_modes` allows (ADR 0012).

use std::sync::Arc;

use floorlight_core::{Replica, VisualState, light_visual, toggle};
use floorlight_house::ObjectKind;
use floorlight_protocol::{
    AttrValue, Attributes, Command, EntityRef, EntityState, OptimisticPatch, attr,
};

use super::{DeviceKind, PanelCtx};

pub struct Light;

/// Colour-temperature range when the light does not report one.
pub const DEFAULT_KELVIN: (f64, f64) = (2000.0, 6500.0);

/// The controls a light's panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightControls {
    pub brightness: bool,
    /// The slider range in Kelvin.
    pub color_temp: Option<(f64, f64)>,
    pub wheel: bool,
}

fn num(state: &EntityState, key: &str) -> Option<f64> {
    match attr(&state.attributes, key) {
        Some(AttrValue::Num(v)) if v.is_finite() => Some(*v),
        _ => None,
    }
}

/// The controls `supported_color_modes` allows: brightness for every mode except
/// `onoff`, colour temperature for `color_temp`, the wheel for `hs`/`xy`/`rgb*`.
/// No attribute → on/off only.
pub fn light_controls(state: &EntityState) -> LightControls {
    let Some(AttrValue::List(modes)) = attr(&state.attributes, "supported_color_modes") else {
        return LightControls::default();
    };
    let has = |m: &str| {
        modes
            .iter()
            .any(|v| matches!(v, AttrValue::Str(s) if &**s == m))
    };
    let any = |ms: &[&str]| ms.iter().any(|m| has(m));
    let color_temp = has("color_temp").then(|| {
        match (
            num(state, "min_color_temp_kelvin"),
            num(state, "max_color_temp_kelvin"),
        ) {
            (Some(lo), Some(hi)) if lo < hi => (lo, hi),
            _ => DEFAULT_KELVIN,
        }
    });
    LightControls {
        brightness: modes
            .iter()
            .any(|v| !matches!(v, AttrValue::Str(s) if &**s == "onoff")),
        color_temp,
        wheel: any(&["hs", "xy", "rgb", "rgbw", "rgbww"]),
    }
}

/// A panel change to a light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LightChange {
    BrightnessPct(f64),
    Kelvin(f64),
    /// Hue 0–360°, saturation 0–100 %.
    Hs(f64, f64),
}

/// `light.turn_on` with the change as service data and as the optimistic state.
pub fn light_command(id: &EntityRef, change: LightChange) -> Command {
    let n = AttrValue::Num;
    let pair = |a: f64, b: f64| AttrValue::List(vec![n(a), n(b)]);
    let (data, optimistic): (Attributes, Attributes) = match change {
        LightChange::BrightnessPct(p) => {
            let p = p.clamp(1.0, 100.0);
            (
                vec![("brightness_pct".into(), n(p.round()))],
                vec![("brightness".into(), n((p * 255.0 / 100.0).round()))],
            )
        }
        LightChange::Kelvin(k) => (
            vec![("color_temp_kelvin".into(), n(k.round()))],
            vec![("color_temp_kelvin".into(), n(k.round()))],
        ),
        LightChange::Hs(h, s) => {
            let (h, s) = ((h * 10.0).round() / 10.0, (s * 10.0).round() / 10.0);
            (
                vec![("hs_color".into(), pair(h, s))],
                // rgb_color has priority in the visual; the confirmation brings the real one
                vec![("hs_color".into(), pair(h, s))],
            )
        }
    };
    Command::CallService {
        domain: "light".into(),
        service: "turn_on".into(),
        target: id.clone(),
        data,
        optimistic: Some(OptimisticPatch {
            state: Some(Arc::from("on")),
            set_attrs: optimistic,
        }),
    }
}

/// Whether a drag (or click) on a control just ended.
/// The colour temperature track, warm to cold (the mockup's gradient).
const KELVIN_TRACK: [egui::Color32; 3] = [
    egui::Color32::from_rgb(255, 166, 87), // style-ok: the warm end of the kelvin scale
    egui::Color32::from_rgb(255, 238, 222), // style-ok: neutral white of the kelvin scale
    egui::Color32::from_rgb(186, 212, 255), // style-ok: the cold end of the kelvin scale
];

/// The colour swatches (hue °, saturation %): warm tones, then the mockup's hues.
const SWATCHES: [(f64, f64); 8] = [
    (30.0, 62.0),
    (36.0, 42.0),
    (42.0, 15.0),
    (14.0, 78.0),
    (330.0, 72.0),
    (270.0, 62.0),
    (220.0, 72.0),
    (150.0, 66.0),
];

fn hs_color(h: f64, s: f64) -> egui::Color32 {
    egui::ecolor::Hsva::new((h / 360.0) as f32, (s / 100.0) as f32, 1.0, 1.0).into()
}

fn ended(r: &egui::Response) -> bool {
    r.drag_stopped() || (r.changed() && !r.dragged())
}

impl DeviceKind for Light {
    fn id(&self) -> &'static str {
        "light"
    }

    fn matches(&self, domain: &str, _: &EntityState, _: &ObjectKind) -> bool {
        domain == "light"
    }

    /// Off keeps the uploaded colour (alpha 0); the neutral off palette colour arrives
    /// with themes (P5.3.1).
    fn visual(&self, state: &EntityState) -> VisualState {
        light_visual(state, [0.0; 4])
    }

    fn on_tap(&self, replica: &Replica, id: &EntityRef) -> Option<Command> {
        toggle(replica, id)
    }

    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command> {
        use super::widgets::{gap, grouped, label_value, slider, toggle_card};
        use crate::ds::widgets::{SliderStyle, SwatchRow};
        let mut out = Vec::new();
        let controls = light_controls(ctx.state);
        let (id, now, i18n) = (ctx.id, ctx.now_ms, ctx.i18n);
        let lang = i18n.lang();
        let mem = &mut *ctx.memory;
        let on = &*ctx.state.state == "on";
        let t = crate::ds::tokens(ui.ctx());
        ui.add_enabled_ui(ctx.enabled, |ui| {
            let title = i18n.t(if on {
                "panel-turn-off"
            } else {
                "panel-turn-on"
            });
            let hint = i18n.t("panel-hint-tap");
            if toggle_card(ui, &title, Some(&hint), on) {
                out.push(Command::CallService {
                    domain: "light".into(),
                    service: if on { "turn_off" } else { "turn_on" }.into(),
                    target: id.clone(),
                    data: Vec::new(),
                    optimistic: Some(OptimisticPatch {
                        state: Some(Arc::from(if on { "off" } else { "on" })),
                        set_attrs: Vec::new(),
                    }),
                });
            }
            if controls.brightness {
                gap(ui);
                let cur = num(ctx.state, "brightness").map_or(100.0, |b| b / 2.55);
                let mut v = mem.local_brightness.unwrap_or(cur).clamp(1.0, 100.0);
                label_value(ui, &i18n.t("panel-brightness"), Some(&format!("{v:.0} %")));
                let r = slider(ui, &mut v, 1.0..=100.0, SliderStyle::BrightnessBar);
                if r.changed() {
                    mem.local_brightness = Some(v);
                    if let Some(x) = mem.brightness.offer(v, now) {
                        out.push(light_command(id, LightChange::BrightnessPct(x)));
                    }
                }
                if ended(&r) {
                    if let Some(x) = mem.brightness.finish() {
                        out.push(light_command(id, LightChange::BrightnessPct(x)));
                    }
                    mem.local_brightness = None;
                }
            }
            if let Some((lo, hi)) = controls.color_temp {
                gap(ui);
                let cur = num(ctx.state, "color_temp_kelvin").unwrap_or((lo + hi) / 2.0);
                let mut v = mem.local_kelvin.unwrap_or(cur).clamp(lo, hi);
                let value = format!("{} K", grouped(lang, v));
                label_value(ui, &i18n.t("panel-color-temp"), Some(&value));
                let r = slider(ui, &mut v, lo..=hi, SliderStyle::Gradient(&KELVIN_TRACK));
                if r.changed() {
                    mem.local_kelvin = Some(v);
                    if let Some(x) = mem.kelvin.offer(v, now) {
                        out.push(light_command(id, LightChange::Kelvin(x)));
                    }
                }
                if ended(&r) {
                    if let Some(x) = mem.kelvin.finish() {
                        out.push(light_command(id, LightChange::Kelvin(x)));
                    }
                    mem.local_kelvin = None;
                }
                ui.horizontal(|ui| {
                    let mut args = crate::FluentArgs::new();
                    args.set("k", grouped(lang, lo));
                    let warm = i18n.t_args("panel-kelvin-warm", Some(&args)).into_owned();
                    let mut args = crate::FluentArgs::new();
                    args.set("k", grouped(lang, hi));
                    let cold = i18n.t_args("panel-kelvin-cold", Some(&args)).into_owned();
                    ui.label(crate::ds::text::small(warm, &t).color(t.faint));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(crate::ds::text::small(cold, &t).color(t.faint));
                    });
                });
            }
            if controls.wheel {
                gap(ui);
                label_value(ui, &i18n.t("panel-color"), None);
                let cur = match attr(&ctx.state.attributes, "hs_color") {
                    Some(AttrValue::List(c)) if c.len() == 2 => match (&c[0], &c[1]) {
                        (AttrValue::Num(h), AttrValue::Num(s)) => [*h, *s],
                        _ => [0.0, 0.0],
                    },
                    _ => [0.0, 0.0],
                };
                let colors = SWATCHES.map(|(h, s)| hs_color(h, s));
                let near = SWATCHES.iter().position(|&(h, s)| {
                    let dh = (h - cur[0]).abs().min(360.0 - (h - cur[0]).abs());
                    dh < 8.0 && (s - cur[1]).abs() < 10.0
                });
                let mut pick = near.map(|i| colors[i]);
                if SwatchRow::new(&mut pick, &colors).show(ui).changed()
                    && let Some(i) = pick.and_then(|c| colors.iter().position(|x| *x == c))
                {
                    let (h, s) = SWATCHES[i];
                    mem.hs.finish();
                    mem.local_hs = None;
                    out.push(light_command(id, LightChange::Hs(h, s)));
                }
                // any colour: the 2D picker behind a fold (the swatches are the quick path)
                egui::CollapsingHeader::new(crate::ds::text::small(
                    i18n.t("panel-color-custom"),
                    &t,
                ))
                .id_salt(("light-custom-colour", id.id.as_str()))
                .show(ui, |ui| {
                    ui.spacing_mut().slider_width =
                        (ui.available_width() - 56.0).clamp(100.0, 360.0);
                    let [h, s] = mem.local_hs.unwrap_or(cur);
                    let mut hsva =
                        egui::ecolor::Hsva::new((h / 360.0) as f32, (s / 100.0) as f32, 1.0, 1.0);
                    let changed = ui
                        .scope(|ui| {
                            ui.style_mut().override_text_style = Some(egui::TextStyle::Small);
                            egui::widgets::color_picker::color_picker_hsva_2d(
                                ui,
                                &mut hsva,
                                egui::widgets::color_picker::Alpha::Opaque,
                            )
                        })
                        .inner;
                    if changed {
                        let v = [f64::from(hsva.h) * 360.0, f64::from(hsva.s) * 100.0];
                        mem.local_hs = Some(v);
                        if let Some([h, s]) = mem.hs.offer(v, now) {
                            out.push(light_command(id, LightChange::Hs(h, s)));
                        }
                    }
                    if mem.local_hs.is_some() && ui.input(|i| i.pointer.any_released()) {
                        if let Some([h, s]) = mem.hs.finish() {
                            out.push(light_command(id, LightChange::Hs(h, s)));
                        }
                        mem.local_hs = None;
                    }
                });
            }
        });
        out
    }
}
