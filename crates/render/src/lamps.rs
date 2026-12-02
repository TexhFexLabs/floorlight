//! Room-bound lamp light (L2, ADR 0052). Every lamp emitter becomes a light whose shape
//! follows the lamp kind; its colour and strength follow the emitter's emissive (colour ×
//! brightness, set by the UI from HA), so it tracks the light state like the glow does.
//!
//! A light reaches only fragments of its own room: walls, floors and objects carry a room
//! key (`0` outside every room, `1..=254` the rooms in house order, [`ROOM_UNLIT`] never
//! lit). Walls therefore stop light, without shadow maps. An open door lets a small spill
//! through: a weak light in the doorway on the neighbour's side.
//!
//! The active lights (at most [`MAX_LAMP_LIGHTS`]; fewer on Low/Medium) go to the GPU in
//! one uniform buffer, sorted by room, with a start and count per room key. WebGL2 has no
//! storage buffers, so it is a uniform array. The uniform is rebuilt only when a light or
//! a door changes, without allocating.

use bytemuck::{Pod, Zeroable};
use floorlight_house::{
    Floor, House, LampKind, ObjectKind, OpeningKind, PartRole, opening_pivots, rooms,
};
use glam::{Mat4, Vec2, Vec3};

use crate::scene::{BlockInstance, SceneObjects};

/// Lights in the uniform array (High, Ultra).
pub const MAX_LAMP_LIGHTS: usize = 32;
/// Room keys in the uniform's room table.
pub const ROOM_KEYS: usize = 256;
/// The room key of geometry outside every room (garden, outside wall faces).
pub const ROOM_OUTSIDE: u32 = 0;
/// The room key of geometry no lamp lights (roofs; rooms beyond the table).
pub const ROOM_UNLIT: u32 = 255;

/// The room key of room `index` (in `Floor::rooms`, `u32::MAX` = none) on a floor whose
/// rooms start at `offset` (the rooms of the floors below).
pub fn room_key(offset: u32, index: u32) -> u32 {
    if index == u32::MAX {
        ROOM_OUTSIDE
    } else {
        (offset + index + 1).min(ROOM_UNLIT)
    }
}

/// The room index (in `floor.rooms`) at `p`, `u32::MAX` outside every room.
pub fn room_index_at(floor: &Floor, p: Vec2) -> u32 {
    rooms::room_at(floor, p)
        .and_then(|r| floor.rooms.iter().position(|q| std::ptr::eq(q, r)))
        .map_or(u32::MAX, |i| i as u32)
}

/// The first room key of each floor.
pub fn room_offsets(house: &House) -> Vec<u32> {
    let mut acc = 0u32;
    house
        .floors
        .iter()
        .map(|f| {
            let o = acc;
            acc += f.rooms.len() as u32;
            o
        })
        .collect()
}

/// How a light spreads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum LampShape {
    /// Every direction.
    Omni = 0,
    /// A cone along `dir` (ceiling, pendant, spot).
    Cone = 1,
    /// A line from `pos` to `end` (LED strip).
    Line = 2,
    /// Every direction, stronger upward (floor lamp).
    Up = 3,
}

/// A door with a leaf: its spill shines only while the leaf is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LeafGate {
    /// A leaf instance slot.
    pub slot: u32,
    /// Its model while closed.
    pub closed: [[f32; 4]; 4],
}

/// One light of one lamp emitter (or its spill through a door), in world metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LampSource {
    /// The emitter's instance slot: its emissive is the light's colour × brightness.
    pub slot: u32,
    pub shape: LampShape,
    pub pos: Vec3,
    /// The cone axis (cone), up (floor lamp).
    pub dir: Vec3,
    /// The line's end (strip).
    pub end: Vec3,
    /// Cone: cosines of the inner (full) and outer (zero) half angle.
    pub cos_inner: f32,
    pub cos_outer: f32,
    /// Where the light ends (smooth cutoff), metres.
    pub range: f32,
    /// Strength at brightness 1.
    pub gain: f32,
    /// The room key it lights.
    pub room: u32,
    /// A spill through a door (lower priority).
    pub spill: bool,
    pub gate: Option<LeafGate>,
}

