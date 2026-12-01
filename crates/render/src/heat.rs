//! The heatmap's per-floor scalar field (P4.1.4), CPU side and wasm-clean.
//!
//! One `Rg8Unorm` layer per floor, at most [`HEAT_MAX_TEXELS`] texels on the house's
//! longest side: R is the room's value normalised to the scale, G the coverage (255 inside
//! a room that has a value, 0 elsewhere). The floor faces sample it and mix a colour ramp
//! into the floor colour by the coverage.

use std::collections::BTreeMap;

use floorlight_house::{House, NodeId, Room};
use glam::{Vec2, Vec3};

/// Texels on the house's longest side.
pub const HEAT_MAX_TEXELS: u32 = 512;
/// Layers (floors) the field holds; floors above get no tint.
pub const HEAT_MAX_LAYERS: usize = 8;
/// The dashed room outline sits this far above its floor (D31).
pub const OUTLINE_LIFT_M: f32 = 0.01;

/// What the heatmap shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HeatValue {
    Temperature,
    Humidity,
    Co2,
}

impl HeatValue {
    /// The fixed scale (min, max): 16–28 °C, 30–70 %, 400–1600 ppm.
    pub fn scale(self) -> (f32, f32) {
        match self {
            Self::Temperature => (16.0, 28.0),
            Self::Humidity => (30.0, 70.0),
            Self::Co2 => (400.0, 1600.0),
        }
    }

    /// The `config.toml` / `localStorage` spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Temperature => "temperature",
            Self::Humidity => "humidity",
            Self::Co2 => "co2",
        }
    }

    /// The inverse of [`HeatValue::as_str`].
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "temperature" => Some(Self::Temperature),
            "humidity" => Some(Self::Humidity),
            "co2" => Some(Self::Co2),
            _ => None,
        }
    }
}

/// The scalar field of every floor.
#[derive(Clone, Debug, PartialEq)]
pub struct HeatField {
    origin: Vec2,
    texel: f32,
    size: (u32, u32),
    layers: Vec<Vec<[u8; 2]>>,
    dirty: Vec<bool>,
    /// The dashed room outline (D31): `(floor, a, b)` per boundary edge.
    outline: Vec<(usize, Vec3, Vec3)>,
    outline_dirty: bool,
}

impl HeatField {
    /// An empty (uncovered) field over the house's walls: one texel is the longest side
    /// divided by [`HEAT_MAX_TEXELS`].
    pub fn for_house(house: &House) -> Self {
        let mut lo = Vec2::splat(f32::MAX);
        let mut hi = Vec2::splat(f32::MIN);
        for f in &house.floors {
            for &(x, y) in f.nodes.values() {
                lo = lo.min(Vec2::new(x, y));
                hi = hi.max(Vec2::new(x, y));
            }
        }
        if lo.x > hi.x {
            (lo, hi) = (Vec2::ZERO, Vec2::ONE);
        }
        let extent = (hi - lo).max(Vec2::splat(0.01));
        let texel = extent.x.max(extent.y) / HEAT_MAX_TEXELS as f32;
        let w = ((extent.x / texel).ceil() as u32).clamp(1, HEAT_MAX_TEXELS);
        let h = ((extent.y / texel).ceil() as u32).clamp(1, HEAT_MAX_TEXELS);
        let n = house.floors.len().clamp(1, HEAT_MAX_LAYERS);
        let mut outline = Vec::new();
        for (fi, f) in house.floors.iter().enumerate().take(HEAT_MAX_LAYERS) {
            let z = f.elevation + OUTLINE_LIFT_M;
            for r in &f.rooms {
                let pts: Vec<Vec3> = r
                    .boundary
                    .iter()
                    .filter_map(|n| f.nodes.get(n).map(|&(x, y)| Vec3::new(x, y, z)))
                    .collect();
                if pts.len() < 3 {
                    continue;
                }
                for i in 0..pts.len() {
                    let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                    // an edge two rooms share is drawn once (both dash phases would
                    // overlap into a solid line)
                    let shared = outline
                        .iter()
                        .any(|&(g, p, q)| g == fi && ((p == a && q == b) || (p == b && q == a)));
                    if !shared {
                        outline.push((fi, a, b));
                    }
                }
            }
        }
        Self {
            origin: lo,
            texel,
            size: (w, h),
            layers: vec![vec![[0, 0]; (w * h) as usize]; n],
            dirty: vec![true; n],
            outline,
            outline_dirty: true,
        }
    }

