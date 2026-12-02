//! The room climate tag (P4.1.3; B6 after P8.9.5): the room's tag ([`super::room`]) with
//! its temperature, humidity, CO₂ and further numeric values in mono under the name,
//! "21,4 °C  48 %", standing in the room's back corner.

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
    pub corners: super::room::RoomCorners,
    pub floor: usize,
    pub room: String,
    entities: Vec<EntityRef>,
    kinds: Vec<ValueKind>,
    co2: Option<usize>,
}

impl ClimateBadge {
    /// `None` when the room has no sensor bound.
    pub fn new(
        corners: super::room::RoomCorners,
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
            corners,
            floor,
            room: room.to_owned(),
            entities,
            kinds,
            co2,
        })
    }
}

impl ClimateBadge {
    /// The formatted values into `out` (cleared; the strings are reused).
    pub fn values(&self, out: &mut Vec<String>, replica: &Replica, lang: &str) {
        out.resize_with(self.entities.len(), String::new);
        for ((e, &kind), v) in self.entities.iter().zip(&self.kinds).zip(out.iter_mut()) {
            match replica.view(e) {
                Some(s) => format_value(v, s, kind, lang),
                None => {
                    v.clear();
                    v.push('–');
                }
            }
        }
    }
}

impl OverlayWidget for ClimateBadge {
    fn anchor(&self) -> Vec3 {
        self.corners.centre()
    }
    fn anchor_at(&self, eye: Vec3) -> Vec3 {
        self.corners.back_corner(eye)
    }
    fn wall_line(&self, eye: Vec3) -> Option<(Vec3, Vec3)> {
        self.corners.wall_line(eye)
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
        // a mono value is about 7 chars plus two spaces between them, plus the line
        let chars = self.entities.len() * 9;
        egui::vec2(
            super::room::label_width(&self.room).max(chars as f32 * 7.3 + 8.0) + 10.0,
            34.0,
        )
    }
    fn ui(&self, ui: &mut egui::Ui, ctx: &mut OverlayCtx<'_>) {
        let important = self.importance(ctx.replica) == Importance::Important;
        let mut values = Vec::new();
        self.values(&mut values, ctx.replica, ctx.i18n.lang());
        let t = crate::ds::tokens(ui.ctx());
        super::room::paint_tag(
            ui,
            &self.room,
            &values,
            important.then_some(t.warn),
            ctx.angle,
        );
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
