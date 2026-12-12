//! Line symbols of objects (ADR 0064): the blueprint plan symbol of ceiling lamps, pendants
//! and spots (a luminaire circle with an X on the floor) with a drop line to the lamp, the
//! pendant's cord as a constant-width line, the outlines of lamps (furniture stays without
//! edges, ADR 0046), and the footprint of every floor-standing object. Built with the
//! house, never per frame.

use floorlight_house::outline::kind;
use floorlight_house::shapes::{Lod, MeshData, build};
use floorlight_house::{
    House, LampKind, Mesh, ObjectKind, PartSpace, Shape, feature_edges, object_parts,
};
use glam::{Mat4, Vec2, Vec3};

use crate::scene::{EdgeInstance, object_model};

/// Floor symbols sit this far above the slab (metres).
pub const SYMBOL_LIFT_M: f32 = 0.01;
/// The plan symbol's radius: half the lamp's width, kept within these bounds (metres).
pub const SYMBOL_RADIUS_M: (f32, f32) = (0.12, 0.35);
/// Segments of the plan symbol's circle.
const CIRCLE_SEGMENTS: usize = 24;
/// An object stands on the floor when its base is lower than this (metres).
const ON_FLOOR_M: f32 = 0.05;
/// A lamp hangs (and gets a drop line) when its base is higher than this (metres).
const HANGS_M: f32 = 0.3;
/// The crease angle of lamp outlines (as the walls').
const OUTLINE_DEG: f32 = 30.0;
/// The pendant look's cord in its unit space (`presets::pendant`): canopy to bell.
const CORD_Z: (f32, f32) = (0.97, 0.6);

/// The feature edges of a part shape in its unit space.
fn shape_edges(shape: Shape) -> Vec<[Vec3; 2]> {
    let (vertices, indices) = match shape {
        Shape::Cube => crate::renderer::unit_cube(),
        Shape::Cylinder => crate::renderer::unit_cylinder(crate::renderer::CYLINDER_SEGMENTS),
        Shape::Kit(def) => {
            let mut m = MeshData::default();
            build(def, Lod::High, &mut m);
            (m.vertices, m.indices)
        }
    };
    let mesh = Mesh {
        positions: vertices.iter().map(|v| [v[0], v[1], v[2]]).collect(),
        normals: vertices.iter().map(|v| [v[3], v[4], v[5]]).collect(),
        wall_index: vec![u32::MAX; vertices.len()],
        indices: indices.iter().map(|&i| u32::from(i)).collect(),
    };
    feature_edges(&mesh, OUTLINE_DEG)
}

/// Appends the plan symbol of a lamp at `c` (floor x/y) on the floor at `z`.
fn plan_symbol(out: &mut Vec<EdgeInstance>, c: Vec2, r: f32, z: f32, slot: u32) {
    let at = |a: f32| (c + Vec2::from_angle(a) * r).extend(z);
    let step = std::f32::consts::TAU / CIRCLE_SEGMENTS as f32;
    for i in 0..CIRCLE_SEGMENTS {
        let a = i as f32 * step;
        out.push(EdgeInstance::new(
            at(a),
            at(a + step),
            slot,
            kind::LAMP_SYMBOL,
        ));
    }
    let q = std::f32::consts::FRAC_PI_4;
    for a in [q, 3.0 * q] {
        out.push(EdgeInstance::new(
            at(a),
            at(a + std::f32::consts::PI),
            slot,
            kind::LAMP_SYMBOL,
        ));
    }
}

