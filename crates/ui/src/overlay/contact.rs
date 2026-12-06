//! The door and window callout (P8.4.4, the mockup's "Haustür · Offen seit 4 Min."): shown
//! while the opening's contact reports open, above the opening's top edge; a click opens
//! the floating info card.

use floorlight_core::Replica;
use floorlight_protocol::EntityRef;
use glam::Vec3;

use super::{Importance, OverlayCtx, OverlayWidget};

/// Above a server (60): an open door matters more.
pub const CONTACT_PRIORITY: u8 = 70;

pub struct ContactCallout {
    anchor: Vec3,
    floor: usize,
    door: bool,
    entities: [EntityRef; 1],
}

impl ContactCallout {
    pub fn new(anchor: Vec3, floor: usize, door: bool, entity: EntityRef) -> Self {
        Self {
            anchor,
            floor,
            door,
            entities: [entity],
        }
    }
}

/// Whether a contact reports open.
pub fn is_open(replica: &Replica, e: &EntityRef) -> bool {
    replica.view(e).is_some_and(|s| &*s.state == "on")
}

/// "Open for 4 min" (or "Open" when the change time is unknown).
pub fn open_for(i18n: &crate::I18n, last_changed_s: f64, unix_ms: u64) -> String {
    if !last_changed_s.is_finite() || last_changed_s <= 0.0 {
        return i18n.t("panel-state-open").into_owned();
    }
    let mins = ((unix_ms as f64 / 1000.0 - last_changed_s) / 60.0)
        .max(0.0)
        .floor() as i64;
    let mut args = crate::FluentArgs::new();
    args.set("n", mins);
    i18n.t_args("overlay-open-for", Some(&args)).into_owned()
}

impl OverlayWidget for ContactCallout {
    fn anchor(&self) -> Vec3 {
        self.anchor
    }
    fn priority(&self) -> u8 {
        CONTACT_PRIORITY
    }
    fn importance(&self, replica: &Replica) -> Importance {
        if is_open(replica, &self.entities[0]) {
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
    fn has_content(&self, replica: &Replica) -> bool {
        is_open(replica, &self.entities[0])
    }
    fn ui(&self, ui: &mut egui::Ui, ctx: &mut OverlayCtx<'_>) {
        let id = &self.entities[0];
        let Some(state) = ctx.replica.view(id) else {
            return;
        };
        let t = crate::ds::tokens(ui.ctx());
        let tone = if !ctx.status_tint {
            t.text
        } else if self.door {
            t.alert
        } else {
            t.warn
        };
        let sub = open_for(ctx.i18n, state.last_changed, ctx.unix_ms);
        let r = super::callout::show(
            ui,
            ("contact", ctx.id.0),
            ctx.anchor,
            ctx.mirrored,
            &super::callout::Callout {
                icon: if self.door {
                    crate::ds::icon::Icon::DoorOpen
                } else {
                    crate::ds::icon::Icon::AppWindow
                },
                tone,
                border: ctx.status_tint.then(|| super::callout::status_border(tone)),
                name: crate::panel::display_name(id, state),
                lines: &[sub.as_str()],
            },
        );
        if r.body.union(r.disc).clicked() {
            *ctx.open_card = Some(crate::info_card::InfoTarget::Contact(id.clone()));
        }
    }
    fn floor(&self) -> usize {
        self.floor
    }
    fn entities(&self) -> &[EntityRef] {
        &self.entities
    }
}
