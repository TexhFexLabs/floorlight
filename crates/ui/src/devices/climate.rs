//! `climate`: thermostats and air conditioners (P7.1.2). The object is tinted while HA
//! reports heating or cooling; a tap opens the panel with the current temperature, the
//! setpoint and the HVAC modes.

use floorlight_core::{Replica, VisualState, climate_visual};
use floorlight_house::ObjectKind;
use floorlight_protocol::{AttrValue, Command, EntityRef, EntityState, OptimisticPatch, attr};

use super::{DeviceKind, PanelCtx, state_line};

pub struct Climate;

fn num(state: &EntityState, key: &str) -> Option<f64> {
    match attr(&state.attributes, key) {
        Some(AttrValue::Num(v)) if v.is_finite() => Some(*v),
        _ => None,
    }
}

/// `climate.set_temperature`, rounded to `step`, optimistic.
pub fn climate_temperature_command(id: &EntityRef, temperature: f64, step: f64) -> Command {
    let step = if step > 0.0 { step } else { 0.5 };
    let t = (temperature / step).round() * step;
    Command::CallService {
        domain: "climate".into(),
        service: "set_temperature".into(),
        target: id.clone(),
        data: vec![("temperature".into(), AttrValue::Num(t))],
        optimistic: Some(OptimisticPatch {
            state: None,
            set_attrs: vec![("temperature".into(), AttrValue::Num(t))],
        }),
    }
}

/// `climate.set_hvac_mode`, optimistic (the state of a climate entity is its mode).
pub fn climate_mode_command(id: &EntityRef, mode: &str) -> Command {
    Command::CallService {
        domain: "climate".into(),
        service: "set_hvac_mode".into(),
        target: id.clone(),
        data: vec![("hvac_mode".into(), AttrValue::Str(mode.into()))],
        optimistic: Some(OptimisticPatch {
            state: Some(mode.into()),
            set_attrs: Vec::new(),
        }),
    }
}

/// The Fluent key of an HVAC mode, if it is one HA defines.
fn mode_key(mode: &str) -> Option<&'static str> {
    Some(match mode {
        "off" => "climate-mode-off",
        "heat" => "climate-mode-heat",
        "cool" => "climate-mode-cool",
        "heat_cool" => "climate-mode-heat-cool",
        "auto" => "climate-mode-auto",
        "dry" => "climate-mode-dry",
        "fan_only" => "climate-mode-fan-only",
        _ => return None,
    })
}

impl DeviceKind for Climate {
    fn id(&self) -> &'static str {
        "climate"
    }

    fn matches(&self, domain: &str, _: &EntityState, _: &ObjectKind) -> bool {
        domain == "climate"
    }

    fn visual(&self, state: &EntityState) -> VisualState {
        climate_visual(state)
    }

    fn on_tap(&self, _: &Replica, _: &EntityRef) -> Option<Command> {
        None
    }

    fn tap_opens_panel(&self) -> bool {
        true
    }

    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command> {
        let mut out = Vec::new();
        state_line(ui, ctx);
        let (id, i18n, now) = (ctx.id, ctx.i18n, ctx.now_ms);
        let unit = match attr(&ctx.state.attributes, "temperature_unit") {
            Some(AttrValue::Str(u)) => u.to_string(),
            _ => "°C".to_owned(),
        };
        if let Some(t) = num(ctx.state, "current_temperature") {
            let mut args = crate::FluentArgs::new();
            args.set("value", format!("{t:.1} {unit}"));
            ui.label(i18n.t_args("climate-current", Some(&args)));
        }
        let step = num(ctx.state, "target_temp_step").unwrap_or(0.5);
        let lo = num(ctx.state, "min_temp").unwrap_or(7.0);
        let hi = num(ctx.state, "max_temp").unwrap_or(35.0).max(lo + step);
        ui.add_enabled_ui(ctx.enabled, |ui| {
            if let Some(target) = num(ctx.state, "temperature") {
                let mem = &mut *ctx.memory;
                let mut v = mem.local_setpoint.unwrap_or(target).clamp(lo, hi);
                ui.label(i18n.t("climate-target"));
                ui.horizontal(|ui| {
                    let b = |t| egui::Button::new(t).min_size(egui::vec2(44.0, 44.0));
                    if ui.add(b("−")).clicked() {
                        out.push(climate_temperature_command(id, (v - step).max(lo), step));
                    }
                    let r = ui.add(
                        egui::Slider::new(&mut v, lo..=hi)
                            .step_by(step)
                            .suffix(format!(" {unit}")),
                    );
                    if r.changed() {
                        mem.local_setpoint = Some(v);
                        if let Some(x) = mem.setpoint.offer(v, now) {
                            out.push(climate_temperature_command(id, x, step));
                        }
                    }
                    if r.drag_stopped() || (r.changed() && !r.dragged()) {
                        if let Some(x) = mem.setpoint.finish() {
                            out.push(climate_temperature_command(id, x, step));
                        }
                        mem.local_setpoint = None;
                    }
                    if ui.add(b("+")).clicked() {
                        out.push(climate_temperature_command(id, (v + step).min(hi), step));
                    }
                });
            }
            if let Some(AttrValue::List(modes)) = attr(&ctx.state.attributes, "hvac_modes") {
                ui.label(i18n.t("climate-mode"));
                ui.horizontal_wrapped(|ui| {
                    for m in modes {
                        let AttrValue::Str(m) = m else { continue };
                        let label =
                            mode_key(m).map_or_else(|| m.to_string(), |k| i18n.t(k).into_owned());
                        if ui
                            .add(
                                egui::Button::selectable(*ctx.state.state == **m, label)
                                    .min_size(egui::vec2(0.0, 40.0)),
                            )
                            .clicked()
                        {
                            out.push(climate_mode_command(id, m));
                        }
                    }
                });
            }
        });
        out
    }
}
