//! The detail panel (ADR 0012, P2.1.5): a side panel in landscape, a bottom sheet in
//! portrait, with the controls of the object's device kind.

use floorlight_core::{SLIDER_MIN_INTERVAL_MS, Throttle};
use floorlight_house::ObjectId;
use floorlight_protocol::{AttrValue, Command, EntityRef, EntityState, attr};

use crate::I18n;
use crate::devices::{DeviceKind, PanelCtx};

/// Where the panel sits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelLayout {
    /// Right edge (width ≥ height).
    Side,
    /// Bottom edge (portrait).
    BottomSheet,
}

impl PanelLayout {
    pub fn for_size(w: f32, h: f32) -> Self {
        if w >= h {
            Self::Side
        } else {
            Self::BottomSheet
        }
    }

    /// The panel's width (side) or height (sheet) for a screen of `w × h` logical px.
    pub fn extent(self, w: f32, h: f32) -> f32 {
        match self {
            Self::Side => (w * 0.32).clamp(280.0, 420.0).min(w),
            Self::BottomSheet => (h * 0.45).clamp(240.0, 520.0).min(h),
        }
    }
}

/// Per-panel interaction state the stateless device kinds keep between frames: slider
/// throttles and the value under the finger while dragging.
#[derive(Clone, Debug)]
pub struct PanelMemory {
    pub brightness: Throttle<f64>,
    pub kelvin: Throttle<f64>,
    pub hs: Throttle<[f64; 2]>,
    pub local_brightness: Option<f64>,
    pub local_kelvin: Option<f64>,
    pub local_hs: Option<[f64; 2]>,
    /// Media volume (P4.2.1).
    pub volume: Throttle<f64>,
    pub local_volume: Option<f64>,
    /// Cover position, climate setpoint, fan speed (P7.1.1, P7.1.2).
    pub position: Throttle<f64>,
    pub local_position: Option<f64>,
    pub setpoint: Throttle<f64>,
    pub local_setpoint: Option<f64>,
    pub speed: Throttle<f64>,
    pub local_speed: Option<f64>,
}

impl Default for PanelMemory {
    fn default() -> Self {
        Self {
            brightness: Throttle::new(SLIDER_MIN_INTERVAL_MS),
            kelvin: Throttle::new(SLIDER_MIN_INTERVAL_MS),
            hs: Throttle::new(SLIDER_MIN_INTERVAL_MS),
            local_brightness: None,
            local_kelvin: None,
            local_hs: None,
            volume: Throttle::new(SLIDER_MIN_INTERVAL_MS),
            local_volume: None,
            position: Throttle::new(SLIDER_MIN_INTERVAL_MS),
            local_position: None,
            setpoint: Throttle::new(SLIDER_MIN_INTERVAL_MS),
            local_setpoint: None,
            speed: Throttle::new(SLIDER_MIN_INTERVAL_MS),
            local_speed: None,
        }
    }
}

impl PanelMemory {
    /// Drops every pending value and drag (the connection dropped: no command queue).
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// What the panel shows.
pub struct PanelTarget<'a> {
    pub id: &'a EntityRef,
    pub state: &'a EntityState,
    pub kind: &'a dyn DeviceKind,
    /// The entity's artwork, if any (media players).
    pub artwork: Option<egui::TextureId>,
    /// Every entity (media groups).
    pub replica: Option<&'a floorlight_core::Replica>,
    /// The object's assigned remote, if any.
    pub object_remote: Option<&'a EntityRef>,
}

/// What the panel produced in one frame.
#[derive(Debug)]
pub struct PanelOutput {
    pub commands: Vec<Command>,
    /// The user closed the panel.
    pub close: bool,
    /// Where the panel was drawn (logical px).
    pub rect: egui::Rect,
}

/// An open detail panel.
#[derive(Debug)]
pub struct DetailPanel {
    pub object: ObjectId,
    pub memory: PanelMemory,
    /// The bound entity's id while HA does not know it (the panel names it, P5.F.5).
    pub missing: Option<String>,
}

/// The entity's display name: `friendly_name`, else the entity id.
pub fn display_name<'a>(id: &'a EntityRef, state: &'a EntityState) -> &'a str {
    match attr(&state.attributes, "friendly_name") {
        Some(AttrValue::Str(s)) => s,
        _ => id.id.as_str(),
    }
}

impl DetailPanel {
    pub fn new(object: ObjectId) -> Self {
        Self {
            object,
            memory: PanelMemory::default(),
            missing: None,
        }
    }

    /// Draws the panel. `target` is `None` when the entity is gone; `enabled` is `false`
    /// while disconnected (controls stay visible but disabled).
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        layout: PanelLayout,
        target: Option<PanelTarget<'_>>,
        i18n: &I18n,
        now_ms: u64,
        enabled: bool,
    ) -> PanelOutput {
        if !enabled {
            // disconnected: no command queue (SPEC §9), so a pending slider value is dropped
            self.memory.reset();
        }
        let screen = ui.max_rect();
        let extent = layout.extent(screen.width(), screen.height());
        let panel = match layout {
            PanelLayout::Side => egui::Panel::right("detail-panel"),
            PanelLayout::BottomSheet => egui::Panel::bottom("detail-panel"),
        }
        .resizable(false)
        .exact_size(extent);
        let mut out = PanelOutput {
            commands: Vec::new(),
            close: false,
            rect: egui::Rect::NOTHING,
        };
        let memory = &mut self.memory;
        let response = panel.show(ui, |ui| {
            ui.horizontal(|ui| {
                let title = target
                    .as_ref()
                    .map(|t| display_name(t.id, t.state))
                    .or(self.missing.as_deref())
                    .unwrap_or("");
                ui.heading(title);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let close = crate::ds::icon::button(
                        ui,
                        crate::ds::icon::Icon::X,
                        egui::vec2(40.0, 40.0),
                    )
                    .on_hover_text(i18n.t("panel-close"));
                    out.close |= close.clicked();
                });
            });
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| match &target {
                Some(t) => {
                    let mut ctx = PanelCtx {
                        id: t.id,
                        state: t.state,
                        i18n,
                        now_ms,
                        enabled,
                        memory,
                        artwork: t.artwork,
                        replica: t.replica,
                        object_remote: t.object_remote,
                    };
                    out.commands = t.kind.panel(ui, &mut ctx);
                }
                None => match &self.missing {
                    Some(e) => {
                        let mut args = crate::FluentArgs::new();
                        args.set("entity", e.as_str());
                        ui.label(i18n.t_args("panel-entity-missing", Some(&args)));
                    }
                    None => {
                        ui.label(i18n.t("panel-gone"));
                    }
                },
            });
        });
        out.rect = response.response.rect;
        if !enabled {
            // nothing goes out while disconnected, not even a final slider value
            out.commands.clear();
        }
        out
    }
}
