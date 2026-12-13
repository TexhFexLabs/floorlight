//! Cameras (1.3, ADR 0067/0068): a camera object shows its field of view on the floor
//! (tinted while its motion sensor is on) and its panel shows a snapshot the core host
//! fetched: asked for when the panel opens and every 10 s while it stays open. No live
//! stream, and no request while no camera panel is open (idle = 0 frames).

use floorlight_house::Fov;
use floorlight_protocol::EntityRef;
use glam::Vec2;

/// A snapshot is asked for again after this long while the panel stays open.
pub const REFRESH_MS: u64 = 10_000;
/// Snapshot textures kept on the client.
pub const TEXTURES: usize = 4;
/// Segments of the field-of-view fan.
pub const FAN_SEGMENTS: usize = 16;

/// The field-of-view fan of a camera at `origin` (floor coordinates) facing `yaw_deg`
/// (the object's yaw: its local +y turned counter-clockwise): the origin, then
/// `FAN_SEGMENTS + 1` points on the arc, counter-clockwise.
pub fn fov_fan(origin: Vec2, yaw_deg: f32, fov: Fov) -> Vec<Vec2> {
    let half = fov.h_deg.clamp(1.0, 359.0).to_radians() / 2.0;
    let ahead = Vec2::from_angle(yaw_deg.to_radians()).rotate(Vec2::Y);
    let mut out = Vec::with_capacity(FAN_SEGMENTS + 2);
    out.push(origin);
    for i in 0..=FAN_SEGMENTS {
        let a = -half + 2.0 * half * i as f32 / FAN_SEGMENTS as f32;
        out.push(origin + Vec2::from_angle(a).rotate(ahead) * fov.range_m.max(0.1));
    }
    out
}

/// When to ask the core host for which camera's picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SnapshotSchedule {
    open: Option<EntityRef>,
    next_ms: u64,
}

impl SnapshotSchedule {
    /// The camera whose panel is open now (`None`: none). Returns the camera to ask for
    /// now: at once when a panel opens, then every [`REFRESH_MS`].
    pub fn watch(&mut self, open: Option<&EntityRef>, now_ms: u64) -> Option<EntityRef> {
        if self.open.as_ref() != open {
            self.open = open.cloned();
            self.next_ms = now_ms;
        }
        let e = self.open.as_ref()?;
        if now_ms < self.next_ms {
            return None;
        }
        self.next_ms = now_ms + REFRESH_MS;
        Some(e.clone())
    }

    /// When [`SnapshotSchedule::watch`] must run next; `None` while no panel is open.
    pub fn next_due_ms(&self) -> Option<u64> {
        self.open.as_ref().map(|_| self.next_ms)
    }
}

/// The snapshots on the client: egui textures per camera and the schedule.
#[derive(Default)]
pub struct CameraFeed {
    pub schedule: SnapshotSchedule,
    /// (camera, texture, Unix ms of the picture); most recently used last. `None`: the
    /// core host has no picture.
    textures: Vec<(EntityRef, Option<egui::TextureHandle>, u64)>,
}

impl CameraFeed {
    /// An answer from the core host (empty `rgb`: not available).
    pub fn insert(
        &mut self,
        ctx: &egui::Context,
        entity: EntityRef,
        size: (u16, u16),
        rgb: &[u8],
        taken_ms: u64,
    ) {
        let (w, h) = (usize::from(size.0), usize::from(size.1));
        let tex = (w * h * 3 == rgb.len() && !rgb.is_empty()).then(|| {
            let img = egui::ColorImage::from_rgb([w, h], rgb);
            ctx.load_texture(
                format!("camera-{}", entity.id.as_str()),
                img,
                egui::TextureOptions::LINEAR,
            )
        });
        self.textures.retain(|(e, ..)| *e != entity);
        if self.textures.len() >= TEXTURES {
            self.textures.remove(0);
        }
        self.textures.push((entity, tex, taken_ms));
    }

    /// The camera's latest picture: its texture and size and when it was taken.
    pub fn picture(&self, entity: &EntityRef) -> Option<(egui::TextureId, egui::Vec2, u64)> {
        self.textures
            .iter()
            .find(|(e, ..)| e == entity)
            .and_then(|(_, t, at)| t.as_ref().map(|t| (t.id(), t.size_vec2(), *at)))
    }

    /// Whether the core host answered for this camera and had no picture.
    pub fn unavailable(&self, entity: &EntityRef) -> bool {
        self.textures
            .iter()
            .any(|(e, t, _)| e == entity && t.is_none())
    }
}

#[cfg(test)]
mod tests {
    use floorlight_protocol::SourceId;

    use super::*;

    fn r(id: &str) -> EntityRef {
        EntityRef::new(SourceId(0), id)
    }

    #[test]
    fn a_panel_asks_at_once_then_every_ten_seconds() {
        let mut s = SnapshotSchedule::default();
        assert_eq!(s.watch(None, 0), None);
        assert_eq!(s.next_due_ms(), None, "no wake-ups without a camera panel");
        assert_eq!(
            s.watch(Some(&r("camera.door")), 100),
            Some(r("camera.door"))
        );
        assert_eq!(s.watch(Some(&r("camera.door")), 5_000), None);
        assert_eq!(s.next_due_ms(), Some(10_100));
        assert_eq!(
            s.watch(Some(&r("camera.door")), 10_100),
            Some(r("camera.door"))
        );
        // another camera: at once
        assert_eq!(
            s.watch(Some(&r("camera.yard")), 11_000),
            Some(r("camera.yard"))
        );
        // closed: nothing more
        assert_eq!(s.watch(None, 30_000), None);
        assert_eq!(s.next_due_ms(), None);
    }

    #[test]
    fn the_fan_spans_the_field_of_view_ahead() {
        let fan = fov_fan(
            Vec2::new(1.0, 1.0),
            0.0,
            Fov {
                h_deg: 90.0,
                range_m: 4.0,
            },
        );
        assert_eq!(fan.len(), FAN_SEGMENTS + 2);
        assert_eq!(fan[0], Vec2::new(1.0, 1.0));
        // yaw 0: ahead is +y; the middle of the arc is straight ahead
        let mid = fan[1 + FAN_SEGMENTS / 2];
        assert!(mid.distance(Vec2::new(1.0, 5.0)) < 1e-4, "{mid}");
        // the ends are ±45° off
        let end = fan[1] - Vec2::ONE;
        assert!((end.angle_to(Vec2::Y).abs().to_degrees() - 45.0).abs() < 1e-3);
        for p in &fan[1..] {
            assert!((p.distance(Vec2::ONE) - 4.0).abs() < 1e-4);
        }
        // turned 90° counter-clockwise: ahead is −x
        let fan = fov_fan(
            Vec2::ZERO,
            90.0,
            Fov {
                h_deg: 10.0,
                range_m: 1.0,
            },
        );
        assert!(fan[1 + FAN_SEGMENTS / 2].distance(Vec2::new(-1.0, 0.0)) < 1e-4);
    }
}
