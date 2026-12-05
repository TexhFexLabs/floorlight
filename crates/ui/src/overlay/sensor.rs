//! The sensor value badge (phase 6 plan, Task 5.F.2): a callout (P8.2.4) with the
//! sensor's name and its value, the disc in the status colour; a tap opens its detail
//! panel.

use floorlight_core::Replica;
use floorlight_house::ObjectId;
use floorlight_protocol::EntityRef;
use glam::Vec3;

use super::format::{Status, format_value, kind_of, numeric, status};
use super::{Importance, OverlayCtx, OverlayWidget};
use crate::app::redraw::Class;

/// Above climate badges (20), below media cards.
pub const SENSOR_BADGE_PRIORITY: u8 = 25;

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

/// A callout's disc colour and border for a status: neutral `text` when normal.
pub fn status_tone(t: &crate::ds::Tokens, s: Status) -> (egui::Color32, Option<egui::Color32>) {
    match s {
        Status::Normal => (t.text, None),
        Status::Warn => (t.warn, Some(super::callout::status_border(t.warn))),
        Status::Alert => (t.alert, Some(super::callout::status_border(t.alert))),
        Status::Unknown => (t.dim, None),
    }
}

/// The icon of a value kind.
pub fn kind_icon(kind: super::format::ValueKind) -> crate::ds::icon::Icon {
    use super::format::ValueKind;
    use crate::ds::icon::Icon;
    match kind {
        ValueKind::Temperature => Icon::Thermometer,
        ValueKind::Humidity => Icon::Droplets,
        _ => Icon::Activity,
    }
}

impl OverlayWidget for SensorBadge {
    fn object(&self) -> Option<&ObjectId> {
        Some(&self.object)
    }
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
        super::callout::size(1)
    }
    fn callout(&self) -> bool {
        true
    }
    fn ui(&self, ui: &mut egui::Ui, ctx: &mut OverlayCtx<'_>) {
        let id = &self.entity[0];
        let state = ctx.replica.view(id);
        let mut text = String::new();
        let kind = state.map(kind_of);
        match state {
            Some(s) => format_value(&mut text, s, kind_of(s), ctx.i18n.lang()),
            None => text.push('–'),
        }
        let name = state.map_or(id.id.as_str(), |s| crate::panel::display_name(id, s));
        let t = crate::ds::tokens(ui.ctx());
        let status = match self.status(ctx.replica) {
            Status::Warn | Status::Alert if !ctx.status_tint => Status::Normal,
            s => s,
        };
        let (tone, border) = status_tone(&t, status);
        let r = super::callout::show(
            ui,
            ("sensor-badge", ctx.id.0),
            ctx.anchor,
            ctx.mirrored,
            &super::callout::Callout {
                icon: kind.map_or(crate::ds::icon::Icon::Activity, kind_icon),
                tone,
                border,
                name,
                lines: &[text.as_str()],
            },
        );
        if r.body.clicked() || r.disc.clicked() {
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