/// The light of each lamp kind: shape, range (m), gain, inner and outer half angle (°).
fn profile(kind: LampKind) -> (LampShape, f32, f32, f32, f32) {
    match kind {
        // a wide downward cone: the whole room, walls included
        LampKind::Ceiling => (LampShape::Cone, 6.0, 8.0, 45.0, 88.0),
        // a focused downward cone
        LampKind::Pendant => (LampShape::Cone, 4.5, 6.0, 28.0, 62.0),
        // a narrow cone along the spot's axis
        LampKind::Spot => (LampShape::Cone, 5.0, 6.0, 14.0, 28.0),
        LampKind::FloorLamp => (LampShape::Up, 4.0, 4.5, 0.0, 0.0),
        LampKind::TableLamp => (LampShape::Omni, 3.0, 2.2, 0.0, 0.0),
        LampKind::LedStrip => (LampShape::Line, 2.5, 1.2, 0.0, 0.0),
        LampKind::Generic => (LampShape::Omni, 3.5, 3.0, 0.0, 0.0),
    }
}

/// A spill's share of its lamp's strength at the doorway.
pub const SPILL_SHARE: f32 = 0.15;
/// How far a spill reaches into the neighbour room.
pub const SPILL_RANGE_M: f32 = 2.2;
/// How far from the wall's centre line the rooms on each side of a door are probed.
const DOOR_PROBE_M: f32 = 0.35;

/// Appends the lights of every lamp emitter (in object file order), then the door
/// spills, to `out`. `objects` must come from `object_instances(house, …)`.
pub fn lamp_sources(house: &House, objects: &SceneObjects, out: &mut Vec<LampSource>) {
    let offsets = room_offsets(house);
    let mut k = 0usize;
    let first = out.len();
    for (fi, f) in house.floors.iter().enumerate() {
        for o in &f.objects {
            let Some((_, parts)) = objects.objects.get(k) else {
                return;
            };
            k += 1;
            let ObjectKind::Lamp(kind) = o.kind else {
                continue;
            };
            let (shape, range, gain, inner, outer) = profile(kind);
            for &(slot, role) in parts {
                if role != PartRole::Emitter {
                    continue;
                }
                let Some(inst) = objects.instances.get(slot as usize) else {
                    continue;
                };
                let m = Mat4::from_cols_array_2d(&inst.model);
                let c = m.w_axis.truncate();
                let room = room_key(offsets[fi], room_index_at(f, c.truncate()));
                let (shape, pos, end, dir) = match (kind, shape) {
                    // a strip without a polyline is one small box: a small omni light
                    (LampKind::LedStrip, _) if o.points.len() < 2 => {
                        (LampShape::Omni, c, c, Vec3::Z)
                    }
                    (_, LampShape::Line) => {
                        let half = m.x_axis.truncate() / 2.0;
                        (shape, c - half, c + half, Vec3::Z)
                    }
                    // the spot shines along its own −z (the glow cone's axis)
                    (LampKind::Spot, _) => {
                        let axis = -m.z_axis.truncate().normalize_or(Vec3::Z);
                        (
                            shape,
                            c + axis * m.z_axis.truncate().length() / 2.0,
                            c,
                            axis,
                        )
                    }
                    (_, LampShape::Cone) => (shape, c, c, Vec3::NEG_Z),
                    _ => (shape, c, c, Vec3::Z),
                };
                out.push(LampSource {
                    slot,
                    shape,
                    pos,
                    dir,
                    end,
                    cos_inner: inner.to_radians().cos(),
                    cos_outer: outer.to_radians().cos(),
                    range,
                    gain,
                    room,
                    spill: false,
                    gate: None,
                });
            }
        }
    }
    let lamps = out.len();
    for (fi, f) in house.floors.iter().enumerate() {
        let Ok(pivots) = opening_pivots(f) else {
            continue;
        };
        for p in pivots.iter().filter(|p| p.kind == OpeningKind::Door) {
            let centre = p.hinge_pos + p.closed_dir * (p.width / 2.0) + Vec3::Z * (p.height / 2.0);
            let side = |s: f32| {
                let q = centre.truncate() + p.inward.truncate() * (s * DOOR_PROBE_M);
                room_key(offsets[fi], room_index_at(f, q))
            };
            let (a, b) = (side(1.0), side(-1.0));
            if a == b {
                continue;
            }
            let gate = objects
                .leaves
                .iter()
                // match hinge position too: opening ids are unique per floor, not house-wide (review M1)
                .find(|l| l.id == p.id && (l.pivot.hinge_pos - p.hinge_pos).length_squared() < 1e-4)
                .and_then(|l| l.slots.first())
                .and_then(|&(slot, _, _)| {
                    objects.instances.get(slot as usize).map(|i| LeafGate {
                        slot,
                        closed: i.model,
                    })
                });
            for i in first..lamps {
                let s = out[i];
                let (to, toward) = if s.room == a {
                    (b, -p.inward)
                } else if s.room == b {
                    (a, p.inward)
                } else {
                    continue;
                };
                // what reaches the doorway, by distance (inverse square, softened);
                // for a line light (strip) measure from its closest point (review M2)
                let src_pos = if s.shape == LampShape::Line {
                    let ab = s.end - s.pos;
                    let len2 = ab.length_squared();
                    if len2 > 1e-6 {
                        s.pos + ab * ((centre - s.pos).dot(ab) / len2).clamp(0.0, 1.0)
                    } else {
                        s.pos
                    }
                } else {
                    s.pos
                };
                let d2 = src_pos.distance_squared(centre).max(1.0);
                if d2 > s.range * s.range {
                    continue;
                }
                out.push(LampSource {
                    shape: LampShape::Omni,
                    pos: centre + toward * 0.1,
                    dir: Vec3::Z,
                    end: centre,
                    range: SPILL_RANGE_M,
                    gain: s.gain * SPILL_SHARE / d2,
                    room: to,
                    spill: true,
                    gate,
                    ..s
                });
            }
        }
    }
}

