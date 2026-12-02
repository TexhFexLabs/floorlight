//! `lock`: a pin at the door shows the state (green locked, amber unlocked, red jammed);
//! every lock and unlock asks first (P7.1.3).

use std::sync::Arc;

use floorlight_core::{Replica, VisualState, lock_visual};
use floorlight_house::ObjectKind;
use floorlight_protocol::{Command, EntityRef, EntityState, OptimisticPatch};

use super::{DeviceKind, PanelCtx};

pub struct Lock;

fn is_locked(state: &EntityState) -> bool {
    matches!(&*state.state, "locked" | "locking")
}

/// `lock.lock` or `lock.unlock`; the optimistic state is the transition HA reports.
pub fn lock_command(id: &EntityRef, lock: bool) -> Command {
    Command::CallService {
        domain: "lock".into(),
        service: if lock { "lock" } else { "unlock" }.into(),
        target: id.clone(),
        data: Vec::new(),
        optimistic: Some(OptimisticPatch {
            state: Some(Arc::from(if lock { "locking" } else { "unlocking" })),
            set_attrs: Vec::new(),
        }),
    }
}

impl DeviceKind for Lock {
    fn id(&self) -> &'static str {
        "lock"
    }

    fn matches(&self, domain: &str, _: &EntityState, _: &ObjectKind) -> bool {
        domain == "lock"
    }

    fn visual(&self, state: &EntityState) -> VisualState {
        lock_visual(state)
    }

    fn on_tap(&self, replica: &Replica, id: &EntityRef) -> Option<Command> {
        let state = replica.view(id)?;
        if matches!(&*state.state, "unavailable" | "unknown") {
            return None;
        }
        Some(lock_command(id, !is_locked(state)))
    }

    fn requires_confirmation(&self, _: &EntityState) -> bool {
        true
    }

    fn tap_label(&self, state: &EntityState) -> Option<&'static str> {
        Some(if is_locked(state) {
            "lock-unlock"
        } else {
            "lock-lock"
        })
    }

    /// The panel buttons are deliberate actions: they do not ask again.
    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command> {
        let mut out = Vec::new();
        let (id, i18n) = (ctx.id, ctx.i18n);
        ui.add_enabled_ui(ctx.enabled, |ui| {
            ui.horizontal(|ui| {
                let mut b = |k| super::widgets::action(ui, &i18n.t(k)).clicked();
                if b("lock-lock") {
                    out.push(lock_command(id, true));
                }
                if b("lock-unlock") {
                    out.push(lock_command(id, false));
                }
            });
        });
        out
    }
}
