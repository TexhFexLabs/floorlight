//! Device kinds: how an entity looks, what a tap does, and its detail panel
//! (SPEC §6, §8.7, ADR 0011, ADR 0012). Compile-time extension point: built-ins use the
//! same trait as any future kind.

use floorlight_core::{Replica, VisualState};
use floorlight_house::ObjectKind;
use floorlight_protocol::{Command, EntityRef, EntityState};

use crate::I18n;

mod climate;
mod contact;
mod cover;
mod fan;
mod generic;
mod light;
mod lock;
pub mod media;
mod switch;
mod trigger;

pub use climate::{Climate, climate_mode_command, climate_temperature_command};
pub use contact::{Contact, OPENING_CLASSES};
pub use cover::{Cover, cover_command, cover_position_command};
pub use fan::{Fan, fan_percentage_command};
pub use generic::{Generic, OnOff};
pub use light::{Light, LightChange, LightControls, light_command, light_controls};
pub use lock::{Lock, lock_command};
pub use switch::Switch;
pub use trigger::{TRIGGER_DOMAINS, Trigger, trigger_command};

/// What a detail panel gets to draw.
pub struct PanelCtx<'a> {
    pub id: &'a EntityRef,
    pub state: &'a EntityState,
    pub i18n: &'a I18n,
    pub now_ms: u64,
    /// `false` while disconnected: controls are shown but disabled.
    pub enabled: bool,
    /// Slider throttles and drag state that survive between frames.
    pub memory: &'a mut crate::panel::PanelMemory,
    /// The entity's artwork, once the core host sent it (media players, P4.2.1).
    pub artwork: Option<egui::TextureId>,
    /// Every entity, for panels that list other players (Sonos groups, P4.2.2).
    pub replica: Option<&'a Replica>,
    /// The remote assigned to the object in the house file (P4.2.3).
    pub object_remote: Option<&'a EntityRef>,
}

/// One kind of device.
pub trait DeviceKind: Send + Sync {
    /// Stable id, also used as the explicit choice in the house file (`device: Some("…")`).
    fn id(&self) -> &'static str;
    /// Whether this kind can show `domain` entities (in `state`) on an `object`.
    fn matches(&self, domain: &str, state: &EntityState, object: &ObjectKind) -> bool;
    /// The look for `state`.
    fn visual(&self, state: &EntityState) -> VisualState;
    /// The command a tap sends, relative to the replica's current view.
    fn on_tap(&self, replica: &Replica, id: &EntityRef) -> Option<Command>;
    /// A tap asks for confirmation first (used by locks and covers, phase 7+).
    fn requires_confirmation(&self, _state: &EntityState) -> bool {
        false
    }
    /// The Fluent key naming what a tap does now (`"lock-unlock"`), for the confirmation
    /// prompt.
    fn tap_label(&self, _state: &EntityState) -> Option<&'static str> {
        None
    }
    /// A tap opens the detail panel instead of acting (thermostats; P7.1.2).
    fn tap_opens_panel(&self) -> bool {
        false
    }
    /// The detail panel; returns the commands its controls produced.
    fn panel(&self, ui: &mut egui::Ui, ctx: &mut PanelCtx<'_>) -> Vec<Command>;
}

/// The known device kinds, in resolution order.
pub struct DeviceRegistry {
    kinds: Vec<Box<dyn DeviceKind>>,
    fallback: Generic,
}

impl DeviceRegistry {
    /// An empty registry; everything resolves to the display-only generic kind.
    pub fn empty() -> Self {
        Self {
            kinds: Vec::new(),
            fallback: Generic,
        }
    }

    /// The built-in kinds: `light`, `switch`, `contact`, `media`, `cover`, …, `onoff`, then `generic` as the
    /// fallback. `contact` comes before `onoff` because contacts report `on`/`off` too.
    pub fn builtin() -> Self {
        let mut reg = Self::empty();
        reg.register(Box::new(Light));
        reg.register(Box::new(Switch));
        reg.register(Box::new(Contact));
        reg.register(Box::new(media::Media));
        reg.register(Box::new(Cover));
        reg.register(Box::new(Climate));
        reg.register(Box::new(Fan));
        reg.register(Box::new(Lock));
        reg.register(Box::new(Trigger));
        reg.register(Box::new(OnOff));
        reg
    }

    /// Adds a kind after the existing ones.
    pub fn register(&mut self, kind: Box<dyn DeviceKind>) {
        self.kinds.push(kind);
    }

    pub fn by_id(&self, id: &str) -> Option<&dyn DeviceKind> {
        if id == self.fallback.id() {
            return Some(&self.fallback);
        }
        self.kinds.iter().find(|k| k.id() == id).map(|k| &**k)
    }

    /// The explicit kind if it exists, otherwise the first kind that matches, otherwise the
    /// display-only generic kind. Never logs and never allocates (called per frame).
    pub fn resolve(
        &self,
        explicit: Option<&str>,
        domain: &str,
        state: &EntityState,
        object: &ObjectKind,
    ) -> &dyn DeviceKind {
        if let Some(k) = explicit.and_then(|id| self.by_id(id)) {
            return k;
        }
        self.kinds
            .iter()
            .find(|k| k.matches(domain, state, object))
            .map_or(&self.fallback as &dyn DeviceKind, |k| &**k)
    }
}

impl Default for DeviceRegistry {
    fn default() -> Self {
        Self::builtin()
    }
}

/// The state line every panel starts with.
pub(crate) fn state_line(ui: &mut egui::Ui, ctx: &PanelCtx<'_>) {
    ui.label(format!(
        "{}: {}",
        ctx.i18n.t("panel-state"),
        ctx.state.state
    ));
}