/// One light on the GPU (std140: four `vec4`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct LampGpu {
    /// Position and range.
    pub pos_range: [f32; 4],
    /// Cone axis or up, and the shape (`LampShape` as a float).
    pub dir_shape: [f32; 4],
    /// Colour × brightness × gain, and the cone's inner cosine.
    pub color_inner: [f32; 4],
    /// The line's end, and the cone's outer cosine.
    pub end_outer: [f32; 4],
}

/// The lamp light uniform (binding 8 of the main pass): the count, a start/count per room
/// key (`start | count << 8`, four keys per `vec4<u32>`), and the lights sorted by room.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct LampsUniform {
    /// x: number of lights.
    pub header: [u32; 4],
    pub rooms: [[u32; 4]; ROOM_KEYS / 4],
    pub lights: [LampGpu; MAX_LAMP_LIGHTS],
}

impl LampsUniform {
    /// The lights of room key `room`: (start, count).
    pub fn range_of(&self, room: u32) -> (u32, u32) {
        let e = self.rooms[(room / 4) as usize][(room % 4) as usize];
        (e & 0xff, (e >> 8) & 0xff)
    }
}

fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// The lamp lights of a house: the sources, their current state and the uniform.
pub struct LampLights {
    sources: Vec<LampSource>,
    /// (emitter slot, source), sorted.
    by_slot: Vec<(u32, u32)>,
    /// (leaf slot, source), sorted.
    by_leaf: Vec<(u32, u32)>,
    /// Per source: colour × brightness × gain (zero = off).
    color: Vec<[f32; 3]>,
    /// Per source: the door is open (always true without a gate).
    open: Vec<bool>,
    /// Scratch for the selection: (weight, room, source); capacity = sources.
    order: Vec<(f32, u32, u32)>,
    max: usize,
    uniform: Box<LampsUniform>,
    dirty: bool,
}

impl Default for LampLights {
    fn default() -> Self {
        Self::new()
    }
}

