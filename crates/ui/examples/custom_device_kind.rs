//! A minimal [`DeviceKind`]: HA `valve` entities glow blue while open, a tap toggles them,
//! and the detail panel has an open/close button. Register it after the built-ins so the
//! registry tries it for every entity. See `docs/dev/extending.md`.

use floorlight_core::{Replica, VisualState, onoff_visual};
use floorlight_house::ObjectKind;
use floorlight_protocol::{Command, EntityRef, EntityState, OptimisticPatch};
use floorlight_ui::{DeviceKind, DeviceRegistry, PanelCtx};

struct Valve;

const VALVE_ACCENT: [f32; 3] = [0.2, 0.5, 1.0];

fn is_open(state: &EntityState) -> bool {
    &*state.state == "open"
}

/// The command that opens or closes `id`; the optimistic patch makes the next frame show
/// the new state before HA confirms it ("next frame" rule, SPEC §7).
fn command(id: &EntityRef, open: bool) -> Command {
    Command::CallService {
        domain: "valve".into(),
        service: if open { "open_valve" } else { "close_valve" }.into(),
        target: id.clone(),
        data: Vec::new(),
        optimistic: Some(OptimisticPatch {
            state: Some(if open { "open" } else { "closed" }.into()),
            set_attrs: Vec::new(),
        }),
    }
}

impl DeviceKind for Valve {
    fn id(&self) -> &'static str {
        "valve"
    }

    fn matches(&self, domain: &str, _: &EntityState, _: &ObjectKind) -> bool {
        domain == "valve"
    }

    fn visual(&self, state: &EntityState) -> VisualState {
        // `onoff_visual` lights on "on"; map "open" onto it.
        let mut on = state.clone();
        on.state = if is_open(state) { "on" } else { "off" }.into();
        onoff_visual(&on, VALVE_ACCENT)
    }

    fn on_tap(&self, replica: &Replica, id: &EntityRef) -> Option<Command> {
        let open = is_open(replica.view(id)?);
        Some(command(id, !open))
    }

    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command> {
        let open = is_open(ctx.state);
        let label = if open { "Close" } else { "Open" };
        if ui
            .add_enabled(ctx.enabled, egui::Button::new(label))
            .clicked()
        {
            return vec![command(ctx.id, !open)];
        }
        Vec::new()
    }
}

fn main() {
    let mut registry = DeviceRegistry::builtin();
    registry.register(Box::new(Valve));
    let state = EntityState {
        state: "open".into(),
        attributes: Vec::new(),
        last_changed: 0.0,
        last_updated: 0.0,
    };
    let kind = registry.resolve(None, "valve", &state, &ObjectKind::Box);
    assert_eq!(kind.id(), "valve");
    println!(
        "valve resolves to `{}`, lit: {}",
        kind.id(),
        kind.visual(&state).emissive[3] > 0.0
    );
}
