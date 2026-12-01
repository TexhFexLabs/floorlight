//! Presence (P7.3.1, P7.3.2): people from LD2450 radar targets as markers, and rooms an
//! occupancy sensor reports as occupied. Both live in egui's background layer over the
//! 3D view, so they never touch a mesh (SPEC §8.4: the dynamic layer never rebuilds).

use floorlight_core::Replica;
use floorlight_house::{House, ObjectKind, SensorKind};
use floorlight_protocol::EntityRef;
use glam::{Mat4, Vec2, Vec3};

/// Markers float this far above their floor.
const MARKER_LIFT_M: f32 = 0.05;
/// Occupied rooms are tinted this far above their floor (above the floor slab).
const FILL_LIFT_M: f32 = 0.02;
/// Marker radius in logical px.
pub const MARKER_RADIUS_PX: f32 = 9.0;

/// A presence radar placed in the house.
#[derive(Clone, Debug, PartialEq)]
pub struct PresenceSensor {
    pub floor: usize,
    /// Floor coordinates of the sensor.
    pub origin: Vec2,
    /// World z of its markers.
    pub z: f32,
    /// Radians, counter-clockwise around +Z (the object's yaw).
    pub yaw: f32,
    pub range_m: Option<f32>,
    pub half_fov: Option<f32>,
    /// (x, y) entity pairs in millimetres.
    pub targets: Vec<(EntityRef, EntityRef)>,
}

/// A room with an occupancy sensor, triangulated at its floor height.
#[derive(Clone, Debug, PartialEq)]
pub struct OccupancyRoom {
    pub floor: usize,
    pub entity: EntityRef,
    pub tris: Vec<[Vec3; 3]>,
}

/// A radar reading in the sensor frame (mm; +y ahead, +x right) as floor coordinates, or
/// `None` if no target is there (0/0, behind, beyond the range or outside the field).
pub fn target_floor_xy(s: &PresenceSensor, x_mm: f32, y_mm: f32) -> Option<Vec2> {
    if !x_mm.is_finite() || !y_mm.is_finite() || (x_mm == 0.0 && y_mm == 0.0) {
        return None;
    }
    let local = Vec2::new(x_mm, y_mm) / 1000.0;
    if local.y <= 0.0 {
        return None;
    }
    if s.range_m.is_some_and(|r| local.length() > r) {
        return None;
    }
    if s.half_fov.is_some_and(|h| local.x.atan2(local.y).abs() > h) {
        return None;
    }
    Some(s.origin + Vec2::from_angle(s.yaw).rotate(local))
}

/// Every presence sensor and occupancy room of a house, plus the per-frame marker list.
#[derive(Clone, Debug, Default)]
pub struct Presence {
    pub sensors: Vec<PresenceSensor>,
    pub rooms: Vec<OccupancyRoom>,
    markers: Vec<(usize, Vec3)>,
}

fn number(replica: &Replica, id: &EntityRef) -> Option<f32> {
    replica
        .view(id)?
        .state
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
}

