//! Objects as parts: every object is drawn as one or more boxes (or cylinders) in its own
//! unit space, so lamps, presets, LED strips and door leaves need no extra pipeline.

use glam::Mat4;

use crate::model::{LampKind, Object, ObjectKind, OpeningKind, Swing};
use crate::openings::OpeningPivot;

/// A door opens this far at `open = 1`.
pub const DOOR_OPEN_DEG: f32 = 90.0;
/// A window tilts this far at `open = 1`.
pub const WINDOW_TILT_DEG: f32 = 30.0;
/// Door leaf thickness in metres.
pub const DOOR_LEAF_M: f32 = 0.04;
/// Window sash thickness in metres.
pub const WINDOW_SASH_M: f32 = 0.06;

/// The leaf (door) or sash (window) of an opening at `open` (0 closed … 1 open), as a
/// unit cube → world transform. Leaf space: x −0.5 at the hinge … 0.5 at the free edge,
/// y across the leaf, z −0.5 at the bottom … 0.5 at the top.
///
/// A door turns around the vertical hinge axis toward the swing side; a window tilts
/// around its sill, the top moving toward the swing side.
pub fn leaf_model(p: &OpeningPivot, open: f32) -> Mat4 {
    sash_model(p, open, 0)
}

/// The model of leaf `sash` of an opening (F7): doors and windows have one (sash 0, the
/// same as [`leaf_model`]); a double window has its left sash 0 (hinged at the hinge end),
/// its right sash 1 (hinged at the far end) and its fixed centre mullion 2, whose leaf
/// space spans the whole opening. Leaf space as in [`leaf_model`].
pub fn sash_model(p: &OpeningPivot, open: f32, sash: u8) -> Mat4 {
    let open = if open.is_finite() {
        open.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let side = match p.swing {
        Swing::Inward => p.inward,
        Swing::Outward => -p.inward,
    };
    // a leaf turning around a vertical hinge at `hinge`, closed along `closed`
    let turn = |hinge: glam::Vec3, closed: glam::Vec3, width: f32, thick: f32| {
        let a = (open * DOOR_OPEN_DEG).to_radians();
        let d = closed * a.cos() + side * a.sin();
        let n = p.axis.cross(d);
        (
            d * width,
            n * thick,
            p.axis * p.height,
            hinge + d * (width / 2.0) + p.axis * (p.height / 2.0),
        )
    };
    let (x, y, z, centre) = match (p.kind, sash) {
        (OpeningKind::Door, _) => turn(p.hinge_pos, p.closed_dir, p.width, DOOR_LEAF_M),
        (OpeningKind::DoubleWindow, 0) => {
            turn(p.hinge_pos, p.closed_dir, p.width / 2.0, WINDOW_SASH_M)
        }
        (OpeningKind::DoubleWindow, 1) => turn(
            p.hinge_pos + p.closed_dir * p.width,
            -p.closed_dir,
            p.width / 2.0,
            WINDOW_SASH_M,
        ),
        (OpeningKind::DoubleWindow, _) => {
            let n = p.axis.cross(p.closed_dir);
            (
                p.closed_dir * p.width,
                n * WINDOW_SASH_M,
                p.axis * p.height,
                p.hinge_pos + p.closed_dir * (p.width / 2.0) + p.axis * (p.height / 2.0),
            )
        }
        (OpeningKind::Window, _) => {
            let a = (open * WINDOW_TILT_DEG).to_radians();
            let up = p.axis * a.cos() + side * a.sin();
            let n = up.cross(p.closed_dir);
            (
                p.closed_dir * p.width,
                n * WINDOW_SASH_M,
                up * p.height,
                p.hinge_pos + p.closed_dir * (p.width / 2.0) + up * (p.height / 2.0),
            )
        }
    };
    Mat4::from_cols(
        x.extend(0.0),
        y.extend(0.0),
        z.extend(0.0),
        centre.extend(1.0),
    )
}

/// The boxes a leaf is drawn with, each with its sash (see [`sash_model`]) and its
/// transform in leaf space (unit cube → unit cube): a solid door leaf, the four frame bars
/// of a window sash so the window stays see-through, or for a double window two such
/// frames and the centre mullion.
pub fn leaf_parts(kind: OpeningKind) -> Vec<(u8, Mat4)> {
    let bar = |min: [f32; 3], max: [f32; 3]| {
        let (min, max) = (glam::Vec3::from(min), glam::Vec3::from(max));
        Mat4::from_scale_rotation_translation(max - min, glam::Quat::IDENTITY, (min + max) / 2.0)
    };
    let frame = |sash: u8| {
        const F: f32 = 0.08;
        [
            bar([-0.5, -0.5, -0.5], [-0.5 + F, 0.5, 0.5]),
            bar([0.5 - F, -0.5, -0.5], [0.5, 0.5, 0.5]),
            bar([-0.5 + F, -0.5, -0.5], [0.5 - F, 0.5, -0.5 + F]),
            bar([-0.5 + F, -0.5, 0.5 - F], [0.5 - F, 0.5, 0.5]),
        ]
        .map(|m| (sash, m))
    };
    match kind {
        OpeningKind::Door => vec![(0, Mat4::IDENTITY)],
        OpeningKind::Window => frame(0).to_vec(),
        OpeningKind::DoubleWindow => {
            let mut v = frame(0).to_vec();
            v.extend(frame(1));
            // the mullion: a thin post in the middle of the whole opening
            v.push((2, bar([-0.03, -0.5, -0.5], [0.03, 0.5, 0.5])));
            v
        }
    }
}

/// The mesh a part is drawn with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// The unit cube (−0.5…0.5).
    Cube,
    /// A unit cylinder around +Z (radius 0.5, z −0.5…0.5).
    Cylinder,
    /// A shape of the kit (P8.10.1, D34), also in the unit cube. It must be listed in
    /// [`crate::presets::kit_shapes`], which the renderer's mesh atlas is built from.
    Kit(&'static crate::shapes::ShapeDef),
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
    /// Moved by its device: a blind or garage door slab (scaled from its top), a fan blade
    /// (spun around the object's +Z) (P7.1.1, P7.1.2).
    Moving,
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

/// A preset part in object unit space (its kit shape and turn, P8.10.2).
fn preset_part(b: &crate::presets::PresetBox) -> Part {
    Part {
        local: b.local(),
        shape: b.shape,
        role: b.role,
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
    // a lamp, sensor or server dressed in a catalogue look (P8.10.4, ADR 0046); an LED
    // strip with a polyline keeps its segments
    let strip = matches!(o.kind, ObjectKind::Lamp(LampKind::LedStrip)) && !o.points.is_empty();
    if !strip
        && let Some(p) = o
            .look
            .as_deref()
            .filter(|l| crate::presets::look_fits(&o.kind, l))
            .or_else(|| crate::presets::default_look(&o.kind))
            .and_then(crate::presets::preset)
    {
        out.extend(p.parts.iter().map(preset_part));
        return;
    }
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
        ObjectKind::Preset(id) => match crate::presets::preset(id) {
            Some(p) => out.extend(p.parts.iter().map(preset_part)),
            // an unknown preset (from a newer build) is drawn as one box
            None => out.push(boxed([-0.5, -0.5, 0.0], [0.5, 0.5, 1.0], Cube, Body)),
        },
        ObjectKind::Server => {
            let p = crate::presets::preset("server").expect("built-in preset");
            out.extend(p.parts.iter().map(|b| Part {
                role: Body,
                ..preset_part(b)
            }));
        }
        ObjectKind::Stairs => stairs(o, out),
        _ => out.push(boxed([-0.5, -0.5, 0.0], [0.5, 0.5, 1.0], Cube, Body)),
    }
}

/// The highest step of a staircase, metres (a comfortable rise).
pub const STAIR_RISE_M: f32 = 0.19;

/// A straight staircase filling the object's box (1.3): solid steps of at most
/// [`STAIR_RISE_M`], rising along the object's local +y, each from the floor up.
fn stairs(o: &Object, out: &mut Vec<Part>) {
    let n = (o.size.2 / STAIR_RISE_M).ceil().clamp(1.0, 64.0) as usize;
    for i in 0..n {
        let (y0, y1) = (i as f32 / n as f32 - 0.5, (i + 1) as f32 / n as f32 - 0.5);
        let top = (i + 1) as f32 / n as f32;
        out.push(boxed(
            [-0.5, y0, 0.0],
            [0.5, y1, top],
            Shape::Cube,
            PartRole::Body,
        ));
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;
    use crate::model::{LampKind, ObjectId, SensorKind};

    fn obj(kind: ObjectKind) -> Object {
        Object {
            appliance: None,
            room_switch: true,
            motion: None,
            power: None,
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
            remote: None,
            station: None,
            look: None,
            server: None,
            targets: Vec::new(),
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
    fn device_presets_have_moving_and_lit_parts() {
        let roles = |id: &str| -> Vec<PartRole> {
            parts(ObjectKind::Preset(id.into()))
                .iter()
                .map(|p| p.role)
                .collect()
        };
        for id in ["blind", "garage_door", "fan"] {
            assert!(roles(id).contains(&PartRole::Moving), "{id}");
        }
        for id in ["lock", "thermostat"] {
            assert!(roles(id).contains(&PartRole::Emitter), "{id}");
        }
        for id in ["blind", "garage_door", "fan", "lock", "thermostat"] {
            assert!(
                parts(ObjectKind::Preset(id.into()))
                    .iter()
                    .all(inside_unit_box),
                "{id}"
            );
        }
    }

    #[test]
    fn plain_objects_are_one_body() {
        for kind in [ObjectKind::Box, ObjectKind::Sensor(SensorKind::Generic)] {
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
        // ADR 0064: a ceiling lamp wears the dome: a canopy disc over a lit diffuser
        let ceiling = parts(ObjectKind::Lamp(LampKind::Ceiling));
        let dome = crate::presets::preset("ceiling_dome").unwrap();
        assert_eq!(ceiling.len(), dome.parts.len());
        assert_eq!(ceiling[0].shape, Shape::Cylinder);
        assert_eq!(ceiling[0].role, PartRole::Body, "the canopy");
        assert_eq!(ceiling[1].shape, Shape::Cylinder, "the drum diffuser");
        assert_eq!(
            ceiling
                .iter()
                .filter(|p| p.role == PartRole::Emitter)
                .count(),
            1,
            "one light"
        );
        // P8.10.4: a pendant wears its catalogue look by default
        let pendant = parts(ObjectKind::Lamp(LampKind::Pendant));
        let look = crate::presets::preset("pendant").unwrap();
        assert_eq!(pendant.len(), look.parts.len());
        assert_eq!(pendant.last().map(|p| p.role), Some(PartRole::Emitter));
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
