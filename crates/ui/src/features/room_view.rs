//! The room sheet's content (1.3): "All off" / "All on", one brightness, scenes, then the
//! groups with a switch per switchable row. Drawn inside the detail panel's frame
//! (`DetailPanel::show_custom`); the design-system v2 page may restyle it.

use floorlight_core::{Replica, Throttle};
use floorlight_protocol::Command;

use crate::I18n;
use crate::ds::text;
use crate::ds::widgets::{Button, ButtonKind, ButtonSize, Slider, Switch};
use crate::features::room::{GroupKind, RoomVm};

/// An open room sheet: which room, the panel frame it is drawn in and its slider state.
#[derive(Debug)]
pub struct RoomSheet {
    pub floor: usize,
    pub room: floorlight_house::RoomId,
    pub panel: crate::DetailPanel,
    pub memory: RoomSheetMemory,
}

impl RoomSheet {
    pub fn new(floor: usize, room: floorlight_house::RoomId) -> Self {
        let frame_id = floorlight_house::ObjectId(format!("room:{room}").into());
        Self {
            floor,
            room,
            panel: crate::DetailPanel::new(frame_id),
            memory: RoomSheetMemory::default(),
        }
    }
}

/// What survives between frames: the brightness slider's value while dragging and its
/// throttle (≤ 5 calls per second, the last value on release).
#[derive(Debug)]
pub struct RoomSheetMemory {
    drag: Option<f32>,
    throttle: Throttle<f32>,
}

/// A room's brightness goes to several lights at once: at most 5 batches per second.
pub const ROOM_SLIDER_INTERVAL_MS: u64 = 200;

impl Default for RoomSheetMemory {
    fn default() -> Self {
        Self {
            drag: None,
            throttle: Throttle::new(ROOM_SLIDER_INTERVAL_MS),
        }
    }
}

/// Draws the sheet's controls and returns the commands they produced. `enabled` is
/// `false` while disconnected or for a viewer: the controls show, nothing goes out.
pub fn room_controls(
    ui: &mut egui::Ui,
    vm: &RoomVm,
    replica: &Replica,
    memory: &mut RoomSheetMemory,
    i18n: &I18n,
    now_ms: u64,
    enabled: bool,
) -> Vec<Command> {
    let t = crate::ds::tokens(ui.ctx());
    let mut out = Vec::new();
    if let Some(w) = vm.power_w {
        let mut args = crate::FluentArgs::new();
        args.set("power", super::energy::power_text(w, i18n.lang()));
        ui.label(text::small(i18n.t_args("room-power-now", Some(&args)), &t).color(t.dim));
        ui.add_space(t.space[1]);
    }
    ui.add_enabled_ui(enabled, |ui| {
        if !vm.switchable.is_empty() {
            ui.horizontal(|ui| {
                let off = Button::new(&i18n.t("room-all-off"))
                    .kind(if vm.any_on {
                        ButtonKind::Primary
                    } else {
                        ButtonKind::Secondary
                    })
                    .size(ButtonSize::M)
                    .show(ui);
                if off.clicked() {
                    out.extend(vm.power(replica, false));
                }
                if Button::new(&i18n.t("room-all-on"))
                    .size(ButtonSize::M)
                    .show(ui)
                    .clicked()
                {
                    out.extend(vm.power(replica, true));
                }
            });
            ui.add_space(t.space[2]);
        }
        if !vm.dimmable.is_empty() {
            ui.label(text::small(i18n.t("room-brightness"), &t).color(t.dim));
            let mut v = memory.drag.unwrap_or(vm.brightness_pct.unwrap_or(0.0));
            let r = Slider::new(&mut v, 1.0..=100.0)
                .suffix(" %")
                .decimals(0)
                .show(ui);
            if r.changed() {
                memory.drag = Some(v);
                if let Some(v) = memory.throttle.offer(v, now_ms) {
                    out.extend(vm.brightness(replica, v));
                }
            } else if let Some(v) = memory.throttle.flush_due(now_ms) {
                out.extend(vm.brightness(replica, v));
            }
            if r.drag_stopped() || (r.changed() && !r.dragged()) {
                // the last value always goes out
                if let Some(v) = memory.throttle.finish() {
                    out.extend(vm.brightness(replica, v));
                }
                memory.drag = None;
            }
            ui.add_space(t.space[2]);
        }
        if !vm.covers.is_empty() {
            ui.horizontal(|ui| {
                if Button::new(&i18n.t("room-covers-open")).show(ui).clicked() {
                    out.extend(vm.covers(replica, true));
                }
                if Button::new(&i18n.t("room-covers-close")).show(ui).clicked() {
                    out.extend(vm.covers(replica, false));
                }
            });
            ui.add_space(t.space[2]);
        }
        if vm.vacuum.is_some()
            && Button::new(&i18n.t("vacuum-clean-room"))
                .size(ButtonSize::M)
                .show(ui)
                .clicked()
            && let Some(c) = vm.clean()
        {
            out.push(c);
            ui.add_space(t.space[2]);
        }
        if !vm.scenes.is_empty() {
            ui.label(text::small(i18n.t("room-scenes"), &t).color(t.dim));
            ui.horizontal_wrapped(|ui| {
                for s in &vm.scenes {
                    if Button::new(&s.name)
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::S)
                        .show(ui)
                        .clicked()
                        && let Some(cmd) = crate::devices::trigger_command(&s.entity)
                    {
                        out.push(cmd);
                    }
                }
            });
            ui.add_space(t.space[2]);
        }
        for g in &vm.groups {
            ui.label(text::small(i18n.t(g.kind.key()), &t).color(t.dim));
            for e in &g.entries {
                ui.horizontal(|ui| {
                    ui.label(text::body(&e.name, &t));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let toggles = matches!(g.kind, GroupKind::Lights | GroupKind::Switches)
                            && matches!(e.state.as_str(), "on" | "off");
                        if toggles {
                            let mut on = e.active;
                            if Switch::new(&mut on).show(ui).changed()
                                && let Some(cmd) = floorlight_core::toggle(replica, &e.entity)
                            {
                                out.push(cmd);
                            }
                        } else {
                            let s = replica
                                .view(&e.entity)
                                .map(|s| crate::overlay::format::state_text(s, i18n))
                                .unwrap_or_default();
                            ui.label(text::mono(s, &t).color(t.dim));
                        }
                    });
                });
            }
            ui.add_space(t.space[1]);
        }
    });
    if !enabled {
        out.clear();
    }
    out
}
