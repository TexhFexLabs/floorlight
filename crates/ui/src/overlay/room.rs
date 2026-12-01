//! The room tag (P4.1.3; owner's choice B6 after P8.9.5): like a tag on an architect's
//! plan, it stands upright in the room's back corner as seen from the camera, with a thin
//! line before the eyebrow name and, for rooms with sensors, the values in mono under it
//! (units faint, no separator dots; [`paint_tag`]). Shown once the camera is closer than the
//! device's room label distance. The room's middle stays free for the heatmap.

use floorlight_core::Replica;
use floorlight_protocol::EntityRef;
use glam::{Vec2, Vec3};

use super::{Importance, OverlayCtx, OverlayWidget};

/// Lower than every other overlay: it gives way.
pub const ROOM_LABEL_PRIORITY: u8 = 10;

/// The tag stands this far above its floor, about the middle of a wall.
pub const TAG_LIFT_M: f32 = 1.1;
/// It sits this far inside the corner (less in small rooms).
pub const TAG_INSET_M: f32 = 0.45;

/// A room's corners at its tag height, for the back corner as seen from the eye.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomCorners {
    pts: Vec<Vec2>,
    centroid: Vec2,
    z: f32,
}

impl RoomCorners {
    /// `None` with fewer than three corners.
    pub fn new(pts: &[Vec2], z: f32) -> Option<Self> {
        (pts.len() >= 3).then(|| Self {
            pts: pts.to_vec(),
            centroid: pts.iter().copied().sum::<Vec2>() / pts.len() as f32,
            z,
        })
    }

    /// The corner farthest from `eye` (in plan), moved toward the room's centre by
    /// [`TAG_INSET_M`] (at most 30 % of the way). Allocation-free.
    pub fn back_corner(&self, eye: Vec3) -> Vec3 {
        let e = eye.truncate();
        let c = self
            .pts
            .iter()
            .copied()
            .max_by(|a, b| a.distance_squared(e).total_cmp(&b.distance_squared(e)))
            .unwrap_or(self.centroid);
        let to_centre = self.centroid - c;
        let d = to_centre.length();
        let p = if d > 1e-4 {
            c + to_centre / d * TAG_INSET_M.min(0.3 * d)
        } else {
            c
        };
        p.extend(self.z)
    }

    /// The tag's resting place before the camera is known: the centroid.
    pub fn centre(&self) -> Vec3 {
        self.centroid.extend(self.z)
    }
}

/// A room without sensors: the tag with the name only.
pub struct RoomLabel {
    pub corners: RoomCorners,
    pub floor: usize,
    pub name: String,
}

impl OverlayWidget for RoomLabel {
    fn anchor(&self) -> Vec3 {
        self.corners.centre()
    }
    fn anchor_at(&self, eye: Vec3) -> Vec3 {
        self.corners.back_corner(eye)
    }
    fn priority(&self) -> u8 {
        ROOM_LABEL_PRIORITY
    }
    fn importance(&self, _: &Replica) -> Importance {
        Importance::Normal
    }
    fn size_hint(&self) -> egui::Vec2 {
        egui::vec2(label_width(&self.name) + 10.0, 18.0)
    }
    fn ui(&self, ui: &mut egui::Ui, _: &mut OverlayCtx<'_>) {
        paint_tag(ui, &self.name, &[], None);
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

/// `"18,7 °C"` → `("18,7", "°C")`: the number and its unit (empty without one).
pub fn split_unit(v: &str) -> (&str, &str) {
    match v.rsplit_once(' ') {
        Some((n, u)) if !n.is_empty() && !u.chars().any(|c| c.is_ascii_digit()) => (n, u),
        _ => (v, ""),
    }
}

/// Paints the room tag left-aligned in the overlay's rect: a thin line, the eyebrow name
/// and, with `values`, one mono line of number + faint unit pairs two spaces apart, each
/// with a halo in `bg`. `warn` colours the numbers (a high CO₂ level).
pub fn paint_tag(ui: &mut egui::Ui, name: &str, values: &[String], warn: Option<egui::Color32>) {
    use crate::ds::text::{Weight, font};
    let t = crate::ds::tokens(ui.ctx());
    let area = ui.max_rect();
    let painter = ui.painter().clone();
    let name_g = painter.layout_job(crate::ds::text::eyebrow(name, &t));
    let values_g = (!values.is_empty()).then(|| {
        let mut job = egui::text::LayoutJob::default();
        let num = egui::TextFormat::simple(font(Weight::Mono, 12.0), warn.unwrap_or(t.text));
        let unit = egui::TextFormat::simple(font(Weight::Mono, 12.0), t.faint);
        for (i, v) in values.iter().enumerate() {
            if i > 0 {
                job.append("  ", 0.0, unit.clone());
            }
            let (n, u) = split_unit(v);
            job.append(n, 0.0, num.clone());
            if !u.is_empty() {
                job.append(" ", 0.0, unit.clone());
                job.append(u, 0.0, unit.clone());
            }
        }
        painter.layout_job(job)
    });
    let h = name_g.size().y + values_g.as_ref().map_or(0.0, |g| g.size().y + 3.0);
    let top = area.center().y - h * 0.5;
    let x = area.min.x + 2.0;
    painter.line_segment(
        [egui::pos2(x, top), egui::pos2(x, top + h)],
        egui::Stroke::new(1.0, t.text.gamma_multiply(0.4)),
    );
    let tx = x + 8.0;
    super::callout::halo_text(&painter, egui::pos2(tx, top), &name_g, t.bg, t.text);
    if let Some(g) = values_g {
        let y = top + name_g.size().y + 3.0;
        super::callout::halo_text_keep(&painter, egui::pos2(tx, y), &g, t.bg);
    }
    ui.advance_cursor_after_rect(area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    fn square() -> RoomCorners {
        RoomCorners::new(
            &[
                Vec2::new(0.0, 0.0),
                Vec2::new(4.0, 0.0),
                Vec2::new(4.0, 4.0),
                Vec2::new(0.0, 4.0),
            ],
            1.0,
        )
        .unwrap()
    }

    /// B6: the tag stands in the corner farthest from the eye, a little inside the room.
    #[test]
    fn tag_sits_in_the_back_corner() {
        let c = square();
        let a = c.back_corner(Vec3::new(-10.0, -10.0, 8.0));
        assert!(a.x > 3.4 && a.x < 4.0 && a.y > 3.4 && a.y < 4.0, "{a:?}");
        assert_eq!(a.z, 1.0);
        let b = c.back_corner(Vec3::new(14.0, 14.0, 8.0));
        assert!(b.x > 0.0 && b.x < 0.6 && b.y > 0.0 && b.y < 0.6, "{b:?}");
        // fewer than three corners: no tag corner
        assert!(RoomCorners::new(&[Vec2::ZERO, Vec2::X], 0.0).is_none());
    }

    #[test]
    fn units_split_off() {
        assert_eq!(split_unit("18,7 °C"), ("18,7", "°C"));
        assert_eq!(split_unit("50 %"), ("50", "%"));
        assert_eq!(split_unit("1 234 ppm"), ("1 234", "ppm"));
        assert_eq!(split_unit("–"), ("–", ""));
    }
}