/// Every object's line symbols, appended to `out` (ADR 0064). `floor_slot` maps a floor
/// index to its slot.
pub fn object_edges(house: &House, floor_slot: impl Fn(usize) -> u32, out: &mut Vec<EdgeInstance>) {
    let base = Mat4::from_translation(Vec3::new(0.0, 0.0, -0.5));
    let mut shapes: Vec<(Shape, Vec<[Vec3; 2]>)> = Vec::new();
    let mut parts = Vec::new();
    for (fi, f) in house.floors.iter().enumerate() {
        let slot = floor_slot(fi);
        let z_floor = f.elevation + SYMBOL_LIFT_M;
        for o in &f.objects {
            let c = Vec2::new(o.pos.0, o.pos.1);
            let model = object_model(o.pos, o.yaw, o.size, f.elevation) * base;
            match &o.kind {
                ObjectKind::Lamp(lamp) => {
                    let hung =
                        matches!(lamp, LampKind::Ceiling | LampKind::Pendant | LampKind::Spot);
                    if hung {
                        let r = (0.5 * o.size.0.max(o.size.1))
                            .clamp(SYMBOL_RADIUS_M.0, SYMBOL_RADIUS_M.1);
                        plan_symbol(out, c, r, z_floor, slot);
                        if o.pos.2 > HANGS_M {
                            let bottom = f.elevation + o.pos.2;
                            out.push(EdgeInstance::new(
                                c.extend(bottom),
                                c.extend(z_floor),
                                slot,
                                kind::LAMP_SYMBOL,
                            ));
                        }
                    }
                    if *lamp == LampKind::Pendant
                        && o.look.as_deref().is_none_or(|l| l == "pendant")
                    {
                        let p = |z: f32| model.transform_point3(Vec3::new(0.0, 0.0, z));
                        out.push(EdgeInstance::new(
                            p(CORD_Z.0),
                            p(CORD_Z.1),
                            slot,
                            kind::LAMP_SYMBOL,
                        ));
                    }
                    // a spot grows to its minimum screen size in the shader; its outline
                    // would not follow, and its plan symbol marks it anyway
                    if *lamp == LampKind::Spot {
                        continue;
                    }
                    parts.clear();
                    object_parts(o, &mut parts);
                    for part in parts.iter().filter(|p| p.space == PartSpace::Unit) {
                        let edges = match shapes.iter().position(|(s, _)| *s == part.shape) {
                            Some(i) => &shapes[i].1,
                            None => {
                                shapes.push((part.shape, shape_edges(part.shape)));
                                &shapes.last().expect("just pushed").1
                            }
                        };
                        let m = model * part.local;
                        out.extend(edges.iter().map(|&[a, b]| {
                            EdgeInstance::new(
                                m.transform_point3(a),
                                m.transform_point3(b),
                                slot,
                                kind::LAMP_OUTLINE,
                            )
                        }));
                    }
                }
                ObjectKind::Sensor(_) => {}
                _ if o.pos.2 < ON_FLOOR_M => {
                    let (s, co) = o.yaw.to_radians().sin_cos();
                    let (hx, hy) = (o.size.0 / 2.0, o.size.1 / 2.0);
                    let corner = |x: f32, y: f32| {
                        (c + Vec2::new(x * co - y * s, x * s + y * co)).extend(z_floor)
                    };
                    let pts = [
                        corner(-hx, -hy),
                        corner(hx, -hy),
                        corner(hx, hy),
                        corner(-hx, hy),
                    ];
                    for i in 0..4 {
                        out.push(EdgeInstance::new(
                            pts[i],
                            pts[(i + 1) % 4],
                            slot,
                            kind::FOOTPRINT,
                        ));
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use floorlight_house::from_ron_str;

    use super::*;

    fn edges_of(text: &str) -> Vec<EdgeInstance> {
        let h = from_ron_str(text).unwrap();
        let mut out = Vec::new();
        object_edges(&h, |_| 7, &mut out);
        out
    }

    fn of_kind(e: &[EdgeInstance], k: u8) -> Vec<EdgeInstance> {
        e.iter()
            .filter(|e| e.kind == u32::from(k))
            .copied()
            .collect()
    }

    const DEVICES: &str = include_str!("../../../examples/houses/devices.ron");

    /// A ceiling lamp at (0.8, 1.2, 2.45) in `devices.ron`.
    #[test]
    fn ceiling_lamp_has_plan_symbol_and_drop_line() {
        let e = edges_of(DEVICES);
        let sym = of_kind(&e, kind::LAMP_SYMBOL);
        let at = |e: &EdgeInstance| Vec3::from(e.a).truncate().distance(Vec2::new(0.8, 1.2));
        // the circle (24 chords) and the X (two diameters) around the lamp's x/y
        let circle: Vec<_> = sym
            .iter()
            .filter(|e| (e.a[2] - SYMBOL_LIFT_M).abs() < 1e-5 && (at(e) - 0.225).abs() < 1e-3)
            .collect();
        assert!(circle.len() >= CIRCLE_SEGMENTS + 2, "{}", circle.len());
        // the drop line from the lamp down to the floor
        assert!(sym.iter().any(|e| at(e) < 1e-4
            && (e.a[2] - 2.45).abs() < 1e-4
            && (e.b[2] - SYMBOL_LIFT_M).abs() < 1e-4));
        assert!(sym.iter().all(|e| e.slot == 7 && e.slot2 == 7));
    }

    #[test]
    fn pendant_cord_is_a_line() {
        // the pendant at (1.8, 1.2, 1.75), 0.8 high
        let e = edges_of(DEVICES);
        let cord = of_kind(&e, kind::LAMP_SYMBOL).into_iter().find(|e| {
            let (a, b) = (Vec3::from(e.a), Vec3::from(e.b));
            a.truncate().distance(Vec2::new(1.8, 1.2)) < 1e-4
                && (a.z - (1.75 + 0.8 * CORD_Z.0)).abs() < 1e-3
                && (b.z - (1.75 + 0.8 * CORD_Z.1)).abs() < 1e-3
        });
        assert!(cord.is_some());
    }

    #[test]
    fn furniture_has_footprint_but_no_outline() {
        let e = edges_of(include_str!("../../../examples/houses/minimal.ron"));
        // the sofa (2.2 × 0.9 at 2.0, 3.3): four footprint lines, nothing else of it
        let feet = of_kind(&e, kind::FOOTPRINT);
        assert_eq!(feet.len(), 4);
        let len: f32 = feet
            .iter()
            .map(|e| Vec3::from(e.a).distance(Vec3::from(e.b)))
            .sum();
        assert!((len - 2.0 * (2.2 + 0.9)).abs() < 1e-3, "{len}");
        // the floor lamp has outlines but no footprint and no plan symbol
        assert!(!of_kind(&e, kind::LAMP_OUTLINE).is_empty());
        assert!(of_kind(&e, kind::LAMP_SYMBOL).is_empty());
        let near_sofa =
            |e: &EdgeInstance| Vec3::from(e.a).truncate().distance(Vec2::new(2.0, 3.3)) < 1.3;
        assert!(
            of_kind(&e, kind::LAMP_OUTLINE)
                .iter()
                .all(|e| !near_sofa(e))
        );
    }

    #[test]
    fn lamps_have_outlines_spots_do_not() {
        let e = edges_of(DEVICES);
        let outlines = of_kind(&e, kind::LAMP_OUTLINE);
        let near = |x: f32, y: f32| {
            outlines
                .iter()
                .any(|e| Vec3::from(e.a).truncate().distance(Vec2::new(x, y)) < 0.5)
        };
        assert!(near(0.8, 1.2), "the ceiling lamp");
        assert!(near(1.8, 1.2), "the pendant");
        assert!(!near(4.8, 1.2), "not the spot");
    }
}
