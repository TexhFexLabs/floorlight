//! `climate`: thermostats and air conditioners (P7.1.2). The object is tinted while HA
//! reports heating or cooling; a tap opens the panel with the current temperature, the
//! setpoint and the HVAC modes.

use floorlight_core::{Replica, VisualState, climate_visual};
use floorlight_house::ObjectKind;
use floorlight_protocol::{AttrValue, Command, EntityRef, EntityState, OptimisticPatch, attr};

use super::{DeviceKind, PanelCtx};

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
        let (id, i18n, now) = (ctx.id, ctx.i18n, ctx.now_ms);
        let unit = match attr(&ctx.state.attributes, "temperature_unit") {
            Some(AttrValue::Str(u)) => u.to_string(),
            _ => "°C".to_owned(),
        };
        if let Some(t) = num(ctx.state, "current_temperature") {
            let mut args = crate::FluentArgs::new();
            let formatted = crate::overlay::format::number(t, 1, false, i18n.lang());
            args.set("value", format!("{formatted} {unit}"));
            ui.label(
                crate::ds::text::body(
                    i18n.t_args("climate-current", Some(&args)),
                    &crate::ds::tokens(ui.ctx()),
                )
                .color(crate::ds::tokens(ui.ctx()).dim),
            );
        }
        let step = num(ctx.state, "target_temp_step").unwrap_or(0.5);
        let lo = num(ctx.state, "min_temp").unwrap_or(7.0);
        let hi = num(ctx.state, "max_temp").unwrap_or(35.0).max(lo + step);
        ui.add_enabled_ui(ctx.enabled, |ui| {
            if let Some(target) = num(ctx.state, "temperature") {
                let tk = crate::ds::tokens(ui.ctx());
                let mem = &mut *ctx.memory;
                let v = mem.local_setpoint.unwrap_or(target).clamp(lo, hi);
                super::widgets::gap(ui);
                super::widgets::label_value(ui, &i18n.t("climate-target"), None);
                // the setpoint in big light type, a stepper beside it
                ui.horizontal(|ui| {
                    let setpoint_text = crate::overlay::format::number(v, 1, false, i18n.lang());
                    ui.label(crate::ds::text::display(
                        format!("{setpoint_text} {unit}"),
                        &tk,
                        true,
                    ));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut f = v as f32;
                        let lang = i18n.lang();
                        let fmt =
                            |x: f32| crate::overlay::format::number(f64::from(x), 1, false, lang);
                        if crate::ds::widgets::Stepper::new(
                            &mut f,
                            step as f32,
                            lo as f32..=hi as f32,
                            &fmt,
                        )
                        .show(ui)
                        .changed()
                        {
                            let x = f64::from(f);
                            mem.local_setpoint = Some(x);
                            if let Some(x) = mem.setpoint.offer(x, now) {
                                out.push(climate_temperature_command(id, x, step));
                            }
                        }
                    });
                });
                // a stepper click is final: send what the throttle held back
                if mem.local_setpoint.is_some() && !ui.input(|i| i.pointer.any_down()) {
                    if let Some(x) = mem.setpoint.finish() {
                        out.push(climate_temperature_command(id, x, step));
                    }
                    mem.local_setpoint = None;
                }
            }
            if let Some(AttrValue::List(modes)) = attr(&ctx.state.attributes, "hvac_modes") {
                super::widgets::gap(ui);
                super::widgets::label_value(ui, &i18n.t("climate-mode"), None);
                ui.horizontal_wrapped(|ui| {
                    for m in modes {
                        let AttrValue::Str(m) = m else { continue };
                        let label =
                            mode_key(m).map_or_else(|| m.to_string(), |k| i18n.t(k).into_owned());
                        if crate::ds::widgets::Button::new(&label)
                            .kind(crate::ds::widgets::ButtonKind::Secondary)
                            .selected(*ctx.state.state == **m)
                            .show(ui)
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
