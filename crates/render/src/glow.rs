//! Lamp glow (P5.1.1): a second view of the emitter slots. Every lamp emitter gets one or
//! two glow sources (billboard, floor decal, spot cone, LED line); the renderer copies the
//! emitter's emissive into its glow instances whenever the emitter is staged, so glow
//! follows the light state, the cutaway and the floor views with no extra code in the UI.

use bytemuck::{Pod, Zeroable};
use floorlight_house::{House, LampKind, ObjectKind, PartRole, rooms};
use glam::{Mat4, Vec2, Vec3};

use crate::scene::{BlockInstance, SceneObjects};

/// How a glow source is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum GlowKind {
    /// A camera-facing disc at the emitter (floor, table and generic lamps).
    Billboard = 0,
    /// A disc on the floor below the lamp (ceiling, pendant, spot).
    Decal = 1,
    /// A camera-facing band along an LED strip segment.
    Line = 2,
    /// A translucent cone below a spot.
    Cone = 3,
}

/// One glow of one emitter slot, in world metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlowSource {
    /// The emitter's instance slot.
    pub slot: u32,
    pub kind: GlowKind,
    /// Billboard: centre; decal: disc centre on the floor; cone: apex; line: start.
    pub a: Vec3,
    /// Cone: base centre; line: end; decal: the clip rectangle's min x, y (z 0).
    pub b: Vec3,
    /// Billboard and decal: disc radius; cone: base radius; line: half width.
    pub radius: f32,
    /// Decal: the clip rectangle's max x, y (the bounds of the lamp's room, so the disc
    /// never shows outside the walls); zero otherwise.
    pub clip_max: glam::Vec2,
}

/// One glow on the GPU.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GlowInstance {
    /// `a` and the radius in `w`.
    pub a: [f32; 4],
    /// `b`, or for a decal the clip rectangle (min x, min y, max x, max y).
    pub b: [f32; 4],
    /// Premultiplied glow colour (`emissive.rgb × emissive.a × GLOW_GAIN`), `a` = the
    /// emissive alpha (0 = off: the vertex shader collapses the instance).
    pub color: [f32; 4],
    /// `[kind, slot-texture slot (the emitter's floor), 0, 0]`.
    pub meta: [u32; 4],
}

/// Glow strength relative to the emitter's emissive.
pub const GLOW_GAIN: f32 = 0.6;
/// Billboard radius at the emitter centre.
pub const BILLBOARD_RADIUS_M: f32 = 0.6;
/// Floor decal radius below a ceiling or pendant lamp.
pub const DECAL_RADIUS_M: f32 = 1.5;
/// Floor decal radius below a spot.
pub const SPOT_DECAL_RADIUS_M: f32 = 0.5;
/// Spot cone height (shorter if the floor is closer).
pub const CONE_HEIGHT_M: f32 = 2.0;
/// Spot cone half angle.
pub const CONE_HALF_ANGLE_DEG: f32 = 20.0;
/// Segments of the cone mesh.
pub const CONE_SEGMENTS: u16 = 16;
/// LED line glow width.
pub const LINE_WIDTH_M: f32 = 0.12;
/// Decals are lifted this far above the floor slab (no z-fighting).
pub const DECAL_LIFT_M: f32 = 0.005;

impl GlowInstance {
    pub fn new(src: &GlowSource, floor_slot: u32, emissive: [f32; 4]) -> Self {
        Self {
            a: src.a.extend(src.radius).to_array(),
            b: if src.kind == GlowKind::Decal {
                [src.b.x, src.b.y, src.clip_max.x, src.clip_max.y]
            } else {
                src.b.extend(0.0).to_array()
            },
            color: glow_color(emissive),
            meta: [src.kind as u32, floor_slot, 0, 0],
        }
    }
}

/// The glow colour of an emissive (see [`GlowInstance::color`]).
pub fn glow_color(e: [f32; 4]) -> [f32; 4] {
    let k = e[3] * GLOW_GAIN;
    [e[0] * k, e[1] * k, e[2] * k, e[3]]
}

/// CPU mirror of the theme glow blending in `glow.wgsl` (P8.2.3): neutral / warm-white
/// lamps glow in the theme's `glow` colour while saturated RGB lamps keep their hue.
pub fn glow_color_themed(e: [f32; 4], theme_glow: [f32; 4]) -> [f32; 4] {
    let base = glow_color(e);
    let cmax = e[0].max(e[1]).max(e[2]);
    let cmin = e[0].min(e[1]).min(e[2]);
    let sat = if cmax > 1e-4 {
        (cmax - cmin) / cmax
    } else {
        0.0
    };
    let t = ((0.85 - sat) / 0.30).clamp(0.0, 1.0);
    let w = t * t * (3.0 - 2.0 * t);
    let k = e[3] * GLOW_GAIN;
    [
        base[0] + (theme_glow[0] * k - base[0]) * w,
        base[1] + (theme_glow[1] * k - base[1]) * w,
        base[2] + (theme_glow[2] * k - base[2]) * w,
        e[3],
    ]
}

