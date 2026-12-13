//! The fallback kinds: display-only `generic` and the generic on/off block.

use floorlight_core::{Replica, VisualState, onoff_visual, toggle};
use floorlight_house::ObjectKind;
use floorlight_protocol::{Command, EntityRef, EntityState};

use super::{DeviceKind, PanelCtx};

/// Accent of an on/off block while on, linear RGB.
pub const ONOFF_ACCENT: [f32; 3] = [0.25, 0.85, 0.65];

/// Domains that report a state but cannot be switched.
pub const READ_ONLY_DOMAINS: [&str; 3] = ["binary_sensor", "sensor", "sun"];

/// Display only: shows the state, a tap does nothing.
pub struct Generic;

impl DeviceKind for Generic {
    fn id(&self) -> &'static str {
        "generic"
    }

    fn matches(&self, _: &str, _: &EntityState, _: &ObjectKind) -> bool {
        true
    }

    fn visual(&self, _: &EntityState) -> VisualState {
        VisualState::default()
    }

    fn on_tap(&self, _: &Replica, _: &EntityRef) -> Option<Command> {
        None
    }

    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command> {
        if ctx.id.domain() == "sensor" && crate::overlay::format::numeric(ctx.state).is_some() {
            sensor_panel(ui, ctx);
        } else {
            super::state_big(ui, ctx);
        }
        Vec::new()
    }
}

/// A numeric sensor's panel (phase 6 plan, Task 5.F.2): the value in large type, then
/// its 24 h chart from the client's history mirror.
fn sensor_panel(ui: &mut egui::Ui, ctx: &PanelCtx<'_>) {
    use crate::overlay::format::{format_value, kind_of};
    let mut text = String::new();
    format_value(&mut text, ctx.state, kind_of(ctx.state), ctx.i18n.lang());
    ui.label(crate::ds::text::display(
        text,
        &crate::ds::tokens(ui.ctx()),
        true,
    ));
    ui.add_space(crate::ds::tokens(ui.ctx()).space[1]);
    let empty = ctx.i18n.t("sensor-no-history");
    match ctx.replica {
        Some(r) => crate::dashboard::chart::draw_detail_chart(
            ui,
            ctx.id,
            r.history(),
            None,
            None,
            ui.visuals().selection.bg_fill,
            ctx.i18n.lang(),
            &empty,
        ),
        None => {
            ui.label(empty.as_ref());
        }
    }
}

/// Any entity whose state is `on` or `off` (SPEC §6: unknown on/off entities can be placed
/// as a generic block). Only domains with `turn_on`/`turn_off` services should be bound.
pub struct OnOff;

impl DeviceKind for OnOff {
    fn id(&self) -> &'static str {
        "onoff"
    }

    /// Read-only domains report `on`/`off` too, but have no `turn_on` service.
    fn matches(&self, domain: &str, state: &EntityState, _: &ObjectKind) -> bool {
        !READ_ONLY_DOMAINS.contains(&domain) && matches!(&*state.state, "on" | "off")
    }

    fn visual(&self, state: &EntityState) -> VisualState {
        onoff_visual(state, ONOFF_ACCENT)
    }

    fn on_tap(&self, replica: &Replica, id: &EntityRef) -> Option<Command> {
        toggle(replica, id)
    }

    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command> {
        super::onoff_card(ui, ctx)
    }
}