impl Presence {
    pub fn from_house(house: &House) -> Self {
        let mut out = Self::default();
        for (fi, f) in house.floors.iter().enumerate() {
            for o in &f.objects {
                if o.targets.is_empty() || o.kind != ObjectKind::Sensor(SensorKind::Presence) {
                    continue;
                }
                out.sensors.push(PresenceSensor {
                    floor: fi,
                    origin: Vec2::new(o.pos.0, o.pos.1),
                    z: f.elevation + MARKER_LIFT_M,
                    yaw: o.yaw.to_radians(),
                    range_m: o.fov.map(|v| v.range_m).filter(|r| *r > 0.0),
                    half_fov: o
                        .fov
                        .map(|v| (v.h_deg / 2.0).to_radians())
                        .filter(|h| *h > 0.0),
                    targets: o
                        .targets
                        .iter()
                        .map(|(x, y)| (x.to_ref(), y.to_ref()))
                        .collect(),
                });
            }
            for r in &f.rooms {
                let Some(e) = &r.occupancy else { continue };
                let pts: Vec<Vec2> = r
                    .boundary
                    .iter()
                    .filter_map(|n| f.nodes.get(n).map(|&p| Vec2::from(p)))
                    .collect();
                let mut mesh = floorlight_house::Mesh::default();
                mesh.polygon(&pts, f.elevation + FILL_LIFT_M, true, 0);
                let tris = mesh
                    .indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|t| t.map(|i| Vec3::from(mesh.positions[i as usize])))
                    .collect();
                out.rooms.push(OccupancyRoom {
                    floor: fi,
                    entity: e.to_ref(),
                    tris,
                });
            }
        }
        out
    }

    /// Every entity presence shows, with its floor and whether it is a fast-moving radar
    /// coordinate (`true`) or an occupancy state (`false`).
    pub fn entities(&self) -> impl Iterator<Item = (&EntityRef, usize, bool)> {
        let targets = self.sensors.iter().flat_map(|s| {
            s.targets
                .iter()
                .flat_map(move |(x, y)| [(x, s.floor, true), (y, s.floor, true)])
        });
        let rooms = self.rooms.iter().map(|r| (&r.entity, r.floor, false));
        targets.chain(rooms)
    }

    /// The people the radars see now: (floor, world position). Reuses its buffer.
    pub fn markers(&mut self, replica: &Replica) -> &[(usize, Vec3)] {
        self.markers.clear();
        for s in &self.sensors {
            for (x, y) in &s.targets {
                let (Some(x), Some(y)) = (number(replica, x), number(replica, y)) else {
                    continue;
                };
                if let Some(p) = target_floor_xy(s, x, y) {
                    self.markers.push((s.floor, p.extend(s.z)));
                }
            }
        }
        &self.markers
    }

    pub fn is_empty(&self) -> bool {
        self.sensors.is_empty() && self.rooms.is_empty()
    }

    /// Draws occupied rooms and markers in egui's background layer (under the overlays).
    /// `lift` gives a floor's view lift (ADR 0044), or `None` when it is not shown.
    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        replica: &Replica,
        view_proj: Mat4,
        lift: &dyn Fn(usize) -> Option<f32>,
        tokens: &crate::ds::Tokens,
        clip: egui::Rect,
    ) {
        let fill = tokens.accent.gamma_multiply(0.25);
        let marker = tokens.accent;
        if self.is_empty() {
            return;
        }
        let viewport = ctx.content_rect().size();
        let vp = Vec2::new(viewport.x, viewport.y);
        let painter = ctx
            .layer_painter(egui::LayerId::new(
                egui::Order::Background,
                egui::Id::unique("presence"),
            ))
            .with_clip_rect(clip);
        let to_screen =
            |p: Vec3| crate::app::state::project(view_proj, p, vp).map(|s| egui::pos2(s.x, s.y));
        for r in &self.rooms {
            let on = replica.view(&r.entity).is_some_and(|v| &*v.state == "on");
            if !on {
                continue;
            }
            let Some(dz) = lift(r.floor) else { continue };
            let mut mesh = egui::Mesh::default();
            for t in &r.tris {
                let [Some(a), Some(b), Some(c)] = t.map(|p| to_screen(p + Vec3::Z * dz)) else {
                    continue;
                };
                let i = mesh.vertices.len() as u32;
                for p in [a, b, c] {
                    mesh.colored_vertex(p, fill);
                }
                mesh.add_triangle(i, i + 1, i + 2);
            }
            painter.add(egui::Shape::mesh(mesh));
        }
        let markers = self.markers(replica);
        for &(floor, p) in markers {
            let Some(dz) = lift(floor) else { continue };
            if let Some(s) = to_screen(p + Vec3::Z * dz) {
                painter.circle(
                    s,
                    MARKER_RADIUS_PX,
                    marker.gamma_multiply(0.85),
                    egui::Stroke::new(2.0, tokens.text),
                );
            }
        }
    }
}