    /// The dashed room outline: `(floor, a, b)` per room boundary edge (D31).
    pub fn outline(&self) -> &[(usize, Vec3, Vec3)] {
        &self.outline
    }

    /// Whether the outline needs uploading; clears the flag.
    pub fn take_outline_dirty(&mut self) -> bool {
        std::mem::take(&mut self.outline_dirty)
    }

    /// Texels (width, height).
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn layer_count(&self) -> usize {
        self.layers.len()
    }

    /// The world x/y of texel (0, 0)'s corner.
    pub fn origin(&self) -> Vec2 {
        self.origin
    }

    /// The world size the texture covers.
    pub fn extent(&self) -> Vec2 {
        Vec2::new(self.size.0 as f32, self.size.1 as f32) * self.texel
    }

    /// The texels of one layer, row by row.
    pub fn layer(&self, i: usize) -> &[[u8; 2]] {
        &self.layers[i]
    }

    /// Sets a room's texels: `value` normalised to `scale` and clamped, or uncovered for
    /// `None` (no sensor, or a state that is not a number).
    pub fn set_room(
        &mut self,
        floor: usize,
        room: &Room,
        nodes: &BTreeMap<NodeId, (f32, f32)>,
        value: Option<f32>,
        scale: (f32, f32),
    ) {
        let Some(layer) = self.layers.get_mut(floor) else {
            return;
        };
        let pts: Vec<Vec2> = room
            .boundary
            .iter()
            .filter_map(|n| nodes.get(n).map(|&q| Vec2::from(q)))
            .collect();
        if pts.len() < 3 {
            return;
        }
        let texel = match value.filter(|v| v.is_finite()) {
            Some(v) => {
                let t = ((v - scale.0) / (scale.1 - scale.0)).clamp(0.0, 1.0);
                [(t * 255.0).round() as u8, 255]
            }
            None => [0, 0],
        };
        let (lo, hi) = pts.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(a, b), &p| (a.min(p), b.max(p)),
        );
        let (w, h) = self.size;
        let to_i = |v: f32, n: u32| (v.max(0.0) as u32).min(n.saturating_sub(1));
        let x0 = to_i(((lo.x - self.origin.x) / self.texel).floor(), w);
        let x1 = to_i(((hi.x - self.origin.x) / self.texel).ceil(), w);
        let y0 = to_i(((lo.y - self.origin.y) / self.texel).floor(), h);
        let y1 = to_i(((hi.y - self.origin.y) / self.texel).ceil(), h);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let c = self.origin + (Vec2::new(x as f32, y as f32) + 0.5) * self.texel;
                if floorlight_house::rooms::contains(&pts, c) {
                    layer[(y * w + x) as usize] = texel;
                }
            }
        }
        self.dirty[floor] = true;
    }

    /// Clears every layer (the value choice changed).
    pub fn clear(&mut self) {
        for (l, d) in self.layers.iter_mut().zip(&mut self.dirty) {
            l.fill([0, 0]);
            *d = true;
        }
    }

    /// Appends the layers changed since the last call and forgets them.
    pub fn take_dirty_layers(&mut self, out: &mut Vec<u32>) {
        for (i, d) in self.dirty.iter_mut().enumerate() {
            if std::mem::take(d) {
                out.push(i as u32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use floorlight_house::from_ron_str;

    fn minimal() -> House {
        from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap()
    }

    /// D31: the dashed outline holds every room's boundary, closed, just above its floor;
    /// it is dirty once per new field.
    #[test]
    fn outline_has_every_room_edge() {
        let house = minimal();
        let mut field = HeatField::for_house(&house);
        let f = &house.floors[0];
        let edges: usize = f.rooms.iter().map(|r| r.boundary.len()).sum();
        assert_eq!(field.outline().len(), edges);
        for (floor, a, b) in field.outline() {
            assert_eq!(*floor, 0);
            assert!((a.z - f.elevation - OUTLINE_LIFT_M).abs() < 1e-6);
            assert!(a != b);
        }
        assert!(field.take_outline_dirty());
        assert!(!field.take_outline_dirty());
    }

    /// A wall-less edge two rooms share is drawn once, so its dashes stay dashes.
    #[test]
    fn outline_shares_room_edges_once() {
        let mut house = minimal();
        let f = &mut house.floors[0];
        let ids: Vec<_> = f.rooms[0].boundary.clone();
        assert_eq!(ids.len(), 4);
        f.nodes.insert("h1".into(), (2.5, 0.0));
        f.nodes.insert("h2".into(), (2.5, 4.0));
        let mut east = f.rooms[0].clone();
        f.rooms[0].boundary = vec![ids[0].clone(), "h1".into(), "h2".into(), ids[3].clone()];
        east.id = "r2".into();
        east.boundary = vec!["h1".into(), ids[1].clone(), ids[2].clone(), "h2".into()];
        f.rooms.push(east);
        let field = HeatField::for_house(&house);
        assert_eq!(field.outline().len(), 7, "8 room edges, one shared");
    }

    fn rect_house(w: f32, h: f32) -> House {
        let mut house = minimal();
        let f = &mut house.floors[0];
        let pts = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)];
        for (i, (_, p)) in f.nodes.iter_mut().enumerate() {
            *p = pts[i % 4];
        }
        house
    }

    #[test]
    fn field_is_bounded() {
        let f = HeatField::for_house(&rect_house(60.0, 10.0));
        assert_eq!(f.size(), (512, 86));
        let f = HeatField::for_house(&rect_house(3.0, 3.0));
        let (w, h) = f.size();
        assert!(w <= 512 && h <= 512);
        assert!(
            f.extent().x / w as f32 <= 0.1,
            "at least one texel per 0.1 m"
        );
    }

    #[test]
    fn unavailable_room_is_uncovered() {
        let house = minimal();
        let mut f = HeatField::for_house(&house);
        let floor = &house.floors[0];
        f.set_room(0, &floor.rooms[0], &floor.nodes, Some(22.0), (16.0, 28.0));
        assert!(f.layer(0).iter().any(|t| t[1] == 255));
        f.set_room(0, &floor.rooms[0], &floor.nodes, None, (16.0, 28.0));
        assert!(f.layer(0).iter().all(|t| t[1] == 0));
        f.set_room(
            0,
            &floor.rooms[0],
            &floor.nodes,
            Some(f32::NAN),
            (16.0, 28.0),
        );
        assert!(f.layer(0).iter().all(|t| t[1] == 0), "NaN is not a value");
    }

    #[test]
    fn values_clamp_to_the_scale() {
        let house = minimal();
        let floor = &house.floors[0];
        let mut f = HeatField::for_house(&house);
        let covered = |f: &HeatField| *f.layer(0).iter().find(|t| t[1] == 255).unwrap();
        f.set_room(0, &floor.rooms[0], &floor.nodes, Some(10.0), (16.0, 28.0));
        assert_eq!(covered(&f), [0, 255]);
        f.set_room(0, &floor.rooms[0], &floor.nodes, Some(40.0), (16.0, 28.0));
        assert_eq!(covered(&f), [255, 255]);
        f.set_room(0, &floor.rooms[0], &floor.nodes, Some(22.0), (16.0, 28.0));
        assert_eq!(covered(&f), [128, 255]);
    }

    #[test]
    fn dirty_layers_are_taken_once() {
        let house = minimal();
        let floor = &house.floors[0];
        let mut f = HeatField::for_house(&house);
        let mut out = Vec::new();
        f.take_dirty_layers(&mut out);
        assert_eq!(out, [0], "a new field uploads everything");
        out.clear();
        f.take_dirty_layers(&mut out);
        assert!(out.is_empty());
        f.set_room(0, &floor.rooms[0], &floor.nodes, Some(20.0), (16.0, 28.0));
        f.take_dirty_layers(&mut out);
        assert_eq!(out, [0]);
    }

    #[test]
    fn value_names_round_trip() {
        for v in [HeatValue::Temperature, HeatValue::Humidity, HeatValue::Co2] {
            assert_eq!(HeatValue::parse(v.as_str()), Some(v));
        }
        assert_eq!(HeatValue::Co2.scale(), (400.0, 1600.0));
    }
}
