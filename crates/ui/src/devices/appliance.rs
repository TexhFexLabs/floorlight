//! Appliances (washer, dryer, dishwasher, oven; 1.3): the object glows while the bound
//! entity says it runs (a status word, or a plug's power above 5 W). A tap opens the panel
//! and never switches it: cutting a plug mid-cycle would ruin the wash.

use floorlight_core::{Replica, VisualState};
use floorlight_house::ObjectKind;
use floorlight_protocol::{Command, EntityRef, EntityState};

use super::{DeviceKind, PanelCtx};

pub struct Appliance;

/// The glow of a running appliance (a calm blue).
const RUNNING: [f32; 3] = [0.35, 0.7, 1.0];

impl DeviceKind for Appliance {
    fn id(&self) -> &'static str {
        "appliance"
    }

    fn matches(&self, _: &str, _: &EntityState, object: &ObjectKind) -> bool {
        matches!(object, ObjectKind::Appliance(_))
    }

    fn visual(&self, state: &EntityState) -> VisualState {
        let runs = crate::features::appliance::running(
            Some(state),
            None,
            &floorlight_house::ApplianceBinding::default(),
        );
        if !runs {
            return VisualState::default();
        }
        VisualState {
            emissive: [RUNNING[0], RUNNING[1], RUNNING[2], 0.8],
            ..VisualState::default()
        }
    }

    fn on_tap(&self, _: &Replica, _: &EntityRef) -> Option<Command> {
        None
    }

    fn tap_opens_panel(&self) -> bool {
        true
    }

    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command> {
        super::state_big(ui, ctx);
        let t = crate::ds::tokens(ui.ctx());
        let key = if self.visual(ctx.state).emissive[3] > 0.0 {
            "appliance-running"
        } else {
            "appliance-idle"
        };
        ui.label(crate::ds::text::small(ctx.i18n.t(key), &t).color(t.dim));
        Vec::new()
    }
}
