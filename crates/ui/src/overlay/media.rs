//! The media callout (P4.2.1, restyled in P8.2.4): the player's name and "Playing ·
//! title" (or its group) on a pill; the disc is the play/pause button, a tap on the body
//! opens the floating info card, whose "Details" opens the player's panel (P8.4.4).

use floorlight_core::Replica;
use floorlight_house::{ObjectId, OverlayVisibility};
use floorlight_protocol::EntityRef;
use glam::Vec3;

use super::{Importance, OverlayCtx, OverlayWidget};
use crate::devices::media::{is_playing, media_controls, play_pause, play_pause_icon, text};

pub const MEDIA_CARD_PRIORITY: u8 = 50;

/// The sub line: the state word, then the group or the title.
pub fn media_sub(
    out: &mut String,
    replica: &Replica,
    id: &EntityRef,
    state: &floorlight_protocol::EntityState,
    i18n: &crate::I18n,
) {
    use std::fmt::Write;
    out.clear();
    let key = match &*state.state {
        "playing" => "overlay-media-playing",
        "paused" => "overlay-media-paused",
        "off" | "unavailable" | "unknown" => "overlay-media-off",
        _ => "overlay-media-idle",
    };
    out.push_str(&i18n.t(key));
    if let Some(g) = crate::devices::media::grouped(replica, id) {
        let _ = write!(out, " · {} {}", i18n.t("panel-group"), g.count);
    } else if let Some(title) = text(state, "media_title") {
        let _ = write!(out, " · {title}");
    }
}

pub struct MediaCard {
    pub anchor: Vec3,
    pub floor: usize,
    pub object: ObjectId,
    pub visibility: OverlayVisibility,
    entities: [EntityRef; 1],
}

impl MediaCard {
    pub fn new(
        anchor: Vec3,
        floor: usize,
        object: ObjectId,
        entity: EntityRef,
        visibility: OverlayVisibility,
    ) -> Self {
        Self {
            anchor,
            floor,
            object,
            visibility,
            entities: [entity],
        }
    }
}

impl OverlayWidget for MediaCard {
    fn object(&self) -> Option<&ObjectId> {
        Some(&self.object)
    }
    fn anchor(&self) -> Vec3 {
        self.anchor
    }
    fn priority(&self) -> u8 {
        MEDIA_CARD_PRIORITY
    }
    fn importance(&self, replica: &Replica) -> Importance {
        if replica.view(&self.entities[0]).is_some_and(is_playing) {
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
        let id = &self.entities[0];
        let Some(state) = ctx.replica.view(id) else {
            return;
        };
        let c = media_controls(state);
        let mut sub = String::new();
        media_sub(&mut sub, ctx.replica, id, state, ctx.i18n);
        let t = crate::ds::tokens(ui.ctx());
        let r = super::callout::show(
            ui,
            ("media-card", ctx.id.0),
            ctx.anchor,
            ctx.mirrored,
            &super::callout::Callout {
                icon: play_pause_icon(state),
                tone: t.text,
                border: None,
                name: crate::panel::display_name(id, state),
                lines: &[sub.as_str()],
            },
        );
        if r.disc.clicked() && ctx.enabled && (c.play || c.pause) {
            ctx.commands.push(play_pause(id, state));
        } else if r.body.clicked() || r.disc.clicked() {
            // the floating info card; its "Details" opens the panel (P8.4.4)
            *ctx.open_card = Some(crate::info_card::InfoTarget::Media(self.object.clone()));
        }
    }
    fn floor(&self) -> usize {
        self.floor
    }
    fn entities(&self) -> &[EntityRef] {
        &self.entities
    }
    fn visibility(&self) -> OverlayVisibility {
        self.visibility
    }
    fn active(&self, replica: &Replica) -> bool {
        replica
            .view(&self.entities[0])
            .is_some_and(|s| matches!(&*s.state, "playing" | "paused"))
    }
}
