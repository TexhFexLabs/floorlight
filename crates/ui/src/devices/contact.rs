//! Door and window contacts (`binary_sensor` with an opening device class): the bound
//! opening's leaf swings open while the sensor is `on` (SPEC §6, ADR 0011).

use floorlight_core::{Replica, VisualState};
use floorlight_house::ObjectKind;
use floorlight_protocol::{AttrValue, Command, EntityRef, EntityState, attr};

use super::{DeviceKind, PanelCtx, state_line};

/// `device_class` values of a `binary_sensor` that report an opening.
pub const OPENING_CLASSES: [&str; 4] = ["door", "window", "opening", "garage_door"];

pub struct Contact;

impl DeviceKind for Contact {
    fn id(&self) -> &'static str {
        "contact"
    }

    fn matches(&self, domain: &str, state: &EntityState, _: &ObjectKind) -> bool {
        domain == "binary_sensor"
            && matches!(
                attr(&state.attributes, "device_class"),
                Some(AttrValue::Str(c)) if OPENING_CLASSES.contains(&&**c)
            )
    }

    fn visual(&self, state: &EntityState) -> VisualState {
        VisualState {
            open: if &*state.state == "on" { 1.0 } else { 0.0 },
            ..VisualState::default()
        }
    }

    /// Read-only.
    fn on_tap(&self, _: &Replica, _: &EntityRef) -> Option<Command> {
        None
    }

    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command> {
        state_line(ui, ctx);
        Vec::new()
    }
}