impl LampLights {
    pub fn new() -> Self {
        Self {
            sources: Vec::new(),
            by_slot: Vec::new(),
            by_leaf: Vec::new(),
            color: Vec::new(),
            open: Vec::new(),
            order: Vec::new(),
            max: MAX_LAMP_LIGHTS,
            uniform: Box::new(LampsUniform::zeroed()),
            dirty: true,
        }
    }

    /// New sources (a new house); `instances` gives their current emissive and doors.
    pub fn set(&mut self, sources: &[LampSource], instances: &[BlockInstance]) {
        self.sources = sources.to_vec();
        self.by_slot = (0..sources.len() as u32)
            .map(|i| (sources[i as usize].slot, i))
            .collect();
        self.by_slot.sort_unstable();
        self.by_leaf = (0..sources.len() as u32)
            .filter_map(|i| sources[i as usize].gate.map(|g| (g.slot, i)))
            .collect();
        self.by_leaf.sort_unstable();
        self.color = vec![[0.0; 3]; sources.len()];
        self.open = sources.iter().map(|s| s.gate.is_none()).collect();
        self.order = Vec::with_capacity(sources.len());
        for (i, s) in sources.iter().enumerate() {
            if let Some(inst) = instances.get(s.slot as usize) {
                self.color[i] = Self::color_of(s, inst.emissive);
            }
            if let Some(g) = s.gate
                && let Some(inst) = instances.get(g.slot as usize)
            {
                self.open[i] = Self::is_open(&g, inst);
            }
        }
        self.dirty = true;
    }

    /// At most `n` lights (clamped to [`MAX_LAMP_LIGHTS`]).
    pub fn set_max(&mut self, n: usize) {
        let n = n.min(MAX_LAMP_LIGHTS);
        if n != self.max {
            self.max = n;
            self.dirty = true;
        }
    }

    pub fn max(&self) -> usize {
        self.max
    }

    pub fn sources(&self) -> &[LampSource] {
        &self.sources
    }

    fn color_of(s: &LampSource, e: [f32; 4]) -> [f32; 3] {
        let k = e[3].max(0.0) * s.gain;
        [e[0] * k, e[1] * k, e[2] * k]
    }

    fn is_open(g: &LeafGate, inst: &BlockInstance) -> bool {
        let (a, b) = (
            Mat4::from_cols_array_2d(&g.closed),
            Mat4::from_cols_array_2d(&inst.model),
        );
        !a.abs_diff_eq(b, 1e-3)
    }

    /// Follows a staged instance: an emitter's emissive or a door leaf's model. No
    /// allocation.
    pub fn stage(&mut self, slot: u32, inst: &BlockInstance) {
        let from = self.by_slot.partition_point(|&(s, _)| s < slot);
        for k in from..self.by_slot.len() {
            let (s, i) = self.by_slot[k];
            if s != slot {
                break;
            }
            let c = Self::color_of(&self.sources[i as usize], inst.emissive);
            if c != self.color[i as usize] {
                self.color[i as usize] = c;
                self.dirty = true;
            }
        }
        let from = self.by_leaf.partition_point(|&(s, _)| s < slot);
        for k in from..self.by_leaf.len() {
            let (s, i) = self.by_leaf[k];
            if s != slot {
                break;
            }
            let Some(g) = self.sources[i as usize].gate else {
                continue;
            };
            let open = Self::is_open(&g, inst);
            if open != self.open[i as usize] {
                self.open[i as usize] = open;
                self.dirty = true;
            }
        }
    }