fn centre(m: &Mat4) -> Vec3 {
    m.w_axis.truncate()
}

/// Appends the glow sources of every lamp (in object file order) to `out`. Objects that
/// are not lamps get none, even when they light up (media players, switches).
pub fn glow_sources(house: &House, objects: &SceneObjects, out: &mut Vec<GlowSource>) {
    let mut k = 0usize;
    for f in &house.floors {
        let floor_z = f.elevation + DECAL_LIFT_M;
        let floor_bounds = f
            .nodes
            .values()
            .fold(None, |acc: Option<(Vec2, Vec2)>, &p| {
                let p = Vec2::from(p);
                Some(acc.map_or((p, p), |(lo, hi)| (lo.min(p), hi.max(p))))
            });
        for o in &f.objects {
            let Some((_, parts)) = objects.objects.get(k) else {
                return;
            };
            k += 1;
            let ObjectKind::Lamp(kind) = o.kind else {
                continue;
            };
            for &(slot, role) in parts {
                if role != PartRole::Emitter {
                    continue;
                }
                let Some(inst) = objects.instances.get(slot as usize) else {
                    continue;
                };
                let m = Mat4::from_cols_array_2d(&inst.model);
                let c = centre(&m);
                let below = Vec3::new(c.x, c.y, floor_z);
                let src = |kind, a, b, radius| GlowSource {
                    slot,
                    kind,
                    a,
                    b,
                    radius,
                    clip_max: Vec2::ZERO,
                };
                // a decal stays inside the bounds of the lamp's room (or the floor's)
                let decal = |radius| {
                    let (lo, hi) = rooms::room_at(f, c.truncate())
                        .and_then(|r| rooms::room_bounds(f, r))
                        .or(floor_bounds)
                        .unwrap_or((Vec2::splat(-1e6), Vec2::splat(1e6)));
                    GlowSource {
                        clip_max: hi,
                        ..src(GlowKind::Decal, below, lo.extend(0.0), radius)
                    }
                };
                match kind {
                    LampKind::Ceiling | LampKind::Pendant => out.push(decal(DECAL_RADIUS_M)),
                    LampKind::FloorLamp | LampKind::TableLamp | LampKind::Generic => {
                        out.push(src(GlowKind::Billboard, c, Vec3::ZERO, BILLBOARD_RADIUS_M))
                    }
                    LampKind::Spot => {
                        // apex at the bottom face of the emitter
                        let apex = c - m.z_axis.truncate() / 2.0;
                        let h = CONE_HEIGHT_M.min(apex.z - floor_z);
                        if h > 0.05 {
                            let r = h * CONE_HALF_ANGLE_DEG.to_radians().tan();
                            out.push(src(GlowKind::Cone, apex, apex - Vec3::Z * h, r));
                        }
                        out.push(decal(SPOT_DECAL_RADIUS_M));
                    }
                    LampKind::LedStrip if o.points.len() >= 2 => {
                        let half = m.x_axis.truncate() / 2.0;
                        out.push(src(GlowKind::Line, c - half, c + half, LINE_WIDTH_M / 2.0));
                    }
                    // a strip without a polyline is one box: it glows like a small lamp
                    LampKind::LedStrip => {
                        out.push(src(GlowKind::Billboard, c, Vec3::ZERO, BILLBOARD_RADIUS_M))
                    }
                }
            }
        }
    }
}

/// The GPU instances for `sources`, quad kinds first, then cones (`cone_start..`), with
/// each one's emissive taken from `instances`. Also returns, per instance slot, the (up to
/// two) glow indices that follow it (`u32::MAX` = none).
pub fn glow_instances(
    sources: &[GlowSource],
    instances: &[BlockInstance],
) -> (Vec<GlowInstance>, u32, Vec<[u32; 2]>) {
    let mut out = Vec::with_capacity(sources.len());
    let mut of_slot = vec![[u32::MAX; 2]; instances.len()];
    let mut cone_start = 0;
    for cones in [false, true] {
        if cones {
            cone_start = out.len() as u32;
        }
        for s in sources
            .iter()
            .filter(|s| (s.kind == GlowKind::Cone) == cones)
        {
            let Some(inst) = instances.get(s.slot as usize) else {
                continue;
            };
            let i = out.len() as u32;
            out.push(GlowInstance::new(s, inst.slot[0], inst.emissive));
            let entry = &mut of_slot[s.slot as usize];
            if entry[0] == u32::MAX {
                entry[0] = i;
            } else {
                entry[1] = i;
            }
        }
    }
    (out, cone_start, of_slot)
}

