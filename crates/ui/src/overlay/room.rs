//! The room name label (P4.1.3): shown once the camera is closer than the device's
//! room label distance.

use floorlight_core::Replica;
use floorlight_protocol::EntityRef;
use glam::Vec3;

use super::{Importance, OverlayCtx, OverlayWidget};

/// Lower than every other overlay: it gives way.
pub const ROOM_LABEL_PRIORITY: u8 = 10;

pub struct RoomLabel {
    pub anchor: Vec3,
    pub floor: usize,
    pub name: String,
}

impl OverlayWidget for RoomLabel {
    fn anchor(&self) -> Vec3 {
        self.anchor
    }
    fn priority(&self) -> u8 {
        ROOM_LABEL_PRIORITY
    }
    fn importance(&self, _: &Replica) -> Importance {
        Importance::Normal
    }
    fn size_hint(&self) -> egui::Vec2 {
        egui::vec2(label_width(&self.name), 24.0)
    }
    fn ui(&self, ui: &mut egui::Ui, _: &mut OverlayCtx<'_>) {
        egui::Frame::popup(ui.style())
            .inner_margin(egui::Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.label(egui::RichText::new(&self.name).strong());
            });
    }
    fn floor(&self) -> usize {
        self.floor
    }
    fn entities(&self) -> &[EntityRef] {
        &[]
    }
    fn needs_zoom(&self) -> bool {
        true
    }
}

/// An estimate of a label's width in logical px (the layout needs it before painting).
pub fn label_width(text: &str) -> f32 {
    (text.chars().count() as f32 * 7.5 + 18.0).clamp(40.0, 240.0)
}
