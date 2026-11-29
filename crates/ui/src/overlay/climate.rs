//! The room climate badge (P4.1.3): temperature, humidity, CO₂ and further numeric
//! values of a room, one per line, under the room's name.

use floorlight_core::Replica;
use floorlight_protocol::EntityRef;
use glam::Vec3;

use super::format::{ValueKind, format_value, numeric};
use super::{Importance, OverlayCtx, OverlayWidget};
use crate::app::redraw::Class;

pub const CLIMATE_BADGE_PRIORITY: u8 = 20;
/// From this CO₂ level on the badge is important (shown with "Important" markers).
pub const CO2_IMPORTANT_PPM: f64 = 1_400.0;

const LINE_PX: f32 = 18.0;

pub struct ClimateBadge {
    pub anchor: Vec3,
    pub floor: usize,
    pub room: String,
    entities: Vec<EntityRef>,
    kinds: Vec<ValueKind>,
    co2: Option<usize>,
}

impl ClimateBadge {
    /// `None` when the room has no sensor bound.
    pub fn new(
        anchor: Vec3,
        floor: usize,
        room: &str,
        climate: &crate::climate::RoomClimateView,
    ) -> Option<Self> {
        let mut entities = Vec::new();
        let mut kinds = Vec::new();
        let mut co2 = None;
        let fixed = [
            (&climate.temperature, ValueKind::Temperature),
            (&climate.humidity, ValueKind::Humidity),
            (&climate.co2, ValueKind::Co2),
        ];
        for (e, kind) in fixed {
            if let Some(e) = e {
                if kind == ValueKind::Co2 {
                    co2 = Some(entities.len());
                }
                entities.push(e.clone());
                kinds.push(kind);
            }
        }
        for e in &climate.values {
            entities.push(e.clone());
            kinds.push(ValueKind::Generic);
        }
        (!entities.is_empty()).then(|| Self {
            anchor,
            floor,
            room: room.to_owned(),
            entities,
            kinds,
            co2,
        })
    }
}

impl OverlayWidget for ClimateBadge {
    fn anchor(&self) -> Vec3 {
        self.anchor
    }
    fn priority(&self) -> u8 {
        CLIMATE_BADGE_PRIORITY
    }
    fn importance(&self, replica: &Replica) -> Importance {
        let high = self
            .co2
            .and_then(|i| replica.view(&self.entities[i]))
            .and_then(numeric)
            .is_some_and(|v| v >= CO2_IMPORTANT_PPM);
        if high {
            Importance::Important
        } else {
            Importance::Normal
        }
    }
    fn size_hint(&self) -> egui::Vec2 {
        // the room name, then one line per value
        egui::vec2(
            super::room::label_width(&self.room).max(110.0),
            LINE_PX * (self.entities.len() + 1) as f32 + 10.0,
        )
    }
    fn ui(&self, ui: &mut egui::Ui, ctx: &mut OverlayCtx<'_>) {
        let important = self.importance(ctx.replica) == Importance::Important;
        let mut text = String::new();
        egui::Frame::popup(ui.style())
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(egui::RichText::new(&self.room).small().strong());
                for (e, &kind) in self.entities.iter().zip(&self.kinds) {
                    match ctx.replica.view(e) {
                        Some(s) => format_value(&mut text, s, kind, ctx.i18n.lang()),
                        None => {
                            text.clear();
                            text.push('–');
                        }
                    }
                    let mut line = egui::RichText::new(text.as_str());
                    if important && kind == ValueKind::Co2 {
                        line = line.color(ui.visuals().warn_fg_color).strong();
                    }
                    ui.label(line);
                }
            });
    }
    fn floor(&self) -> usize {
        self.floor
    }
    fn entities(&self) -> &[EntityRef] {
        &self.entities
    }
    fn class(&self) -> Class {
        Class::Numeric
    }
}