/// A unit cone: apex at the origin, base at z −1 with radius 1, closed by a base cap.
/// u16 indices, CCW outward.
pub fn cone_mesh() -> (Vec<[f32; 3]>, Vec<u16>) {
    let n = CONE_SEGMENTS;
    let mut v = vec![[0.0, 0.0, 0.0]];
    for k in 0..n {
        let a = std::f32::consts::TAU * f32::from(k) / f32::from(n);
        v.push([a.cos(), a.sin(), -1.0]);
    }
    let base = v.len() as u16;
    v.push([0.0, 0.0, -1.0]);
    let mut i = Vec::with_capacity(usize::from(n) * 6);
    for k in 0..n {
        let (p, q) = (1 + k, 1 + (k + 1) % n);
        i.extend_from_slice(&[0, p, q]);
        i.extend_from_slice(&[base, q, p]);
    }
    (v, i)
}

#[cfg(test)]
mod tests {
    use floorlight_house::{ObjectId, from_ron_str};

    use super::*;
    use crate::scene::{Palette, object_instances};

    fn devices() -> House {
        from_ron_str(include_str!("../../../examples/houses/devices.ron")).unwrap()
    }

    fn sources(house: &House) -> (SceneObjects, Vec<GlowSource>) {
        let objects = object_instances(house, &Palette::blueprint_dark_placeholder());
        let mut out = Vec::new();
        glow_sources(house, &objects, &mut out);
        (objects, out)
    }

