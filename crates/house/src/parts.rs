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

/// The space a part's `local` transform maps into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartSpace {
    /// Object unit space: x, y −0.5…0.5 and z 0…1, scaled by the object size and rotated
    /// by its yaw.
    Unit,
    /// Floor coordinates in metres (z relative to the floor elevation); the object's pose
    /// does not apply. Used by LED strips, whose polyline is in floor coordinates.
    Floor,
}

/// One drawn piece of an object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    /// Unit shape → `space`.
    pub local: Mat4,
    pub shape: Shape,
    pub role: PartRole,
    pub space: PartSpace,
}

/// A box covering `min…max` of object unit space.
fn boxed(min: [f32; 3], max: [f32; 3], shape: Shape, role: PartRole) -> Part {
    let size = glam::Vec3::from(max) - glam::Vec3::from(min);
    let centre = (glam::Vec3::from(max) + glam::Vec3::from(min)) / 2.0;
    Part {
        local: Mat4::from_scale_rotation_translation(size, glam::Quat::IDENTITY, centre),
        shape,
        role,
        space: PartSpace::Unit,
    }
}

/// One emitter box per segment of an LED strip polyline (floor coordinates): as long as
/// the segment, `size.0` wide and `size.2` high, its base at `pos.2`.
fn strip_segments(o: &Object, out: &mut Vec<Part>) {
    let z = o.pos.2 + o.size.2 / 2.0;
    for w in o.points.windows(2) {
        let (a, b) = (glam::Vec2::from(w[0]), glam::Vec2::from(w[1]));
        let d = b - a;
        let len = d.length();
        if !len.is_finite() || len < 1e-4 {
            continue;
        }
        let mid = (a + b) / 2.0;
        out.push(Part {
            local: Mat4::from_scale_rotation_translation(
                glam::Vec3::new(len, o.size.0, o.size.2),
                glam::Quat::from_rotation_z(d.y.atan2(d.x)),
                mid.extend(z),
            ),
            shape: Shape::Cube,
            role: PartRole::Emitter,
            space: PartSpace::Floor,
        });
    }
}

/// Appends the parts of `o` to `out` (never clears it). Allocation-free when `out` has
/// room.
pub fn object_parts(o: &Object, out: &mut Vec<Part>) {
    use PartRole::{Body, Emitter};
    use Shape::{Cube, Cylinder};
    match &o.kind {
        ObjectKind::Cylinder => out.push(boxed([-0.5, -0.5, 0.0], [0.5, 0.5, 1.0], Cylinder, Body)),
        ObjectKind::Lamp(kind) => match kind {
            LampKind::Ceiling => {
                out.push(boxed([-0.5, -0.5, 0.0], [0.5, 0.5, 1.0], Cylinder, Emitter))
            }
            LampKind::Pendant => {
                out.push(boxed([-0.04, -0.04, 0.3], [0.04, 0.04, 1.0], Cube, Body));
                out.push(boxed([-0.5, -0.5, 0.0], [0.5, 0.5, 0.3], Cylinder, Emitter));
            }
            LampKind::FloorLamp | LampKind::TableLamp => {
                out.push(boxed([-0.08, -0.08, 0.0], [0.08, 0.08, 0.75], Cube, Body));
                out.push(boxed(
                    [-0.5, -0.5, 0.75],
                    [0.5, 0.5, 1.0],
                    Cylinder,
                    Emitter,
                ));
            }
            LampKind::Spot => {
                out.push(boxed([-0.3, -0.3, 0.3], [0.3, 0.3, 1.0], Cube, Body));
                out.push(boxed([-0.5, -0.5, 0.0], [0.5, 0.5, 0.3], Cube, Emitter));
            }
            LampKind::LedStrip if o.points.len() >= 2 => strip_segments(o, out),
            LampKind::LedStrip => {
                out.push(boxed([-0.5, -0.5, 0.0], [0.5, 0.5, 1.0], Cube, Emitter))
            }
            LampKind::Generic => {
                out.push(boxed([-0.5, -0.5, 0.0], [0.5, 0.5, 0.8], Cube, Body));
                out.push(boxed([-0.5, -0.5, 0.8], [0.5, 0.5, 1.0], Cube, Emitter));
            }
        },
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
    fn every_lamp_kind_has_an_emitter() {
        for kind in [
            LampKind::Ceiling,
            LampKind::Pendant,
            LampKind::FloorLamp,
            LampKind::TableLamp,
            LampKind::Spot,
            LampKind::Generic,
        ] {
            let p = parts(ObjectKind::Lamp(kind));
            assert!(p.iter().any(|p| p.role == PartRole::Emitter), "{kind:?}");
            assert!(p.iter().all(|p| p.space == PartSpace::Unit), "{kind:?}");
            assert!(p.iter().all(inside_unit_box), "{kind:?}");
        }
        let ceiling = parts(ObjectKind::Lamp(LampKind::Ceiling));
        assert_eq!(ceiling[0].shape, Shape::Cylinder);
        let pendant = parts(ObjectKind::Lamp(LampKind::Pendant));
        assert_eq!(
            pendant
                .iter()
                .map(|p| (p.shape, p.role))
                .collect::<Vec<_>>(),
            [
                (Shape::Cube, PartRole::Body),
                (Shape::Cylinder, PartRole::Emitter)
            ]
        );
    }

    #[test]
    fn led_strip_parts() {
        let mut o = obj(ObjectKind::Lamp(LampKind::LedStrip));
        o.pos = (0.0, 0.0, 2.4);
        o.size = (0.02, 0.02, 0.01);
        o.points = vec![(0.0, 0.0), (2.0, 0.0), (2.0, 1.0)];
        let mut p = Vec::new();
        object_parts(&o, &mut p);
        assert_eq!(p.len(), 2);
        assert!(
            p.iter()
                .all(|p| p.role == PartRole::Emitter && p.space == PartSpace::Floor)
        );
        let c0 = p[0].local.transform_point3(Vec3::ZERO);
        let c1 = p[1].local.transform_point3(Vec3::ZERO);
        assert!((c0 - Vec3::new(1.0, 0.0, 2.405)).length() < 1e-5, "{c0}");
        assert!((c1 - Vec3::new(2.0, 0.5, 2.405)).length() < 1e-5, "{c1}");
        // a segment's long axis has the segment's length
        let end = p[1].local.transform_point3(Vec3::new(0.5, 0.0, 0.0));
        assert!((end - Vec3::new(2.0, 1.0, 2.405)).length() < 1e-5, "{end}");
    }

    #[test]
    fn led_strip_without_points_is_one_unit_emitter() {
        let p = parts(ObjectKind::Lamp(LampKind::LedStrip));
        assert_eq!(p.len(), 1);
        assert_eq!(
            (p[0].role, p[0].space),
            (PartRole::Emitter, PartSpace::Unit)
        );
    }

    #[test]
    fn appends_without_clearing() {
        let mut out = Vec::new();
        object_parts(&obj(ObjectKind::Box), &mut out);
        object_parts(&obj(ObjectKind::Box), &mut out);
        assert_eq!(out.len(), 2);
    }
}
