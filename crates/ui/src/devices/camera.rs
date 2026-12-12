//! Cameras (`camera.*`, 1.3): a tap opens the panel with the latest snapshot the core
//! host fetched (refreshed every 10 s while open); the object glows while the camera
//! records or streams.

use floorlight_core::{Replica, VisualState, onoff_visual};
use floorlight_house::ObjectKind;
use floorlight_protocol::{Command, EntityRef, EntityState};

use super::{DeviceKind, PanelCtx};

pub struct Camera;

/// The accent of a recording camera (a soft red).
const RECORDING: [f32; 3] = [0.9, 0.18, 0.15];

impl DeviceKind for Camera {
    fn id(&self) -> &'static str {
        "camera"
    }

    fn matches(&self, domain: &str, _: &EntityState, _: &ObjectKind) -> bool {
        domain == "camera"
    }

    fn visual(&self, state: &EntityState) -> VisualState {
        let active = matches!(&*state.state, "recording" | "streaming");
        let as_on = EntityState {
            state: if active { "on" } else { "off" }.into(),
            attributes: Vec::new(),
            last_changed: 0.0,
            last_updated: 0.0,
        };
        onoff_visual(&as_on, RECORDING)
    }

    fn on_tap(&self, _: &Replica, _: &EntityRef) -> Option<Command> {
        None
    }

    fn tap_opens_panel(&self) -> bool {
        true
    }

    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command> {
        let t = crate::ds::tokens(ui.ctx());
        let width = ui.available_width();
        match (ctx.artwork, ctx.camera) {
            (Some(tex), Some(info)) => {
                // keep the picture's aspect inside the panel's width
                let h = width * info.size.y / info.size.x.max(1.0);
                ui.add(
                    egui::Image::new((tex, egui::vec2(width, h))).corner_radius(t.radius.section),
                );
                if info.taken_unix_ms > 0
                    && let Some(ago) = crate::panel::changed_ago(
                        ctx.i18n,
                        info.taken_unix_ms as f64 / 1000.0,
                        info.now_unix_ms,
                    )
                {
                    ui.label(crate::ds::text::small(ago, &t).color(t.dim));
                }
            }
            _ => {
                let key = if ctx.camera.is_some_and(|c| c.unavailable) {
                    "camera-unavailable"
                } else {
                    "camera-loading"
                };
                ui.label(crate::ds::text::body(ctx.i18n.t(key), &t).color(t.dim));
            }
        }
        super::widgets::gap(ui);
        ui.label(crate::ds::text::small(ctx.i18n.t("camera-refresh-hint"), &t).color(t.dim));
        Vec::new()
    }
}
