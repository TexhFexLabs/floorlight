//! CPU picking: ray against oriented boxes (each object is a transformed unit cube).

use floorlight_house::ObjectId;
use glam::{Mat4, Vec3};

use crate::camera::Ray;

/// The pickable objects of a scene.
#[derive(Clone, Debug, Default)]
pub struct PickSet {
    /// World → unit-cube space, per object.
    items: Vec<(ObjectId, Mat4)>,
}

impl PickSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the set. Each matrix maps the unit cube (−0.5…0.5) to world space.
    pub fn set(&mut self, items: &[(ObjectId, Mat4)]) {
        self.items.clear();
        self.items.extend(
            items
                .iter()
                .filter(|(_, m)| m.determinant().abs() > 1e-12)
                .map(|(id, m)| (id.clone(), m.inverse())),
        );
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The nearest object hit by `ray`, with the distance along the ray. A ray starting
    /// inside a box hits it at distance 0. Does not allocate.
    pub fn pick(&self, ray: &Ray) -> Option<(&ObjectId, f32)> {
        let mut best: Option<(&ObjectId, f32)> = None;
        for (id, inv) in &self.items {
            let o = inv.transform_point3(ray.origin);
            let d = inv.transform_vector3(ray.dir);
            if let Some(t) = slab(o, d)
                && best.is_none_or(|(_, b)| t < b)
            {
                best = Some((id, t));
            }
        }
        best
    }
}

/// Entry distance of the ray `o + t·d` into the unit cube, if it hits (t ≥ 0).
fn slab(o: Vec3, d: Vec3) -> Option<f32> {
    let mut tmin = f32::NEG_INFINITY;
    let mut tmax = f32::INFINITY;
    for axis in 0..3 {
        let (oa, da) = (o[axis], d[axis]);
        if da.abs() < 1e-12 {
            if !(-0.5..=0.5).contains(&oa) {
                return None;
            }
        } else {
            let (t1, t2) = ((-0.5 - oa) / da, (0.5 - oa) / da);
            tmin = tmin.max(t1.min(t2));
            tmax = tmax.min(t1.max(t2));
        }
    }
    (tmax >= tmin.max(0.0)).then_some(tmin.max(0.0))
}

#[cfg(test)]
mod tests {
    use glam::Quat;

    use super::*;

    fn boxed(id: &str, centre: Vec3, size: Vec3, yaw_deg: f32) -> (ObjectId, Mat4) {
        (
            ObjectId::from(id),
            Mat4::from_scale_rotation_translation(
                size,
                Quat::from_rotation_z(yaw_deg.to_radians()),
                centre,
            ),
        )
    }

    fn ray(origin: Vec3, dir: Vec3) -> Ray {
        Ray {
            origin,
            dir: dir.normalize(),
        }
    }

    #[test]
    fn hits_rotated_box() {
        let mut p = PickSet::new();
        // a long thin box rotated 45°: along the diagonal x = y
        p.set(&[boxed("b", Vec3::ZERO, Vec3::new(4.0, 0.2, 1.0), 45.0)]);
        let hit = p.pick(&ray(Vec3::new(1.0, 1.0, 5.0), Vec3::NEG_Z));
        assert_eq!(hit.map(|(id, _)| id.as_str()), Some("b"));
        assert!((hit.unwrap().1 - 4.5).abs() < 1e-4);
        // off the diagonal: the axis-aligned box would contain (1, 0), the rotated one does not
        assert!(
            p.pick(&ray(Vec3::new(1.0, 0.0, 5.0), Vec3::NEG_Z))
                .is_none()
        );
    }

    #[test]
    fn nearest_of_two() {
        let mut p = PickSet::new();
        p.set(&[
            boxed("far", Vec3::new(10.0, 0.0, 0.0), Vec3::ONE, 0.0),
            boxed("near", Vec3::new(5.0, 0.0, 0.0), Vec3::ONE, 0.0),
        ]);
        let (id, t) = p.pick(&ray(Vec3::ZERO, Vec3::X)).unwrap();
        assert_eq!(id.as_str(), "near");
        assert!((t - 4.5).abs() < 1e-5);
    }

    #[test]
    fn nested_boxes_pick_the_outer_first() {
        let mut p = PickSet::new();
        p.set(&[
            boxed("inner", Vec3::ZERO, Vec3::splat(0.5), 0.0),
            boxed("outer", Vec3::ZERO, Vec3::splat(2.0), 0.0),
        ]);
        assert_eq!(
            p.pick(&ray(Vec3::new(-5.0, 0.0, 0.0), Vec3::X))
                .unwrap()
                .0
                .as_str(),
            "outer"
        );
    }

    #[test]
    fn miss_returns_none() {
        let mut p = PickSet::new();
        p.set(&[boxed("b", Vec3::ZERO, Vec3::ONE, 0.0)]);
        assert!(p.pick(&ray(Vec3::new(0.0, 5.0, 0.0), Vec3::X)).is_none());
        assert!(
            p.pick(&ray(Vec3::new(-5.0, 0.0, 0.0), Vec3::NEG_X))
                .is_none(),
            "box behind the ray"
        );
        assert!(PickSet::new().pick(&ray(Vec3::ZERO, Vec3::X)).is_none());
    }

    #[test]
    fn ray_inside_box_hits_at_zero() {
        let mut p = PickSet::new();
        p.set(&[boxed("b", Vec3::ZERO, Vec3::splat(2.0), 30.0)]);
        let (_, t) = p.pick(&ray(Vec3::new(0.1, 0.2, 0.3), Vec3::Y)).unwrap();
        assert_eq!(t, 0.0);
    }

    #[test]
    fn degenerate_boxes_are_skipped() {
        let mut p = PickSet::new();
        p.set(&[boxed("flat", Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0), 0.0)]);
        assert!(p.is_empty());
    }

    #[test]
    fn picks_the_minimal_house_lamp_through_the_camera() {
        use crate::camera::{Aabb, OrbitCamera};
        use crate::scene::object_model;
        let lamp = object_model((4.2, 3.2, 0.0), 0.0, (0.3, 0.3, 1.6), 0.0);
        let mut p = PickSet::new();
        p.set(&[(ObjectId::from("lamp1"), lamp)]);
        let cam = OrbitCamera::framing(Aabb {
            min: Vec3::ZERO,
            max: Vec3::new(5.0, 4.0, 2.6),
        });
        let vp = glam::Vec2::new(800.0, 600.0);
        let clip = cam.view_proj(vp) * lamp.transform_point3(Vec3::ZERO).extend(1.0);
        let ndc = clip.truncate() / clip.w;
        let px = glam::Vec2::new((ndc.x + 1.0) * 0.5 * vp.x, (1.0 - ndc.y) * 0.5 * vp.y);
        assert_eq!(
            p.pick(&cam.ray(px, vp)).map(|(id, _)| id.as_str()),
            Some("lamp1")
        );
    }
}
