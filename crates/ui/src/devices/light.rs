//! `light`: real colour and brightness as emissive (SPEC §6); the panel shows only the
//! controls `supported_color_modes` allows (ADR 0012).

use std::sync::Arc;

use floorlight_core::{Replica, VisualState, light_visual, toggle};
use floorlight_house::ObjectKind;
use floorlight_protocol::{
    AttrValue, Attributes, Command, EntityRef, EntityState, OptimisticPatch, attr,
};

use super::{DeviceKind, PanelCtx, state_line};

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
        let mut out = Vec::new();
        state_line(ui, ctx);
        let controls = light_controls(ctx.state);
        let (id, now, i18n) = (ctx.id, ctx.now_ms, ctx.i18n);
        let mem = &mut *ctx.memory;
        let on = &*ctx.state.state == "on";
        ui.add_enabled_ui(ctx.enabled, |ui| {
            // labels sit above the controls so a 280 px panel fits (800 × 480 screens)
            let full = ui.available_width();
            ui.spacing_mut().slider_width = (full - 84.0).max(100.0);
            let label = if on {
                "panel-turn-off"
            } else {
                "panel-turn-on"
            };
            if ui
                .add(egui::Button::new(i18n.t(label)).min_size(egui::vec2(120.0, 40.0)))
                .clicked()
            {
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
                let cur = num(ctx.state, "brightness").map_or(100.0, |b| b / 2.55);
                let mut v = mem.local_brightness.unwrap_or(cur).clamp(1.0, 100.0);
                ui.label(i18n.t("panel-brightness"));
                let r = ui.add(
                    egui::Slider::new(&mut v, 1.0..=100.0)
                        .suffix(" %")
                        .fixed_decimals(0),
                );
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
                let cur = num(ctx.state, "color_temp_kelvin").unwrap_or((lo + hi) / 2.0);
                let mut v = mem.local_kelvin.unwrap_or(cur).clamp(lo, hi);
                ui.label(i18n.t("panel-color-temp"));
                let r = ui.add(
                    egui::Slider::new(&mut v, lo..=hi)
                        .suffix(" K")
                        .fixed_decimals(0),
                );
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
            }
            if controls.wheel {
                ui.label(i18n.t("panel-color"));
                // the 2D picker sizes itself from the slider width
                ui.spacing_mut().slider_width = (full - 56.0).clamp(100.0, 360.0);
                let cur = match attr(&ctx.state.attributes, "hs_color") {
                    Some(AttrValue::List(c)) if c.len() == 2 => match (&c[0], &c[1]) {
                        (AttrValue::Num(h), AttrValue::Num(s)) => [*h, *s],
                        _ => [0.0, 0.0],
                    },
                    _ => [0.0, 0.0],
                };
                let [h, s] = mem.local_hs.unwrap_or(cur);
                let mut hsva =
                    egui::ecolor::Hsva::new((h / 360.0) as f32, (s / 100.0) as f32, 1.0, 1.0);
                // the picker's value fields in the small size, so it fits a 280 px panel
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
            }
        });
        out
    }
}
