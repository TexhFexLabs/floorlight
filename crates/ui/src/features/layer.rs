//! The 1.3 dynamic scene layer (ADR 0067): camera fields of view, people markers and the
//! feature badges, drawn in egui's background layer over the 3D view like presence (SPEC
//! §8.4: the dynamic layer never rebuilds a mesh). Built once per house change; each
//! frame only projects and paints.

use floorlight_core::Replica;
use floorlight_house::{House, ObjectKind};
use floorlight_protocol::EntityRef;
use glam::{Mat4, Vec2, Vec3};

use crate::app::redraw::Class;

/// Fields of view float this far above their floor (above the floor slab, below markers).
const FAN_LIFT_M: f32 = 0.03;
/// Badges float this far above their object's top.
const BADGE_LIFT_M: f32 = 0.12;
/// People markers float at head height above their floor.
const PERSON_LIFT_M: f32 = 1.1;
/// A person marker's radius, logical px.
pub const PERSON_RADIUS_PX: f32 = 13.0;

/// A camera's field of view on its floor.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraFan {
    pub floor: usize,
    /// World z of the fan.
    pub z: f32,
    /// The fan polygon (origin first), floor coordinates.
    pub fan: Vec<Vec2>,
    /// The motion sensor that tints it.
    pub motion: Option<EntityRef>,
}

/// Everything the layer draws, from the house.
#[derive(Clone, Debug, Default)]
pub struct FeatureLayer {
    pub cameras: Vec<CameraFan>,
    /// The people of the house and their area sensors (placed each frame).
    pub people: Vec<(EntityRef, Option<EntityRef>)>,
    /// Objects with a power sensor: floor, world point above the object, the sensor.
    pub power: Vec<(usize, Vec3, EntityRef)>,
    /// Vacuums: floor, world point above the dock object, the robot.
    pub vacuums: Vec<(usize, Vec3, EntityRef)>,
    /// Appliances: floor, world point above the object, its entity and binding.
    pub appliances: Vec<(
        usize,
        Vec3,
        Option<EntityRef>,
        floorlight_house::ApplianceBinding,
    )>,
}

impl FeatureLayer {
    pub fn from_house(house: &House) -> Self {
        let mut out = Self::default();
        for (fi, f) in house.floors.iter().enumerate() {
            for o in &f.objects {
                if let Some(p) = &o.power {
                    let top = f.elevation + o.pos.2 + o.size.2 + BADGE_LIFT_M;
                    out.power
                        .push((fi, Vec3::new(o.pos.0, o.pos.1, top), p.to_ref()));
                }
                if o.kind == ObjectKind::Vacuum
                    && let Some(e) = &o.entity
                {
                    let top = f.elevation + o.pos.2 + o.size.2 + BADGE_LIFT_M;
                    out.vacuums
                        .push((fi, Vec3::new(o.pos.0, o.pos.1, top), e.to_ref()));
                }
                if matches!(o.kind, ObjectKind::Appliance(_)) {
                    let top = f.elevation + o.pos.2 + o.size.2 + BADGE_LIFT_M;
                    out.appliances.push((
                        fi,
                        Vec3::new(o.pos.0, o.pos.1, top),
                        o.entity.as_ref().map(|e| e.to_ref()),
                        o.appliance.clone().unwrap_or_default(),
                    ));
                }
                if o.kind == ObjectKind::Camera
                    && let Some(fov) = o.fov
                {
                    out.cameras.push(CameraFan {
                        floor: fi,
                        z: f.elevation + FAN_LIFT_M,
                        fan: super::camera::fov_fan(Vec2::new(o.pos.0, o.pos.1), o.yaw, fov),
                        motion: o.motion.as_ref().map(|e| e.to_ref()),
                    });
                }
            }
        }
        out.people = house
            .people
            .iter()
            .map(|p| (p.entity.to_ref(), p.area.as_ref().map(|a| a.to_ref())))
            .collect();
        out
    }

    pub fn is_empty(&self) -> bool {
        self.cameras.is_empty()
            && self.people.is_empty()
            && self.power.is_empty()
            && self.appliances.is_empty()
            && self.vacuums.is_empty()
    }