    fn of(objects: &SceneObjects, glows: &[GlowSource], id: &str) -> Vec<GlowSource> {
        let slots = objects.slots_of(&ObjectId::from(id)).unwrap();
        glows
            .iter()
            .filter(|g| slots.iter().any(|(s, _)| *s == g.slot))
            .copied()
            .collect()
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn every_lamp_kind_maps_to_its_glow() {
        let house = devices();
        let (objects, glows) = sources(&house);
        let floor_z = house.floors[0].elevation + DECAL_LIFT_M;
        for id in ["lamp_ceiling", "lamp_pendant"] {
            let g = of(&objects, &glows, id);
            assert_eq!(g.len(), 1, "{id}");
            assert_eq!(g[0].kind, GlowKind::Decal);
            assert!((g[0].a.z - floor_z).abs() < 1e-5, "{id} on the floor slab");
            assert_eq!(g[0].radius, DECAL_RADIUS_M);
        }
        for id in ["lamp_floor", "lamp_table", "lamp_generic"] {
            let g = of(&objects, &glows, id);
            assert_eq!(g.len(), 1, "{id}");
            assert_eq!(g[0].kind, GlowKind::Billboard);
            let inst = objects.instances[g[0].slot as usize];
            assert!(near(
                g[0].a,
                Mat4::from_cols_array_2d(&inst.model).w_axis.truncate()
            ));
        }
        let spot = of(&objects, &glows, "lamp_spot");
        assert_eq!(spot.len(), 2);
        assert!(
            spot.iter()
                .any(|g| g.kind == GlowKind::Cone && g.b.z < g.a.z)
        );
        assert!(
            spot.iter()
                .any(|g| g.kind == GlowKind::Decal && g.radius == SPOT_DECAL_RADIUS_M)
        );
        let strip = house.floors[0]
            .objects
            .iter()
            .find(|o| o.id.as_str() == "lamp_strip")
            .unwrap();
        let z = house.floors[0].elevation + strip.pos.2 + strip.size.2 / 2.0;
        let lines = of(&objects, &glows, "lamp_strip");
        assert_eq!(lines.len(), strip.points.len() - 1);
        for (g, w) in lines.iter().zip(strip.points.windows(2)) {
            assert_eq!(g.kind, GlowKind::Line);
            assert!(near(g.a, Vec3::new(w[0].0, w[0].1, z)), "{:?}", g.a);
            assert!(near(g.b, Vec3::new(w[1].0, w[1].1, z)), "{:?}", g.b);
        }
    }

    /// A decal is clipped to its room's bounds, so it never shows outside the house.
    #[test]
    fn decals_are_clipped_to_their_room() {
        let house = devices();
        let (objects, glows) = sources(&house);
        let f = &house.floors[0];
        for g in glows.iter().filter(|g| g.kind == GlowKind::Decal) {
            let room = floorlight_house::rooms::room_at(f, g.a.truncate()).unwrap();
            let (lo, hi) = floorlight_house::rooms::room_bounds(f, room).unwrap();
            assert_eq!(g.b, Vec3::new(lo.x, lo.y, 0.0), "clip min");
            assert_eq!(g.clip_max, hi, "clip max");
        }
        // a lamp outside every room clips to the floor's node bounds
        let mut house = devices();
        house.floors[0].rooms.clear();
        let (_, glows) = sources(&house);
        let d = glows.iter().find(|g| g.kind == GlowKind::Decal).unwrap();
        assert_eq!(d.b.truncate(), glam::Vec2::new(0.0, 0.0));
        let _ = objects;
    }

    #[test]
    fn glow_source_slots_are_emitter_slots() {
        let house = devices();
        let (objects, glows) = sources(&house);
        assert!(!glows.is_empty());
        for g in &glows {
            let owner = objects
                .objects
                .iter()
                .find(|(_, parts)| parts.iter().any(|(s, _)| *s == g.slot))
                .unwrap();
            let role = owner.1.iter().find(|(s, _)| *s == g.slot).unwrap().1;
            assert_eq!(role, PartRole::Emitter, "{:?}", owner.0);
        }
    }

    #[test]
    fn non_lamp_emitters_get_no_glow() {
        let mut house = devices();
        // a media player is a box bound to a media_player entity; it lights up while playing
        house.floors[0]
            .objects
            .retain(|o| !matches!(o.kind, ObjectKind::Lamp(_)));
        let (_, glows) = sources(&house);
        assert!(glows.is_empty(), "{glows:?}");
    }

    #[test]
    fn cone_mesh_is_u16_and_closed() {
        let (v, i) = cone_mesh();
        assert!(v.len() <= usize::from(CONE_SEGMENTS) + 2);
        assert_eq!(i.len(), usize::from(CONE_SEGMENTS) * 3 * 2);
        assert!(i.iter().all(|&k| usize::from(k) < v.len()));
        // closed: every edge is used by exactly two triangles, in opposite directions
        let mut edges = std::collections::HashMap::new();
        for t in i.chunks(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *edges.entry((a, b)).or_insert(0) += 1;
            }
        }
        for (&(a, b), &n) in &edges {
            assert_eq!(n, 1);
            assert_eq!(edges.get(&(b, a)), Some(&1), "edge {a}-{b} has a twin");
        }
        // outward: the side normals point away from the axis
        for t in i.chunks(3).filter(|t| t[0] == 0) {
            let p = |k: u16| Vec3::from(v[usize::from(k)]);
            let n = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0]));
            let mid = (p(t[1]) + p(t[2])) / 2.0;
            assert!(n.dot(mid.truncate().extend(0.0)) > 0.0);
        }
    }

    #[test]
    fn instances_put_cones_last_and_map_slots() {
        let house = devices();
        let (objects, glows) = sources(&house);
        let (inst, cone_start, of_slot) = glow_instances(&glows, &objects.instances);
        assert_eq!(inst.len(), glows.len());
        assert_eq!(inst.len() as u32 - cone_start, 1, "one spot cone");
        assert_eq!(inst[cone_start as usize].meta[0], GlowKind::Cone as u32);
        let spot = of(&objects, &glows, "lamp_spot");
        let pair = of_slot[spot[0].slot as usize];
        assert!(pair[0] != u32::MAX && pair[1] != u32::MAX, "decal and cone");
        // off lamps have alpha 0
        assert!(inst.iter().all(|g| g.color[3] == 0.0));
    }

    /// P8.2.3: warm/neutral lamps glow in the theme's `glow` colour while saturated RGB
    /// lamps preserve their real hue.
    #[test]
    fn theme_glow_tints_neutral_lamps_and_keeps_rgb() {
        let terminal_glow = [0.68, 1.0, 0.44, 1.0];
        let warm = glow_color_themed([1.0, 0.82, 0.48, 1.0], terminal_glow);
        for c in 0..3 {
            assert!(
                (warm[c] - terminal_glow[c] * GLOW_GAIN).abs() < 1e-4,
                "channel {c}: {warm:?}"
            );
        }
        let red = glow_color_themed([1.0, 0.0, 0.0, 1.0], terminal_glow);
        assert!((red[0] - GLOW_GAIN).abs() < 1e-4 && red[1] < 1e-4 && red[2] < 1e-4);
    }
}
