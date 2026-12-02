//! `switch` and `input_boolean`: a block with an emissive accent while on.

use floorlight_core::{Replica, VisualState, light_visual, onoff_visual, toggle};
use floorlight_house::ObjectKind;
use floorlight_protocol::{Command, EntityRef, EntityState};

use super::generic::ONOFF_ACCENT;
use super::{DeviceKind, PanelCtx};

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

    /// A lamp on a smart plug (ADR 0052): while on it lights warm white at full
    /// brightness, like a `light` without colour attributes; off it gives no light.
    fn visual_on(&self, state: &EntityState, object: &ObjectKind) -> VisualState {
        if matches!(object, ObjectKind::Lamp(_)) {
            light_visual(state, [0.0; 4])
        } else {
            self.visual(state)
        }
    }

    fn on_tap(&self, replica: &Replica, id: &EntityRef) -> Option<Command> {
        toggle(replica, id)
    }

    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command> {
        super::onoff_card(ui, ctx)
    }
}
