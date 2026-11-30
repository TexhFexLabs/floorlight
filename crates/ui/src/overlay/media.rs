//! The media card (P4.2.1): artwork, title and artist with play/pause and the volume on
//! the card; a tap on its body opens the player's panel.

use floorlight_core::Replica;
use floorlight_house::{ObjectId, OverlayVisibility};
use floorlight_protocol::EntityRef;
use glam::Vec3;

use super::{Importance, OverlayCtx, OverlayWidget};
use crate::devices::media::{
    is_playing, media_controls, play_pause, play_pause_icon, text, volume_slider,
};

pub const MEDIA_CARD_PRIORITY: u8 = 50;
pub const MEDIA_CARD_SIZE: egui::Vec2 = egui::vec2(220.0, 72.0);
const ART_PX: f32 = 56.0;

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
        MEDIA_CARD_SIZE
    }
    fn ui(&self, ui: &mut egui::Ui, ctx: &mut OverlayCtx<'_>) {
        let id = &self.entities[0];
        let Some(state) = ctx.replica.view(id) else {
            return;
        };
        let art = ctx.artwork.lookup(ctx.replica, id);
        let c = media_controls(state);
        let (now, enabled) = (ctx.now_ms, ctx.enabled);
        let frame = egui::Frame::popup(ui.style())
            .inner_margin(egui::Margin::same(6))
            .show(ui, |ui| {
                ui.set_width(MEDIA_CARD_SIZE.x - 12.0);
                ui.horizontal(|ui| {
                    match art {
                        Some(t) => {
                            ui.add(egui::Image::new((t, egui::vec2(ART_PX, ART_PX))));
                        }
                        None => {
                            ui.allocate_exact_size(
                                egui::vec2(ART_PX, ART_PX),
                                egui::Sense::hover(),
                            );
                        }
                    }
                    ui.vertical(|ui| {
                        let title = text(state, "media_title").unwrap_or(&state.state);
                        ui.add(egui::Label::new(egui::RichText::new(title).strong()).truncate());
                        if let Some(g) = crate::devices::media::grouped(ctx.replica, id) {
                            ui.horizontal(|ui| {
                                let c = ui.visuals().text_color();
                                crate::ds::icon::inline(ui, crate::ds::icon::Icon::Link, c);
                                ui.label(
                                    egui::RichText::new(format!("{} · {}", g.count, g.leader))
                                        .small(),
                                );
                            });
                        } else if let Some(a) = text(state, "media_artist") {
                            ui.add(egui::Label::new(egui::RichText::new(a).small()).truncate());
                        }
                        ui.add_enabled_ui(enabled, |ui| {
                            ui.horizontal(|ui| {
                                if (c.play || c.pause)
                                    && crate::ds::icon::button(
                                        ui,
                                        play_pause_icon(state),
                                        egui::vec2(32.0, 28.0),
                                    )
                                    .clicked()
                                {
                                    ctx.commands.push(play_pause(id, state));
                                }
                                if c.volume {
                                    ui.spacing_mut().slider_width = 90.0;
                                    let mem = ctx.memory.of(ctx.id);
                                    volume_slider(ui, mem, id, state, now, ctx.commands);
                                }
                            });
                        });
                    });
                });
            });
        // a tap on the body (not on a control) opens the panel
        let body = ui.interact(
            frame.response.rect,
            egui::Id::unique(("media-card", ctx.id.0)),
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
