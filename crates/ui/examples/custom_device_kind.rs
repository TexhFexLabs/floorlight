//! A device kind of your own (docs/dev/extending.md): a "scene" button that runs a script.
//! Build: `cargo build -p floorlight-ui --example custom_device_kind`.

use floorlight_core::{Replica, VisualState};
use floorlight_house::ObjectKind;
use floorlight_protocol::{Command, EntityRef, EntityState};
use floorlight_ui::{DeviceKind, DeviceRegistry, PanelCtx};

/// Runs `script.*` entities with a tap.
struct ScriptButton;

impl DeviceKind for ScriptButton {
    fn id(&self) -> &'static str {
        "script-button"
    }

    fn matches(&self, domain: &str, _state: &EntityState, _object: &ObjectKind) -> bool {
        domain == "script"
    }

    fn visual(&self, state: &EntityState) -> VisualState {
        // lit while the script runs
        let on = &*state.state == "on";
        VisualState {
            emissive: if on { [0.2, 0.6, 1.0, 1.0] } else { [0.0; 4] },
            ..VisualState::default()
        }
    }

    fn on_tap(&self, _replica: &Replica, id: &EntityRef) -> Option<Command> {
        Some(Command::CallService {
            domain: "script".into(),
            service: "turn_on".into(),
            target: id.clone(),
            data: Vec::new(),
            // no optimistic state: the script reports `on` itself
            optimistic: None,
        })
    }

    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command> {
        ui.label(&*ctx.state.state);
        Vec::new()
    }
}

fn main() {
    let mut registry = DeviceRegistry::builtin();
    // registered kinds are tried in order, before the display-only fallback
    registry.register(Box::new(ScriptButton));
    assert!(registry.by_id("script-button").is_some());
    println!("script-button registered");
}