    /// Whether the uniform needs an upload.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Rebuilds the uniform if anything changed and returns it; `None` when nothing did.
    /// The strongest lights win when there are more than the maximum; lamps before
    /// spills. No allocation.
    pub fn take_uniform(&mut self) -> Option<&LampsUniform> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        self.order.clear();
        for (i, s) in self.sources.iter().enumerate() {
            let c = self.color[i];
            if s.room >= ROOM_UNLIT || !self.open[i] || luma(c) <= 1e-4 {
                continue;
            }
            // lamps first, then the brightest
            let w = luma(c) + if s.spill { 0.0 } else { 1e3 };
            self.order.push((w, s.room, i as u32));
        }
        self.order
            .sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.2.cmp(&b.2)));
        self.order.truncate(self.max);
        self.order
            .sort_unstable_by(|a, b| a.1.cmp(&b.1).then(a.2.cmp(&b.2)));
        let u = &mut *self.uniform;
        u.header = [self.order.len() as u32, 0, 0, 0];
        u.rooms = [[0; 4]; ROOM_KEYS / 4];
        u.lights = [LampGpu::zeroed(); MAX_LAMP_LIGHTS];
        for (n, &(_, room, i)) in self.order.iter().enumerate() {
            let s = &self.sources[i as usize];
            let c = self.color[i as usize];
            u.lights[n] = LampGpu {
                pos_range: s.pos.extend(s.range).to_array(),
                dir_shape: s.dir.extend(s.shape as u32 as f32).to_array(),
                color_inner: [c[0], c[1], c[2], s.cos_inner],
                end_outer: s.end.extend(s.cos_outer).to_array(),
            };
            let e = &mut u.rooms[(room / 4) as usize][(room % 4) as usize];
            if *e >> 8 == 0 {
                *e = n as u32;
            }
            *e += 1 << 8;
        }
        Some(&*self.uniform)
    }

    /// Number of lights in the last uniform.
    pub fn active(&self) -> u32 {
        self.uniform.header[0]
    }
}

#[cfg(test)]
mod tests {
    use floorlight_house::from_ron_str;

    use super::*;
    use crate::scene::{Palette, object_instances};

    const TWO_ROOMS: &str = include_str!("../../house/tests/fixtures/two_rooms.ron");

    fn lamp(kind: LampKind, pos: (f32, f32, f32)) -> floorlight_house::Object {
        let house = from_ron_str(TWO_ROOMS).unwrap();
        let mut o = house.floors[0].objects[0].clone();
        o.kind = ObjectKind::Lamp(kind);
        o.pos = pos;
        o
    }

    fn sources_of(house: &House) -> (SceneObjects, Vec<LampSource>) {
        let objects = object_instances(house, &Palette::blueprint_dark_placeholder());
        let mut out = Vec::new();
        lamp_sources(house, &objects, &mut out);
        (objects, out)
    }

    #[test]
    fn room_keys_are_house_wide_and_capped() {
        assert_eq!(room_key(0, u32::MAX), ROOM_OUTSIDE);
        assert_eq!(room_key(0, 0), 1);
        assert_eq!(room_key(3, 1), 5);
        assert_eq!(room_key(300, 0), ROOM_UNLIT);
    }

    /// L2: the shape follows the lamp kind; ceiling and pendant shine down, the pendant
    /// narrower; the spot along its axis, narrowest; the floor lamp upward; a strip along
    /// its length; the rest everywhere.
    #[test]
    fn shape_follows_the_lamp_kind() {
        let mut house = from_ron_str(TWO_ROOMS).unwrap();
        let objs = &mut house.floors[0].objects;
        objs.clear();
        objs.push(lamp(LampKind::Ceiling, (2.0, 2.5, 2.5)));
        objs.push(lamp(LampKind::Pendant, (1.0, 1.0, 1.8)));
        objs.push(lamp(LampKind::Spot, (3.0, 1.0, 2.4)));
        objs.push(lamp(LampKind::FloorLamp, (0.5, 4.0, 0.0)));
        objs.push(lamp(LampKind::TableLamp, (3.0, 4.0, 0.75)));
        let (_, s) = sources_of(&house);
        let lamps: Vec<_> = s.iter().filter(|s| !s.spill).collect();
        assert_eq!(lamps.len(), 5);
        let (ceiling, pendant, spot) = (lamps[0], lamps[1], lamps[2]);
        assert_eq!(ceiling.shape, LampShape::Cone);
        assert_eq!(ceiling.dir, Vec3::NEG_Z);
        assert_eq!(pendant.shape, LampShape::Cone);
        assert!(pendant.cos_outer > ceiling.cos_outer, "pendant is narrower");
        assert_eq!(spot.shape, LampShape::Cone);
        assert!(spot.cos_outer > pendant.cos_outer, "spot is narrowest");
        assert!(
            spot.dir.z < -0.99,
            "an unturned spot shines down: {}",
            spot.dir
        );
        assert_eq!(lamps[3].shape, LampShape::Up);
        assert_eq!(lamps[4].shape, LampShape::Omni);
        // all in the west room (key 1)
        assert!(lamps.iter().all(|l| l.room == 1));
    }

