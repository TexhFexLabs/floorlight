//! Robot vacuums (`vacuum.*`, 1.3): a tap starts or pauses the robot; a start asks first
//! (owner decision E4, 2026-12-13), a pause acts at once. The panel shows its state with
//! start/pause and "back to the dock". Rooms are cleaned from the room sheet.

use floorlight_core::{Replica, VisualState, onoff_visual};
use floorlight_house::ObjectKind;
use floorlight_protocol::{Command, EntityRef, EntityState};

use super::{DeviceKind, PanelCtx};
use crate::features::vacuum::{VacuumState, return_command, tap_command};

pub struct Vacuum;

/// A tap on the robot in `state` starts it.
fn starts(state: &EntityState) -> bool {
    !matches!(
        VacuumState::of(&state.state),
        VacuumState::Cleaning | VacuumState::Unknown
    )
}

const BUSY: [f32; 3] = [0.3, 0.85, 0.55];

impl DeviceKind for Vacuum {
    fn id(&self) -> &'static str {
        "vacuum"
    }

    fn matches(&self, domain: &str, _: &EntityState, _: &ObjectKind) -> bool {
        domain == "vacuum"
    }

    fn visual(&self, state: &EntityState) -> VisualState {
        let busy = VacuumState::of(&state.state).is_busy();
        let as_on = EntityState {
            state: if busy { "on" } else { "off" }.into(),
            attributes: Vec::new(),
            last_changed: 0.0,
            last_updated: 0.0,
        };
        onoff_visual(&as_on, BUSY)
    }

    fn on_tap(&self, replica: &Replica, id: &EntityRef) -> Option<Command> {
        tap_command(id, replica.view(id)?)
    }

    /// A whole-house clean is a big action for a stray tap: asks before a start, never
    /// before a pause.
    fn requires_confirmation(&self, state: &EntityState) -> bool {
        starts(state)
    }

    fn tap_label(&self, state: &EntityState) -> Option<&'static str> {
        starts(state).then_some("vacuum-start")
    }

    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command> {
        let t = crate::ds::tokens(ui.ctx());
        let state = VacuumState::of(&ctx.state.state);
        ui.label(crate::ds::text::display(ctx.i18n.t(state.key()), &t, true));
        super::widgets::gap(ui);
        let mut out = Vec::new();
        ui.add_enabled_ui(ctx.enabled, |ui| {
            ui.horizontal(|ui| {
                let key = if state == VacuumState::Cleaning {
                    "vacuum-pause"
                } else {
                    "vacuum-start"
                };
                if super::widgets::action(ui, &ctx.i18n.t(key)).clicked()
                    && let Some(c) = tap_command(ctx.id, ctx.state)
                {
                    out.push(c);
                }
                if state != VacuumState::Docked
                    && super::widgets::action(ui, &ctx.i18n.t("vacuum-dock")).clicked()
                {
                    out.push(return_command(ctx.id));
                }
            });
        });
        out
    }
}
