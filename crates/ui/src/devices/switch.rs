//! `switch` and `input_boolean`: a block with an emissive accent while on.

use floorlight_core::{Replica, VisualState, onoff_visual, toggle};
use floorlight_house::ObjectKind;
use floorlight_protocol::{Command, EntityRef, EntityState};

use super::generic::ONOFF_ACCENT;
use super::{DeviceKind, PanelCtx, state_line};

pub struct Switch;

impl DeviceKind for Switch {
    fn id(&self) -> &'static str {
        "switch"
    }

    fn matches(&self, domain: &str, _: &EntityState, _: &ObjectKind) -> bool {
        matches!(domain, "switch" | "input_boolean")
    }

    fn visual(&self, state: &EntityState) -> VisualState {
        onoff_visual(state, ONOFF_ACCENT)
    }

    fn on_tap(&self, replica: &Replica, id: &EntityRef) -> Option<Command> {
        toggle(replica, id)
    }

    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command> {
        state_line(ui, ctx);
        Vec::new()
    }
}