    #[test]
    fn a_strip_is_a_line_light_per_segment() {
        let mut house = from_ron_str(TWO_ROOMS).unwrap();
        let mut o = lamp(LampKind::LedStrip, (0.0, 0.0, 2.3));
        o.points = vec![(5.0, 0.5), (7.5, 0.5), (7.5, 4.5)];
        house.floors[0].objects = vec![o];
        let (_, s) = sources_of(&house);
        let lines: Vec<_> = s.iter().filter(|s| s.shape == LampShape::Line).collect();
        assert_eq!(lines.len(), 2);
        assert!((lines[0].pos.distance(lines[0].end) - 2.5).abs() < 0.05);
        assert!(lines.iter().all(|l| l.room == 2), "east room");
    }

    /// L2: an open door between two rooms lets a weak spill into the neighbour room; the
    /// spill follows the lamp's state.
    #[test]
    fn a_door_lets_a_spill_into_the_neighbour_room() {
        let house = from_ron_str(TWO_ROOMS).unwrap();
        let (objects, s) = sources_of(&house);
        let spills: Vec<_> = s.iter().filter(|s| s.spill).collect();
        assert_eq!(spills.len(), 1);
        let (lamp, spill) = (s[0], spills[0]);
        assert_eq!((lamp.room, spill.room), (1, 2));
        assert_eq!(spill.slot, lamp.slot, "follows the lamp");
        assert!(spill.gain < lamp.gain * SPILL_SHARE);
        // in the doorway, on the east side
        assert!(
            (spill.pos.x - 4.0).abs() < 0.2 && spill.pos.x > 4.0,
            "{}",
            spill.pos
        );
        assert!(
            spill.gate.is_none(),
            "a door without a contact is always open"
        );
        let mut l = LampLights::new();
        l.set(&s, &objects.instances);
        assert_eq!(l.take_uniform().unwrap().header[0], 0, "lamp off: no light");
        let on = BlockInstance {
            emissive: [1.0, 0.8, 0.5, 1.0],
            ..objects.instances[lamp.slot as usize]
        };
        l.stage(lamp.slot, &on);
        let u = *l.take_uniform().unwrap();
        assert_eq!(u.header[0], 2);
        assert_eq!(u.range_of(1), (0, 1));
        assert_eq!(u.range_of(2), (1, 1));
        assert_eq!(u.range_of(0), (0, 0));
        assert!(u.lights[1].color_inner[0] < u.lights[0].color_inner[0]);
        assert!(l.take_uniform().is_none(), "uploaded once");
    }

    /// A door with a contact: the spill only while its leaf is open.
    #[test]
    fn a_closed_leaf_stops_the_spill() {
        let mut house = from_ron_str(TWO_ROOMS).unwrap();
        house.floors[0].walls[6].openings[0].contact =
            Some(floorlight_house::Entity("binary_sensor.door".into()));
        let (objects, s) = sources_of(&house);
        let spill = *s.iter().find(|s| s.spill).unwrap();
        let gate = spill.gate.expect("gated by the leaf");
        let mut instances = objects.instances.clone();
        instances[s[0].slot as usize].emissive = [1.0; 4];
        let mut l = LampLights::new();
        l.set(&s, &instances);
        assert_eq!(l.take_uniform().unwrap().header[0], 1, "closed: lamp only");
        let mut leaf = instances[gate.slot as usize];
        leaf.model =
            (Mat4::from_cols_array_2d(&leaf.model) * Mat4::from_rotation_z(1.2)).to_cols_array_2d();
        l.stage(gate.slot, &leaf);
        assert_eq!(l.take_uniform().unwrap().header[0], 2, "open: with spill");
    }

