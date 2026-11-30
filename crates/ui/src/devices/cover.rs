//! `cover`: blinds, shutters, garage doors and gates (P7.1.1). The object's moving slab
//! follows `current_position`; garage doors and gates ask before a tap acts.

use std::sync::Arc;

use floorlight_core::{Replica, VisualState, cover_visual};
use floorlight_house::ObjectKind;
use floorlight_protocol::{AttrValue, Command, EntityRef, EntityState, OptimisticPatch, attr};

use super::{DeviceKind, PanelCtx};

pub struct Cover;

fn device_class(state: &EntityState) -> Option<&str> {
    match attr(&state.attributes, "device_class") {
        Some(AttrValue::Str(s)) => Some(s),
        _ => None,
    }
}

fn is_open(state: &EntityState) -> bool {
    matches!(&*state.state, "open" | "opening")
}

/// `cover.open_cover` or `cover.close_cover`, optimistic.
pub fn cover_command(id: &EntityRef, open: bool) -> Command {
    Command::CallService {
        domain: "cover".into(),
        service: if open { "open_cover" } else { "close_cover" }.into(),
        target: id.clone(),
        data: Vec::new(),
        optimistic: Some(OptimisticPatch {
            state: Some(Arc::from(if open { "open" } else { "closed" })),
            set_attrs: vec![(
                "current_position".into(),
                AttrValue::Num(if open { 100.0 } else { 0.0 }),
            )],
        }),
    }
}

/// `cover.set_cover_position` (0–100, rounded), optimistic.
pub fn cover_position_command(id: &EntityRef, position: f64) -> Command {
    let p = position.clamp(0.0, 100.0).round();
    Command::CallService {
        domain: "cover".into(),
        service: "set_cover_position".into(),
        target: id.clone(),
        data: vec![("position".into(), AttrValue::Num(p))],
        optimistic: Some(OptimisticPatch {
            state: None,
            set_attrs: vec![("current_position".into(), AttrValue::Num(p))],
        }),
    }
}

fn simple(id: &EntityRef, service: &str) -> Command {
    Command::CallService {
        domain: "cover".into(),
        service: service.into(),
        target: id.clone(),
        data: Vec::new(),
        optimistic: None,
    }
}

impl DeviceKind for Cover {
    fn id(&self) -> &'static str {
        "cover"
    }

    fn matches(&self, domain: &str, _: &EntityState, _: &ObjectKind) -> bool {
        domain == "cover"
    }

    fn visual(&self, state: &EntityState) -> VisualState {
        cover_visual(state)
    }

    fn on_tap(&self, replica: &Replica, id: &EntityRef) -> Option<Command> {
        let state = replica.view(id)?;
        if matches!(&*state.state, "unavailable" | "unknown") {
            return None;
        }
        Some(cover_command(id, !is_open(state)))
    }

    fn requires_confirmation(&self, state: &EntityState) -> bool {
        matches!(device_class(state), Some("garage" | "gate"))
    }

    fn tap_label(&self, state: &EntityState) -> Option<&'static str> {
        Some(if is_open(state) {
            "cover-close"
        } else {
            "cover-open"
        })
    }

    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command> {
        let mut out = Vec::new();
        let (id, i18n, now) = (ctx.id, ctx.i18n, ctx.now_ms);
        ui.add_enabled_ui(ctx.enabled, |ui| {
            ui.horizontal(|ui| {
                let mut b = |k| super::widgets::action(ui, &i18n.t(k)).clicked();
                if b("cover-open") {
                    out.push(cover_command(id, true));
                }
                if b("cover-stop") {
                    out.push(simple(id, "stop_cover"));
                }
                if b("cover-close") {
                    out.push(cover_command(id, false));
                }
            });
            if let Some(AttrValue::Num(cur)) = attr(&ctx.state.attributes, "current_position") {
                let mem = &mut *ctx.memory;
                let mut v = mem.local_position.unwrap_or(*cur).clamp(0.0, 100.0);
                super::widgets::gap(ui);
                super::widgets::label_value(
                    ui,
                    &i18n.t("cover-position"),
                    Some(&format!("{v:.0} %")),
                );
                let r = super::widgets::slider(
                    ui,
                    &mut v,
                    0.0..=100.0,
                    crate::ds::widgets::SliderStyle::Thin,
                );
                if r.changed() {
                    mem.local_position = Some(v);
                    if let Some(x) = mem.position.offer(v, now) {
                        out.push(cover_position_command(id, x));
                    }
                }
                if r.drag_stopped() || (r.changed() && !r.dragged()) {
                    if let Some(x) = mem.position.finish() {
                        out.push(cover_position_command(id, x));
                    }
                    mem.local_position = None;
                }
            }
        });
        out
    }
}
