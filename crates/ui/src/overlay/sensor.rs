//! The sensor value badge (phase 6 plan, Task 5.F.2): one line with the value, its unit
//! and a status dot above a bound sensor object; a tap opens its detail panel.

use floorlight_core::Replica;
use floorlight_house::ObjectId;
use floorlight_protocol::EntityRef;
use glam::Vec3;

use super::format::{Status, format_value, kind_of, numeric, status};
use super::{Importance, OverlayCtx, OverlayWidget};
use crate::app::redraw::Class;

/// Above climate badges (20), below media cards.
pub const SENSOR_BADGE_PRIORITY: u8 = 25;

const BADGE_SIZE: egui::Vec2 = egui::vec2(96.0, 26.0);
const DOT_PX: f32 = 6.0;

pub struct SensorBadge {
    pub anchor: Vec3,
    pub floor: usize,
    pub object: ObjectId,
    entity: [EntityRef; 1],
}

impl SensorBadge {
    pub fn new(anchor: Vec3, floor: usize, object: ObjectId, entity: EntityRef) -> Self {
        Self {
            anchor,
            floor,
            object,
            entity: [entity],
        }
    }

    fn status(&self, replica: &Replica) -> Status {
        replica
            .view(&self.entity[0])
            .map_or(Status::Unknown, |s| status(kind_of(s), numeric(s)))
    }
}

/// The colour of a status dot.
pub fn status_color(visuals: &egui::Visuals, s: Status) -> egui::Color32 {
    match s {
        Status::Normal => visuals.selection.bg_fill,
        Status::Warn => visuals.warn_fg_color,
        Status::Alert => visuals.error_fg_color,
        Status::Unknown => visuals.weak_text_color(),
    }
}

impl OverlayWidget for SensorBadge {
    fn anchor(&self) -> Vec3 {
        self.anchor
    }
    fn priority(&self) -> u8 {
        SENSOR_BADGE_PRIORITY
    }
    fn importance(&self, replica: &Replica) -> Importance {
        if self.status(replica) == Status::Alert {
            Importance::Important
        } else {
            Importance::Normal
        }
    }
    fn size_hint(&self) -> egui::Vec2 {
        BADGE_SIZE
    }
    fn ui(&self, ui: &mut egui::Ui, ctx: &mut OverlayCtx<'_>) {
        let state = ctx.replica.view(&self.entity[0]);
        let mut text = String::new();
        match state {
            Some(s) => format_value(&mut text, s, kind_of(s), ctx.i18n.lang()),
            None => text.push('–'),
        }
        let dot = status_color(ui.visuals(), self.status(ctx.replica));
        let frame = egui::Frame::popup(ui.style())
            .inner_margin(egui::Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) =
                        ui.allocate_exact_size(egui::vec2(DOT_PX, DOT_PX), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), DOT_PX * 0.5, dot);
                    ui.label(egui::RichText::new(text.as_str()).strong());
                });
            });
        let body = ui.interact(
            frame.response.rect,
            egui::Id::unique(("sensor-badge", ctx.id.0)),
            egui::Sense::click(),
        );
        if body.clicked() {
            *ctx.open_panel = Some(self.object.clone());
        }
    }
    fn floor(&self) -> usize {
        self.floor
    }
    fn entities(&self) -> &[EntityRef] {
        &self.entity
    }
    fn class(&self) -> Class {
        Class::Numeric
    }
}
