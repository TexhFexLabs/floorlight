//! Lamp markers (P8.2.4, design spec §5.2): a dot at the lamp with a dashed drop line to
//! the floor, a halo in the theme's `glow` while it is on (stronger with brightness) and
//! an accent ring on the selected lamp. Painted in egui's background layer under the
//! callouts; they never touch a mesh, so a lamp change costs no scene render.

use floorlight_core::Replica;
use floorlight_house::{House, ObjectId, ObjectKind};
use floorlight_protocol::{AttrValue, EntityRef, attr};
use glam::{Vec2, Vec3};

/// The dot's radius, logical px.
pub const DOT_PX: f32 = 5.5;
/// The halo's radius while the lamp is on.
pub const HALO_PX: f32 = 16.0;
/// The ring width of the selected lamp (in `accent`).
pub const SELECTED_RING_PX: f32 = 2.5;
/// The ring width of every other lamp.
pub const RING_PX: f32 = 1.2;

/// One lamp of the house.
#[derive(Clone, Debug, PartialEq)]
pub struct LampMarker {
    pub floor: usize,
    pub object: ObjectId,
    pub entity: Option<EntityRef>,
    /// World position of the dot (the lamp's top).
    pub top: Vec3,
    /// Where the drop line meets the floor.
    pub foot: Vec3,
}

/// A marker projected this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShownLamp {
    pub index: usize,
    pub top: Vec2,
    pub foot: Vec2,
    /// Under a higher floor's slab: faded and smaller (ADR 0044).
    pub hidden: bool,
}

/// Every lamp of `house`.
pub fn from_house(house: &House) -> Vec<LampMarker> {
    let mut out = Vec::new();
    for (fi, f) in house.floors.iter().enumerate() {
        for o in &f.objects {
            if !matches!(o.kind, ObjectKind::Lamp(_)) {
                continue;
            }
            let base = f.elevation + o.pos.2;
            out.push(LampMarker {
                floor: fi,
                object: o.id.clone(),
                entity: o.entity.as_ref().map(|e| e.to_ref()),
                top: Vec3::new(o.pos.0, o.pos.1, base + o.size.2),
                foot: Vec3::new(o.pos.0, o.pos.1, f.elevation),
            });
        }
    }
    out
}

/// `Some(brightness 0..=1)` while the lamp's entity is on, else `None`.
pub fn lit(replica: &Replica, lamp: &LampMarker) -> Option<f32> {
    let s = replica.view(lamp.entity.as_ref()?)?;
    if &*s.state != "on" {
        return None;
    }
    Some(match attr(&s.attributes, "brightness") {
        Some(AttrValue::Num(b)) if b.is_finite() => (*b / 255.0).clamp(0.0, 1.0) as f32,
        _ => 1.0,
    })
}

/// Paints the shown lamps into `painter`. `selected` is the object of the open panel.
pub fn paint(
    painter: &egui::Painter,
    lamps: &[LampMarker],
    shown: &[ShownLamp],
    replica: &Replica,
    selected: Option<&ObjectId>,
    pointer: Option<egui::Pos2>,
    t: &crate::ds::Tokens,
) {
    for s in shown {
        let lamp = &lamps[s.index];
        let top = egui::pos2(s.top.x, s.top.y);
        let foot = egui::pos2(s.foot.x, s.foot.y);
        let is_selected = selected == Some(&lamp.object);
        let hovered = pointer.is_some_and(|p| p.distance(top) <= HALO_PX);
        let (a, k) = super::emphasis(s.hidden, hovered, is_selected);
        let drop = egui::Stroke::new(1.0, t.dim.gamma_multiply(0.35 * a));
        if top.distance(foot) > DOT_PX {
            painter.extend(egui::Shape::dashed_line(&[foot, top], drop, 2.0, 3.0));
        }
        let on = lit(replica, lamp);
        if let Some(b) = on {
            painter.circle_filled(
                top,
                HALO_PX * k,
                t.glow.gamma_multiply((0.22 + b / 4.0) * a),
            );
        }
        let fill = if on.is_some() { t.glow } else { t.panel };
        let ring = if is_selected {
            egui::Stroke::new(SELECTED_RING_PX, t.accent)
        } else {
            egui::Stroke::new(RING_PX, t.dim.gamma_multiply(a))
        };
        painter.circle(top, DOT_PX * k, fill.gamma_multiply(a), ring);
    }
}