    /// Every entity the layer shows, with its floor and how it refreshes.
    /// People may be on any floor: their floor is `usize::MAX` (shown whenever the layer
    /// is drawn).
    pub fn entities(&self) -> Vec<(EntityRef, usize, Class)> {
        let people = self.people.iter().flat_map(|(p, a)| {
            std::iter::once(p.clone())
                .chain(a.clone())
                .map(|e| (e, usize::MAX, Class::Discrete))
        });
        let power = self
            .power
            .iter()
            .map(|(f, _, e)| (e.clone(), *f, Class::Numeric));
        let appliances = self.appliances.iter().flat_map(|(f, _, e, b)| {
            e.iter()
                .cloned()
                .map(|e| (e, *f, Class::Discrete))
                .chain(b.power.iter().map(|p| (p.to_ref(), *f, Class::Numeric)))
                .chain(b.remaining.iter().map(|r| (r.to_ref(), *f, Class::Numeric)))
                .collect::<Vec<_>>()
        });
        self.cameras
            .iter()
            .filter_map(|c| c.motion.clone().map(|m| (m, c.floor, Class::Discrete)))
            .chain(people)
            .chain(power)
            .chain(appliances)
            .chain(
                self.vacuums
                    .iter()
                    .map(|(f, _, e)| (e.clone(), *f, Class::Discrete)),
            )
            .collect()
    }

    /// Paints the layer. `lift` gives a floor's view lift, `None` when it is not shown.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        ctx: &egui::Context,
        house: &House,
        replica: &Replica,
        view_proj: Mat4,
        lift: &dyn Fn(usize) -> Option<f32>,
        tokens: &crate::ds::Tokens,
        clip: egui::Rect,
        i18n: &crate::I18n,
        now_unix_ms: u64,
    ) {
        let lang = i18n.lang();
        if self.is_empty() {
            return;
        }
        let viewport = ctx.content_rect().size();
        let vp = Vec2::new(viewport.x, viewport.y);
        let painter = ctx
            .layer_painter(egui::LayerId::new(
                egui::Order::Background,
                egui::Id::unique("feature-layer"),
            ))
            .with_clip_rect(clip);
        let to_screen =
            |p: Vec3| crate::app::state::project(view_proj, p, vp).map(|s| egui::pos2(s.x, s.y));
        for c in &self.cameras {
            let Some(dz) = lift(c.floor) else { continue };
            let moving = c
                .motion
                .as_ref()
                .and_then(|m| replica.view(m))
                .is_some_and(|s| &*s.state == "on");
            // a visible blueprint fan: a soft fill and a crisp outline (owner E10: show it
            // clearly); a moving camera turns warn
            let base = if moving { tokens.warn } else { tokens.info };
            let colour = base.gamma_multiply(if moving { 0.36 } else { 0.22 });
            let rim = base.gamma_multiply(0.75);
            let pts: Vec<Option<egui::Pos2>> = c
                .fan
                .iter()
                .map(|p| to_screen(p.extend(c.z + dz)))
                .collect();
            let Some(origin) = pts[0] else { continue };
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(origin, colour);
            for p in &pts[1..] {
                // a point behind the camera ends the fan (it would fold over the screen)
                let Some(p) = p else { break };
                mesh.colored_vertex(*p, colour.gamma_multiply(0.4));
            }
            for i in 1..mesh.vertices.len().saturating_sub(1) as u32 {
                mesh.add_triangle(0, i, i + 1);
            }
            let outline: Vec<egui::Pos2> = mesh.vertices.iter().map(|v| v.pos).collect();
            painter.add(egui::Shape::mesh(mesh));
            if outline.len() >= 3 {
                painter.add(egui::Shape::closed_line(
                    outline,
                    egui::Stroke::new(1.25, rim),
                ));
            }
        }
        for (floor, at, e) in &self.power {
            let Some(dz) = lift(*floor) else { continue };
            let Some(w) = replica.view(e).and_then(super::energy::watts) else {
                continue;
            };
            let Some(s) = to_screen(*at + Vec3::Z * dz) else {
                continue;
            };
            badge(&painter, s, &super::energy::power_text(w, lang), tokens);
        }
        for (floor, at, e) in &self.vacuums {
            let Some(dz) = lift(*floor) else { continue };
            let Some(state) = replica.view(e) else {
                continue;
            };
            let Some(s) = to_screen(*at + Vec3::Z * dz) else {
                continue;
            };
            let v = super::vacuum::VacuumState::of(&state.state);
            badge(&painter, s, &i18n.t(v.key()), tokens);
        }
        for (floor, at, e, b) in &self.appliances {
            let Some(dz) = lift(*floor) else { continue };
            let vm = super::appliance::ApplianceVm::read(replica, e.as_ref(), b, now_unix_ms);
            if !vm.running {
                continue;
            }
            let Some(s) = to_screen(*at + Vec3::Z * dz) else {
                continue;
            };
            let text = vm
                .badge()
                .unwrap_or_else(|| i18n.t("appliance-running").into_owned());
            painter.circle_filled(s + egui::vec2(0.0, 14.0), 3.0, tokens.accent);
            badge(&painter, s, &text, tokens);
        }
        if !self.people.is_empty() {
            let places = super::people::locate(house, replica);
            let spots = super::people::marker_spots(house, &places);
            let font = crate::ds::text::font(crate::ds::text::Weight::SemiBold, 11.0);
            for (p, spot) in places.iter().zip(spots) {
                let Some((floor, at)) = spot else { continue };
                let Some(dz) = lift(floor) else { continue };
                let z = house.floors[floor].elevation + PERSON_LIFT_M + dz;
                let Some(s) = to_screen(at.extend(z)) else {
                    continue;
                };
                painter.circle(
                    s,
                    PERSON_RADIUS_PX,
                    tokens.accent,
                    egui::Stroke::new(2.0, tokens.bg),
                );
                painter.text(
                    s,
                    egui::Align2::CENTER_CENTER,
                    &p.initials,
                    font.clone(),
                    tokens.on_accent,
                );
            }
        }
    }
}

