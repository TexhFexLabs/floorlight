//! `fan`: blades spin with `percentage` (P7.1.2); the panel has on/off, speed and the
//! preset modes HA offers.

use std::sync::Arc;

use floorlight_core::{Replica, VisualState, fan_visual, toggle};
use floorlight_house::ObjectKind;
use floorlight_protocol::{AttrValue, Command, EntityRef, EntityState, OptimisticPatch, attr};

use super::{DeviceKind, PanelCtx};

pub struct Fan;

/// `fan.set_percentage` (0–100, rounded), optimistic; 0 turns the fan off.
pub fn fan_percentage_command(id: &EntityRef, pct: f64) -> Command {
    let p = pct.clamp(0.0, 100.0).round();
    Command::CallService {
        domain: "fan".into(),
        service: "set_percentage".into(),
        target: id.clone(),
        data: vec![("percentage".into(), AttrValue::Num(p))],
        optimistic: Some(OptimisticPatch {
            state: Some(Arc::from(if p > 0.0 { "on" } else { "off" })),
            set_attrs: vec![("percentage".into(), AttrValue::Num(p))],
        }),
    }
}

fn preset_command(id: &EntityRef, mode: &str) -> Command {
    Command::CallService {
        domain: "fan".into(),
        service: "set_preset_mode".into(),
        target: id.clone(),
        data: vec![("preset_mode".into(), AttrValue::Str(mode.into()))],
        optimistic: Some(OptimisticPatch {
            state: Some(Arc::from("on")),
            set_attrs: vec![("preset_mode".into(), AttrValue::Str(mode.into()))],
        }),
    }
}

impl DeviceKind for Fan {
    fn id(&self) -> &'static str {
        "fan"
    }

    fn matches(&self, domain: &str, _: &EntityState, _: &ObjectKind) -> bool {
        domain == "fan"
    }

    fn visual(&self, state: &EntityState) -> VisualState {
        fan_visual(state)
    }

    fn on_tap(&self, replica: &Replica, id: &EntityRef) -> Option<Command> {
        toggle(replica, id)
    }

    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command> {
        let mut out = Vec::new();
        let (id, i18n, now) = (ctx.id, ctx.i18n, ctx.now_ms);
        let on = &*ctx.state.state == "on";
        ui.add_enabled_ui(ctx.enabled, |ui| {
            let label = if on {
                "panel-turn-off"
            } else {
                "panel-turn-on"
            };
            if super::widgets::toggle_card(ui, &i18n.t(label), None, on) {
                out.push(Command::CallService {
                    domain: "fan".into(),
                    service: if on { "turn_off" } else { "turn_on" }.into(),
                    target: id.clone(),
                    data: Vec::new(),
                    optimistic: Some(OptimisticPatch {
                        state: Some(Arc::from(if on { "off" } else { "on" })),
                        set_attrs: Vec::new(),
                    }),
                });
            }
            if let Some(AttrValue::Num(cur)) = attr(&ctx.state.attributes, "percentage") {
                let mem = &mut *ctx.memory;
                let mut v = mem.local_speed.unwrap_or(*cur).clamp(0.0, 100.0);
                super::widgets::gap(ui);
                super::widgets::label_value(ui, &i18n.t("fan-speed"), Some(&format!("{v:.0} %")));
                let r = super::widgets::slider(
                    ui,
                    &mut v,
                    0.0..=100.0,
                    crate::ds::widgets::SliderStyle::Thin,
                );
                if r.changed() {
                    mem.local_speed = Some(v);
                    if let Some(x) = mem.speed.offer(v, now) {
                        out.push(fan_percentage_command(id, x));
                    }
                }
                if r.drag_stopped() || (r.changed() && !r.dragged()) {
                    if let Some(x) = mem.speed.finish() {
                        out.push(fan_percentage_command(id, x));
                    }
                    mem.local_speed = None;
                }
            }
            if let Some(AttrValue::List(modes)) = attr(&ctx.state.attributes, "preset_modes") {
                let current = match attr(&ctx.state.attributes, "preset_mode") {
                    Some(AttrValue::Str(m)) => Some(&**m),
                    _ => None,
                };
                ui.label(i18n.t("fan-preset"));
                ui.horizontal_wrapped(|ui| {
                    for m in modes {
                        if let AttrValue::Str(m) = m
                            && crate::ds::surfaces::Chip::new(m)
                                .toggle(current == Some(&**m))
                                .show(ui)
                                .clicked()
                        {
                            out.push(preset_command(id, m));
                        }
                    }
                });
            }
        });
        out
    }
}
