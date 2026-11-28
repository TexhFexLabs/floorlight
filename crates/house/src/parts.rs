//! Objects as parts: every object is drawn as one or more boxes (or cylinders) in its own
//! unit space, so lamps, presets, LED strips and door leaves need no extra pipeline.

use glam::Mat4;

use crate::model::{LampKind, Object, ObjectKind};

/// The mesh a part is drawn with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// The unit cube (−0.5…0.5).
    Cube,
    /// A unit cylinder around +Z (radius 0.5, z −0.5…0.5).
    Cylinder,
}

/// What a part shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartRole {
    /// Takes the base colour.
    Body,
    /// Lights up (lamp heads, strip segments).
    Emitter,
    /// A door leaf or window sash.
    Leaf,
}

/// One drawn piece of an object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    /// Unit shape → object unit space (x, y −0.5…0.5, z 0…1, scaled by the object size).
    pub local: Mat4,
    pub shape: Shape,
    pub role: PartRole,
}

/// A box covering `min…max` of object unit space.
fn boxed(min: [f32; 3], max: [f32; 3], shape: Shape, role: PartRole) -> Part {
    let size = glam::Vec3::from(max) - glam::Vec3::from(min);
    let centre = (glam::Vec3::from(max) + glam::Vec3::from(min)) / 2.0;
    Part {
        local: Mat4::from_scale_rotation_translation(size, glam::Quat::IDENTITY, centre),
        shape,
        role,
    }
}

/// Appends the parts of `o` to `out` (never clears it). Allocation-free when `out` has
/// room.
pub fn object_parts(o: &Object, out: &mut Vec<Part>) {
    use PartRole::{Body, Emitter};
    use Shape::{Cube, Cylinder};
    match &o.kind {
        ObjectKind::Cylinder => out.push(boxed([-0.5, -0.5, 0.0], [0.5, 0.5, 1.0], Cylinder, Body)),
        ObjectKind::Lamp(LampKind::Generic) => {
            out.push(boxed([-0.5, -0.5, 0.0], [0.5, 0.5, 0.8], Cube, Body));
            out.push(boxed([-0.5, -0.5, 0.8], [0.5, 0.5, 1.0], Cube, Emitter));
        }
        _ => out.push(boxed([-0.5, -0.5, 0.0], [0.5, 0.5, 1.0], Cube, Body)),
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;
    use crate::model::{LampKind, ObjectId, SensorKind};

    fn obj(kind: ObjectKind) -> Object {
        Object {
            id: ObjectId::from("o"),
            kind,
            pos: (0.0, 0.0, 0.0),
            yaw: 0.0,
            size: (1.0, 1.0, 1.0),
            entity: None,
            overlay: None,
            fov: None,
            device: None,
            points: Vec::new(),
        }
    }

    fn parts(kind: ObjectKind) -> Vec<Part> {
        let mut out = Vec::new();
        object_parts(&obj(kind), &mut out);
        out
    }

    /// The part's unit cube mapped into object unit space stays inside 0…1 (x/y centred).
    fn inside_unit_box(p: &Part) -> bool {
        [-0.5f32, 0.5].iter().all(|&x| {
            [-0.5f32, 0.5].iter().all(|&y| {
                [-0.5f32, 0.5].iter().all(|&z| {
                    let q = p.local.transform_point3(Vec3::new(x, y, z));
                    (-0.5 - 1e-5..=0.5 + 1e-5).contains(&q.x)
                        && (-0.5 - 1e-5..=0.5 + 1e-5).contains(&q.y)
                        && (-1e-5..=1.0 + 1e-5).contains(&q.z)
                })
            })
        })
    }

    #[test]
    fn plain_objects_are_one_body() {
        for kind in [
            ObjectKind::Box,
            ObjectKind::Server,
            ObjectKind::Sensor(SensorKind::Climate),
        ] {
            let p = parts(kind.clone());
            assert_eq!(p.len(), 1, "{kind:?}");
            assert_eq!(p[0].role, PartRole::Body);
            assert_eq!(p[0].shape, Shape::Cube);
            assert!(inside_unit_box(&p[0]));
        }
        let c = parts(ObjectKind::Cylinder);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].shape, Shape::Cylinder);
    }

    #[test]
    fn generic_lamp_has_body_and_emitter() {
        let p = parts(ObjectKind::Lamp(LampKind::Generic));
        assert_eq!(
            p.iter().map(|p| p.role).collect::<Vec<_>>(),
            [PartRole::Body, PartRole::Emitter]
        );
        assert!(p.iter().all(inside_unit_box));
    }

    #[test]
    fn appends_without_clearing() {
        let mut out = Vec::new();
        object_parts(&obj(ObjectKind::Box), &mut out);
        object_parts(&obj(ObjectKind::Box), &mut out);
        assert_eq!(out.len(), 2);
    }
}
