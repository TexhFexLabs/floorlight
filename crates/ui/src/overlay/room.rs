//! The room name label (P4.1.3): shown once the camera is closer than the device's
//! room label distance. Eyebrow caps with a soft halo, no frame (P8.2.4).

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
        egui::vec2(label_width(&self.name), 18.0)
    }
    fn ui(&self, ui: &mut egui::Ui, _: &mut OverlayCtx<'_>) {
        paint_label(ui, &self.name, None);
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

/// An estimate of an eyebrow label's width in logical px (the layout needs it before
/// painting): caps at the eyebrow size with +0.16 em tracking.
pub fn label_width(text: &str) -> f32 {
    (text.chars().count() as f32 * 8.6 + 8.0).clamp(40.0, 240.0)
}

/// An estimate of a small sub line's width in logical px.
pub fn sub_width(text_chars: usize) -> f32 {
    (text_chars as f32 * 6.4 + 8.0).clamp(40.0, 260.0)
}

/// Paints the room's eyebrow name and, with `sub`, the value line under it (text and
/// colour), centred in the overlay's rect, each with a halo in `bg` (spec §4.2).
pub fn paint_label(ui: &mut egui::Ui, name: &str, sub: Option<(&str, egui::Color32)>) {
    let t = crate::ds::tokens(ui.ctx());
    let area = ui.max_rect();
    let painter = ui.painter().clone();
    let name_g = painter.layout_job(crate::ds::text::eyebrow(name, &t));
    let sub_g = sub.map(|(s, c)| {
        (
            painter.layout_no_wrap(
                s.to_owned(),
                crate::ds::text::font(crate::ds::text::Weight::Regular, t.size.small),
                c,
            ),
            c,
        )
    });
    let h = name_g.size().y + sub_g.as_ref().map_or(0.0, |(g, _)| g.size().y + 2.0);
    let mut y = area.center().y - h * 0.5;
    let x = |w: f32| area.center().x - w * 0.5;
    super::callout::halo_text(
        &painter,
        egui::pos2(x(name_g.size().x), y),
        &name_g,
        t.bg,
        t.text,
    );
    y += name_g.size().y + 2.0;
    if let Some((g, c)) = sub_g {
        super::callout::halo_text(&painter, egui::pos2(x(g.size().x), y), &g, t.bg, c);
    }
    ui.advance_cursor_after_rect(area);
}
