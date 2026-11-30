//! Scenes, scripts and buttons (P7.1.4): a tap runs them. They have no on/off state to
//! predict (HA reports the time of the last run), so the command is not optimistic.

use floorlight_core::{Replica, VisualState};
use floorlight_house::ObjectKind;
use floorlight_protocol::{Command, EntityRef, EntityState};

use super::{DeviceKind, PanelCtx, state_line};

pub struct Trigger;

/// The domains a trigger runs.
pub const TRIGGER_DOMAINS: [&str; 4] = ["scene", "script", "button", "input_button"];

/// The service that runs a trigger entity, if its domain is one.
pub fn trigger_command(id: &EntityRef) -> Option<Command> {
    let domain = id.domain();
    let service = match domain {
        "scene" | "script" => "turn_on",
        "button" | "input_button" => "press",
        _ => return None,
    };
    Some(Command::CallService {
        domain: domain.into(),
        service: service.into(),
        target: id.clone(),
        data: Vec::new(),
        optimistic: None,
    })
}

impl DeviceKind for Trigger {
    fn id(&self) -> &'static str {
        "trigger"
    }

    fn matches(&self, domain: &str, _: &EntityState, _: &ObjectKind) -> bool {
        TRIGGER_DOMAINS.contains(&domain)
    }

    fn visual(&self, _: &EntityState) -> VisualState {
        VisualState::default()
    }

    fn on_tap(&self, _: &Replica, id: &EntityRef) -> Option<Command> {
        trigger_command(id)
    }

    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command> {
        state_line(ui, ctx);
        let mut out = Vec::new();
        let run = ui.add_enabled(
            ctx.enabled,
            egui::Button::new(ctx.i18n.t("trigger-run")).min_size(egui::vec2(120.0, 44.0)),
        );
        if run.clicked() {
            out.extend(trigger_command(ctx.id));
        }
        out
    }
}