/// A small pill with `text` centred at `at` (power, remaining time, vacuum state).
pub fn badge(painter: &egui::Painter, at: egui::Pos2, text: &str, tokens: &crate::ds::Tokens) {
    let font = crate::ds::text::font(crate::ds::text::Weight::MonoMedium, 10.5);
    let galley = painter.layout_no_wrap(text.to_owned(), font, tokens.text);
    let rect = egui::Rect::from_center_size(at, galley.size() + egui::vec2(10.0, 4.0));
    painter.rect(
        rect,
        rect.height() / 2.0,
        tokens.panel,
        egui::Stroke::new(1.0, tokens.line2),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.center() - galley.size() / 2.0, galley, tokens.text);
}

#[cfg(test)]
mod tests {
    use floorlight_house::{Entity, Fov, from_ron_str};

    use super::*;

    #[test]
    fn cameras_with_a_field_of_view_get_a_fan_and_bind_their_motion_sensor() {
        let mut h = from_ron_str(include_str!("../../../../examples/houses/minimal.ron")).unwrap();
        let f = &mut h.floors[0];
        let mut cam = f.objects[0].clone();
        cam.id = "cam".into();
        cam.kind = ObjectKind::Camera;
        cam.entity = Some(Entity("camera.door".into()));
        cam.fov = Some(Fov {
            h_deg: 90.0,
            range_m: 5.0,
        });
        cam.motion = Some(Entity("binary_sensor.door_motion".into()));
        let mut blind = cam.clone();
        blind.id = "cam2".into();
        blind.fov = None;
        f.objects.extend([cam, blind]);
        let layer = FeatureLayer::from_house(&h);
        assert_eq!(layer.cameras.len(), 1, "no fan without a field of view");
        assert_eq!(layer.cameras[0].floor, 0);
        let e = layer.entities();
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].0.id.as_str(), "binary_sensor.door_motion");
    }

    /// People bind their tracker and area sensor on every floor (they move between them).
    #[test]
    fn people_bind_tracker_and_area_on_any_floor() {
        let mut h = from_ron_str(include_str!("../../../../examples/houses/minimal.ron")).unwrap();
        h.people = vec![floorlight_house::Person {
            entity: Entity("person.alex".into()),
            area: Some(Entity("sensor.alex_area".into())),
        }];
        let layer = FeatureLayer::from_house(&h);
        assert!(!layer.is_empty());
        let e = layer.entities();
        let ids: Vec<&str> = e.iter().map(|(id, ..)| id.id.as_str()).collect();
        assert_eq!(ids, ["person.alex", "sensor.alex_area"]);
        assert!(e.iter().all(|(_, f, _)| *f == usize::MAX));
    }
}