    /// Low/Medium: at most 8 lights, the brightest lamps first; spills go first when
    /// lights are short.
    #[test]
    fn the_cap_keeps_the_brightest_lamps() {
        let mut house = from_ron_str(TWO_ROOMS).unwrap();
        let objs = &mut house.floors[0].objects;
        objs.clear();
        for i in 0..12 {
            objs.push(lamp(
                LampKind::TableLamp,
                (0.5 + 0.25 * i as f32, 2.0, 0.75),
            ));
        }
        let (objects, s) = sources_of(&house);
        let mut instances = objects.instances.clone();
        for (i, src) in s.iter().filter(|s| !s.spill).enumerate() {
            instances[src.slot as usize].emissive = [1.0, 1.0, 1.0, 0.05 + 0.05 * i as f32];
        }
        let mut l = LampLights::new();
        l.set_max(8);
        l.set(&s, &instances);
        let u = *l.take_uniform().unwrap();
        assert_eq!(u.header[0], 8);
        let weakest_kept = u.lights[..8]
            .iter()
            .map(|g| g.color_inner[0])
            .fold(f32::MAX, f32::min);
        // the four dimmest lamps (0.05 … 0.20) are out
        assert!(weakest_kept > 0.2 * 0.9 * 0.99, "{weakest_kept}");
        assert_eq!(u.range_of(1), (0, 8), "all in the west room");
        l.set_max(32);
        let all = s.len() as u32;
        assert!(all > 12, "with spills");
        assert_eq!(l.take_uniform().unwrap().header[0], all.min(32));
    }

    /// Lamp light is uploaded only when it changes: staging the same state again leaves
    /// it clean.
    #[test]
    fn unchanged_state_is_not_uploaded_again() {
        let house = from_ron_str(TWO_ROOMS).unwrap();
        let (objects, s) = sources_of(&house);
        let mut l = LampLights::new();
        l.set(&s, &objects.instances);
        l.take_uniform();
        let same = objects.instances[s[0].slot as usize];
        l.stage(s[0].slot, &same);
        assert!(!l.is_dirty());
        // an unrelated slot
        l.stage(9999, &same);
        assert!(!l.is_dirty());
    }

    /// Review M1: opening ids are unique per floor, not house-wide; on a two-floor house
    /// with the same door id on both floors, each floor's spill gates on its own leaf.
    #[test]
    fn multi_floor_doors_with_same_id_gate_on_their_own_floor_leaf() {
        let mut house = from_ron_str(TWO_ROOMS).unwrap();
        house.floors[0].walls[6].openings[0].contact =
            Some(floorlight_house::Entity("binary_sensor.door_eg".into()));
        let mut upper = house.floors[0].clone();
        upper.id = "og".into();
        upper.name = "Upper".into();
        upper.elevation = 3.0;
        upper.walls[6].openings[0].contact =
            Some(floorlight_house::Entity("binary_sensor.door_og".into()));
        upper.objects[0].id = "ceiling_og".into();
        house.floors.push(upper);
        let (_, s) = sources_of(&house);
        let gates: Vec<u32> = s
            .iter()
            .filter(|x| x.spill)
            .map(|x| x.gate.expect("gated").slot)
            .collect();
        assert_eq!(gates.len(), 2);
        assert_ne!(gates[0], gates[1], "each floor gates on its own leaf");
    }

    /// Review M2: a line light (LED strip) spills from its closest segment point to the
    /// doorway, even when `pos` (its far endpoint) is beyond `range`.
    #[test]
    fn strip_spill_uses_closest_point_to_doorway() {
        let mut house = from_ron_str(TWO_ROOMS).unwrap();
        // strip starts at x = 0.2 (far from doorway at x = 4.0) and runs to x = 3.5 (0.5 m from door)
        let mut o = lamp(LampKind::LedStrip, (0.2, 2.5, 2.0));
        o.points = vec![(0.2, 2.5), (3.5, 2.5)];
        house.floors[0].objects = vec![o];
        let (_, s) = sources_of(&house);
        assert!(
            s.iter().any(|x| x.spill),
            "strip reaching near the door spills even though its start is > range away"
        );
    }
}
