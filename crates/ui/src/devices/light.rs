//! `light`: real colour and brightness as emissive (SPEC §6). Lamp shapes and the full
//! panel come with P2.1.2 and P2.1.5.

use floorlight_core::{Replica, VisualState, light_visual, toggle};
use floorlight_house::ObjectKind;
use floorlight_protocol::{Command, EntityRef, EntityState};

use super::{DeviceKind, PanelCtx, state_line};

pub struct Light;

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

    fn panel(&self, ui: &mut egui::Ui, ctx: &PanelCtx<'_>) -> Vec<Command> {
        state_line(ui, ctx);
        Vec::new()
    }
}
