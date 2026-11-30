//! The room climate badge (P4.1.3): the room's eyebrow name with its temperature,
//! humidity, CO₂ and further numeric values on one sub line (P8.2.4), "21,4 °C · 48 %".

use floorlight_core::Replica;
use floorlight_protocol::EntityRef;
use glam::Vec3;

use super::format::{ValueKind, format_value, numeric};
use super::{Importance, OverlayCtx, OverlayWidget};
use crate::app::redraw::Class;

pub const CLIMATE_BADGE_PRIORITY: u8 = 20;
/// From this CO₂ level on the badge is important (shown with "Important" markers).
pub const CO2_IMPORTANT_PPM: f64 = 1_400.0;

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

impl ClimateBadge {
    /// The values joined by " · " into `out` (`value` is scratch space).
    pub fn sub_line(&self, out: &mut String, value: &mut String, replica: &Replica, lang: &str) {
        out.clear();
        for (e, &kind) in self.entities.iter().zip(&self.kinds) {
            match replica.view(e) {
                Some(s) => format_value(value, s, kind, lang),
                None => {
                    value.clear();
                    value.push('–');
                }
            }
            if !out.is_empty() {
                out.push_str(" · ");
            }
            out.push_str(value);
        }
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
        // a value is about 7 chars plus the " · " between them
        let chars = self.entities.len() * 10;
        egui::vec2(
            super::room::label_width(&self.room).max(super::room::sub_width(chars)),
            34.0,
        )
    }
    fn ui(&self, ui: &mut egui::Ui, ctx: &mut OverlayCtx<'_>) {
        let important = self.importance(ctx.replica) == Importance::Important;
        let mut line = String::new();
        let mut value = String::new();
        self.sub_line(&mut line, &mut value, ctx.replica, ctx.i18n.lang());
        let t = crate::ds::tokens(ui.ctx());
        let colour = if important { t.warn } else { t.dim };
        super::room::paint_label(ui, &self.room, Some((&line, colour)));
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
