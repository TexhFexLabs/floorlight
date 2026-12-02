//! Wall cutaway and floor views (P2.3.1, P2.3.2, ADR 0018): pure maths that turns the
//! camera and the view mode into per-slot states for the slot texture.

use std::ops::Range;

use glam::{Vec2, Vec3};

use crate::slots::SlotLayout;

/// Lowered walls keep this much height (metres).
pub const PLINTH_M: f32 = 0.30;
/// A wall is lowered when its outward normal faces the camera more than this. −0.1 drops a
/// wall inside about ±96° of its normal, a ≈ 190° arc (ADR 0044; tuned at preview 6).
pub const CUTAWAY_DOT: f32 = -0.1;
/// Cutaway animation length.
pub const CUTAWAY_MS: u32 = 250;

/// Cutaway toggle: automatic, or every wall high or low.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WallMode {
    #[default]
    Auto,
    AllHigh,
    AllLow,
}

/// What the cutaway needs to know about a wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallInfo {
    pub slot: u32,
    /// Index of its floor.
    pub floor: usize,
    /// Midpoint of the centre line (floor x/y).
    pub centre: Vec2,
    /// Unit normal pointing away from the floor's centroid.
    pub outward: Vec2,
    pub base_z: f32,
    pub top_z: f32,
}

/// The absolute z cap of every wall (`top_z` = high, `base_z + PLINTH_M` = low) for the
/// camera eye and mode. Reuses `out`.
pub fn cutaway_targets(walls: &[WallInfo], eye: Vec3, mode: WallMode, out: &mut Vec<f32>) {
    out.clear();
    out.extend(walls.iter().map(|w| {
        let low = match mode {
            WallMode::AllHigh => false,
            WallMode::AllLow => true,
            WallMode::Auto => {
                let to_eye = eye.truncate() - w.centre;
                to_eye.length_squared() > 1e-6 && w.outward.dot(to_eye.normalize()) > CUTAWAY_DOT
            }
        };
        if low { w.base_z + PLINTH_M } else { w.top_z }
    }));
}

/// The walls of every floor, in slot order.
pub fn wall_infos(house: &floorlight_house::House, layout: &SlotLayout) -> Vec<WallInfo> {
    let mut out = Vec::new();
    for (fi, f) in house.floors.iter().enumerate() {
        let n = f.nodes.len().max(1) as f32;
        let centroid = f
            .nodes
            .values()
            .fold(Vec2::ZERO, |acc, &p| acc + Vec2::from(p))
            / n;
        let rooms: Vec<Vec<Vec2>> = f
            .rooms
            .iter()
            .map(|r| {
                r.boundary
                    .iter()
                    .filter_map(|n| f.nodes.get(n).map(|&q| Vec2::from(q)))
                    .collect()
            })
            .collect();
        for (wi, w) in f.walls.iter().enumerate() {
            let (Some(&a), Some(&b)) = (f.nodes.get(&w.from), f.nodes.get(&w.to)) else {
                continue;
            };
            let (a, b) = (Vec2::from(a), Vec2::from(b));
            let centre = (a + b) / 2.0;
            let mut n = (b - a).perp().normalize_or_zero();
            // the outside is where a point just off the wall lies in no room (correct on L
            // and U shapes); without rooms, away from the node centroid (review M4)
            let probe = |side: Vec2| {
                let p = centre + side * (w.thickness / 2.0 + 0.05);
                rooms
                    .iter()
                    .any(|r| floorlight_house::rooms::contains(r, p))
            };
            match (probe(n), probe(-n)) {
                (true, false) => n = -n,
                (false, true) => {}
                _ => {
                    if n.dot(centre - centroid) < 0.0 {
                        n = -n;
                    }
                }
            }
            out.push(WallInfo {
                slot: layout.wall_slot(fi, wi as u32),
                floor: fi,
                centre,
                outward: n,
                base_z: f.elevation,
                top_z: f.elevation + f.wall_height(w),
            });
        }
    }
    out
}

/// In "All floors" floor *i* sits `i ×` this above its elevation, so the eye can look
/// between the floors (ADR 0044; tuned at preview 6).
pub const ALL_FLOORS_GAP_M: f32 = 0.5;
/// A marker under a higher floor's visible slab is drawn at this alpha (ADR 0044)...
pub const HIDDEN_ALPHA: f32 = 0.35;
/// ...and this scale.
pub const HIDDEN_SCALE: f32 = 0.85;

/// One room polygon of a floor's slab: `pts` index [`Slabs::pts`].
#[derive(Clone, Debug, PartialEq)]
pub struct SlabPoly {
    pub floor: usize,
    /// The slab's z before the view's lift (the floor's elevation).
    pub z: f32,
    pub pts: Range<u32>,
}

/// The slabs of every floor as room polygons in one shared point buffer, built when the
/// house changes; [`Slabs::occluded`] then answers "is this marker under a higher floor"
/// with no allocation (ADR 0044, D28).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slabs {
    pub polys: Vec<SlabPoly>,
    pub pts: Vec<Vec2>,
}

impl Slabs {
    /// Every room of `house`, as its floor's slab.
    pub fn from_house(house: &floorlight_house::House) -> Self {
        let mut s = Self::default();
        for (fi, f) in house.floors.iter().enumerate() {
            for r in &f.rooms {
                let start = s.pts.len() as u32;
                s.pts.extend(
                    r.boundary
                        .iter()
                        .filter_map(|n| f.nodes.get(n).map(|&q| Vec2::from(q))),
                );
                let end = s.pts.len() as u32;
                if end - start >= 3 {
                    s.polys.push(SlabPoly {
                        floor: fi,
                        z: f.elevation,
                        pts: start..end,
                    });
                } else {
                    s.pts.truncate(start as usize);
                }
            }
        }
        s
    }

    /// Adds one room polygon (tests and custom builds).
    pub fn push_room(&mut self, floor: usize, z: f32, pts: &[[f32; 2]]) {
        let start = self.pts.len() as u32;
        self.pts.extend(pts.iter().map(|&p| Vec2::from(p)));
        self.polys.push(SlabPoly {
            floor,
            z,
            pts: start..self.pts.len() as u32,
        });
    }

    /// Whether the segment from `eye` to `anchor` (a marker on `anchor_floor`, lifted
    /// already) passes through the slab of a visible higher floor, at its lifted z.
    pub fn occluded(
        &self,
        eye: Vec3,
        anchor: Vec3,
        anchor_floor: usize,
        lifts: &[FloorVisual],
    ) -> bool {
        let dz = anchor.z - eye.z;
        if dz.abs() < 1e-6 {
            return false;
        }
        self.polys.iter().any(|p| {
            if p.floor <= anchor_floor {
                return false;
            }
            let Some(v) = lifts.get(p.floor) else {
                return false;
            };
            if !v.visible {
                return false;
            }
            let t = (p.z + v.z_offset - eye.z) / dz;
            if !(t > 0.0 && t < 1.0) {
                return false;
            }
            let hit = eye.lerp(anchor, t).truncate();
            floorlight_house::rooms::contains(
                &self.pts[p.pts.start as usize..p.pts.end as usize],
                hit,
            )
        })
    }
}

/// Floors below the active one are dimmed to this.
pub const BELOW_DIM: f32 = 0.25;
/// In the exploded view each floor sits this many times its height above the last.
pub const EXPLODED_GAP: f32 = 1.5;
/// Floor switch animation length.
pub const FLOOR_SWITCH_MS: u32 = 300;

/// Which floors show, and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloorView {
    /// The active floor (`None` = all floors, lifted apart by [`ALL_FLOORS_GAP_M`]); floors
    /// below dimmed, above hidden.
    Normal { active: Option<usize> },
    /// All floors stacked with gaps; walls low.
    Exploded,
}

impl Default for FloorView {
    fn default() -> Self {
        Self::Normal { active: None }
    }
}

/// Which overlays a view shows (phase 4 overlays read it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayFilter {
    All,
    ImportantOnly,
}

impl FloorView {
    /// The exploded view forces walls low (ADR 0018).
    pub fn wall_mode(self, chosen: WallMode) -> WallMode {
        match self {
            Self::Exploded => WallMode::AllLow,
            Self::Normal { .. } => chosen,
        }
    }

    pub fn overlays(self) -> OverlayFilter {
        match self {
            Self::Exploded => OverlayFilter::ImportantOnly,
            Self::Normal { .. } => OverlayFilter::All,
        }
    }
}

/// Whether roofs show (P7.6.1): only with the user's toggle on and every wall high, so the
/// cutaway, "all low" and the exploded view always let the user look in.
pub fn roofs_shown(view: FloorView, chosen: WallMode, toggle: bool) -> bool {
    toggle && view.wall_mode(chosen) == WallMode::AllHigh
}

/// How one floor is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloorVisual {
    pub visible: bool,
    pub dim: f32,
    pub z_offset: f32,
}

impl FloorVisual {
    pub const NORMAL: Self = Self {
        visible: true,
        dim: 1.0,
        z_offset: 0.0,
    };
}

/// The visual of every floor (`(elevation, height)` in floor order) in a view.
pub fn floor_states(floors: &[(f32, f32)], view: FloorView) -> Vec<FloorVisual> {
    let mut out = Vec::with_capacity(floors.len());
    floor_states_into(floors, view, &mut out);
    out
}

/// [`floor_states`] into a reused vector.
pub fn floor_states_into(floors: &[(f32, f32)], view: FloorView, out: &mut Vec<FloorVisual>) {
    out.clear();
    match view {
        FloorView::Normal { active: None } => {
            out.extend((0..floors.len()).map(|i| FloorVisual {
                z_offset: i as f32 * ALL_FLOORS_GAP_M,
                ..FloorVisual::NORMAL
            }));
        }
        FloorView::Normal { active: Some(a) } => {
            out.extend((0..floors.len()).map(|i| FloorVisual {
                visible: i <= a,
                dim: if i < a { BELOW_DIM } else { 1.0 },
                z_offset: 0.0,
            }));
        }
        FloorView::Exploded => {
            let mut offset = 0.0;
            for &(_, h) in floors {
                out.push(FloorVisual {
                    z_offset: offset,
                    ..FloorVisual::NORMAL
                });
                offset += (EXPLODED_GAP - 1.0) * h;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 5 × 4 room, walls south, east, north, west.
    fn room() -> Vec<WallInfo> {
        [
            (Vec2::new(2.5, 0.0), Vec2::NEG_Y),
            (Vec2::new(5.0, 2.0), Vec2::X),
            (Vec2::new(2.5, 4.0), Vec2::Y),
            (Vec2::new(0.0, 2.0), Vec2::NEG_X),
        ]
        .iter()
        .enumerate()
        .map(|(i, &(c, n))| WallInfo {
            slot: i as u32,
            floor: 0,
            centre: c,
            outward: n,
            base_z: 0.0,
            top_z: 2.6,
        })
        .collect()
    }

    fn low(caps: &[f32]) -> Vec<usize> {
        caps.iter()
            .enumerate()
            .filter(|(_, c)| (**c - PLINTH_M).abs() < 1e-6)
            .map(|(i, _)| i)
            .collect()
    }

    #[test]
    fn auto_lowers_camera_facing_walls() {
        let mut caps = Vec::new();
        cutaway_targets(
            &room(),
            Vec3::new(12.0, 2.0, 5.0),
            WallMode::Auto,
            &mut caps,
        );
        assert_eq!(low(&caps), [1], "only the +X wall faces the camera");
        assert_eq!(caps[0], 2.6, "the others stay up");
        cutaway_targets(
            &room(),
            Vec3::new(2.5, -9.0, 5.0),
            WallMode::Auto,
            &mut caps,
        );
        assert_eq!(low(&caps), [0]);
        // straight above the room: nothing faces the camera
        cutaway_targets(
            &room(),
            Vec3::new(2.5, 2.0, 20.0),
            WallMode::Auto,
            &mut caps,
        );
        assert!(low(&caps).is_empty());
    }

    /// One wall at the origin facing +X; the eye sits 10 m away at `deg` from that normal.
    fn wall_low_at(deg: f32) -> bool {
        let wall = [WallInfo {
            slot: 0,
            floor: 0,
            centre: Vec2::ZERO,
            outward: Vec2::X,
            base_z: 0.0,
            top_z: 2.6,
        }];
        let a = deg.to_radians();
        let eye = Vec3::new(10.0 * a.cos(), 10.0 * a.sin(), 5.0);
        let mut caps = Vec::new();
        cutaway_targets(&wall, eye, WallMode::Auto, &mut caps);
        !low(&caps).is_empty()
    }

    #[test]
    fn cutaway_dot_lowers_wider_arc() {
        // ADR 0044: a wall drops inside about ±96° of its outward normal.
        assert!(wall_low_at(0.0));
        assert!(wall_low_at(80.0));
        assert!(wall_low_at(90.0), "a wall side-on to the eye drops");
        assert!(wall_low_at(-90.0));
        assert!(!wall_low_at(110.0), "a wall turned away stays up");
        assert!(!wall_low_at(180.0));
    }

    #[test]
    fn all_high_all_low() {
        let mut caps = Vec::new();
        cutaway_targets(
            &room(),
            Vec3::new(12.0, 2.0, 5.0),
            WallMode::AllHigh,
            &mut caps,
        );
        assert!(caps.iter().all(|&c| c == 2.6));
        cutaway_targets(
            &room(),
            Vec3::new(12.0, 2.0, 5.0),
            WallMode::AllLow,
            &mut caps,
        );
        assert_eq!(low(&caps), [0, 1, 2, 3]);
    }

    const FLOORS: [(f32, f32); 3] = [(0.0, 2.6), (2.6, 2.5), (5.1, 2.5)];

    #[test]
    fn floor_states_normal() {
        let s = floor_states(&FLOORS, FloorView::Normal { active: Some(1) });
        assert_eq!(
            s[0],
            FloorVisual {
                visible: true,
                dim: BELOW_DIM,
                z_offset: 0.0
            }
        );
        assert_eq!(
            s[1],
            FloorVisual {
                visible: true,
                dim: 1.0,
                z_offset: 0.0
            }
        );
        assert!(!s[2].visible, "floors above are hidden");
        assert_eq!(BELOW_DIM, 0.25);
        // "all floors": everything as it is
        let all = floor_states(&FLOORS, FloorView::Normal { active: None });
        assert!(all.iter().all(|f| f.visible && f.dim == 1.0));
    }

    #[test]
    fn all_floors_are_lifted() {
        // ADR 0044: in "All" floor i sits i × the gap above its elevation
        let all = floor_states(&FLOORS, FloorView::Normal { active: None });
        for (i, f) in all.iter().enumerate() {
            assert!(
                (f.z_offset - i as f32 * ALL_FLOORS_GAP_M).abs() < 1e-6,
                "{i}: {f:?}"
            );
        }
        // one floor active: real elevations
        let one = floor_states(&FLOORS, FloorView::Normal { active: Some(2) });
        assert!(one.iter().all(|f| f.z_offset == 0.0));
    }

    /// Two floors: the ground floor 0..10 × 0..10, the upper floor one room 0..5 × 0..10
    /// at 2.6 m.
    fn two_slabs() -> Slabs {
        let mut s = Slabs::default();
        s.push_room(
            0,
            0.0,
            &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
        );
        s.push_room(1, 2.6, &[[0.0, 0.0], [5.0, 0.0], [5.0, 10.0], [0.0, 10.0]]);
        s
    }

    #[test]
    fn marker_under_upper_slab_is_hidden() {
        let slabs = two_slabs();
        let lifts = floor_states(
            &[(0.0, 2.6), (2.6, 2.6)],
            FloorView::Normal { active: None },
        );
        // straight above a ground-floor marker under the upper room
        let anchor = Vec3::new(2.5, 5.0, 1.0);
        assert!(slabs.occluded(Vec3::new(2.5, 5.0, 20.0), anchor, 0, &lifts));
        // seen at an angle through the slab
        assert!(slabs.occluded(Vec3::new(-6.0, 5.0, 12.0), anchor, 0, &lifts));
        // a marker on the upper floor itself is never hidden by its own slab
        let up = Vec3::new(2.5, 5.0, 3.6 + ALL_FLOORS_GAP_M);
        assert!(!slabs.occluded(Vec3::new(2.5, 5.0, 20.0), up, 1, &lifts));
        // the upper floor hidden (one floor active): nothing covers the ground floor
        let one = floor_states(
            &[(0.0, 2.6), (2.6, 2.6)],
            FloorView::Normal { active: Some(0) },
        );
        assert!(!slabs.occluded(Vec3::new(2.5, 5.0, 20.0), anchor, 0, &one));
    }

    #[test]
    fn marker_beside_upper_slab_is_not() {
        let slabs = two_slabs();
        let lifts = floor_states(
            &[(0.0, 2.6), (2.6, 2.6)],
            FloorView::Normal { active: None },
        );
        // the ground-floor marker in the open half, seen from above
        let anchor = Vec3::new(7.5, 5.0, 1.0);
        assert!(!slabs.occluded(Vec3::new(7.5, 5.0, 20.0), anchor, 0, &lifts));
        // seen from below the slab (eye under the upper floor): no crossing
        assert!(!slabs.occluded(
            Vec3::new(2.5, 5.0, 1.5),
            Vec3::new(2.0, 5.0, 1.0),
            0,
            &lifts
        ));
        // the gap counts: in the exploded view the ray passes over the lifted slab's edge
        let exploded = floor_states(&[(0.0, 2.6), (2.6, 2.6)], FloorView::Exploded);
        let eye = Vec3::new(9.0, 5.0, 4.0);
        let edge = Vec3::new(5.5, 5.0, 1.0);
        assert!(!slabs.occluded(eye, edge, 0, &exploded));
    }

    #[test]
    fn floor_states_exploded() {
        let s = floor_states(&FLOORS, FloorView::Exploded);
        let offsets: Vec<f32> = s.iter().map(|f| f.z_offset).collect();
        assert!((offsets[0] - 0.0).abs() < 1e-5);
        assert!((offsets[1] - 1.3).abs() < 1e-5, "{offsets:?}");
        assert!((offsets[2] - 2.55).abs() < 1e-5, "{offsets:?}");
        assert!(s.iter().all(|f| f.visible && f.dim == 1.0));
        assert_eq!(EXPLODED_GAP, 1.5);
    }

    #[test]
    fn exploded_forces_walls_low_and_filters_overlays() {
        assert_eq!(
            FloorView::Exploded.wall_mode(WallMode::AllHigh),
            WallMode::AllLow
        );
        let normal = FloorView::Normal { active: None };
        assert_eq!(normal.wall_mode(WallMode::Auto), WallMode::Auto);
        assert_eq!(FloorView::Exploded.overlays(), OverlayFilter::ImportantOnly);
        assert_eq!(normal.overlays(), OverlayFilter::All);
    }

    #[test]
    fn roofs_show_only_with_all_walls_high() {
        let normal = FloorView::Normal { active: None };
        assert!(roofs_shown(normal, WallMode::AllHigh, true));
        assert!(!roofs_shown(normal, WallMode::AllHigh, false), "toggle off");
        assert!(!roofs_shown(normal, WallMode::Auto, true), "cutaway");
        assert!(!roofs_shown(normal, WallMode::AllLow, true));
        assert!(!roofs_shown(FloorView::Exploded, WallMode::AllHigh, true));
    }

    /// Phase 2 review M4: on an L-shaped room the node centroid lies outside the room, so
    /// the outward side comes from the room itself.
    #[test]
    fn outward_comes_from_the_room_on_l_shapes() {
        use floorlight_house::*;
        let text = r#"House(schema: 1, name: "L", north_deg: 0.0, floors: [Floor(id: "eg", name: "eg", elevation: 0.0, height: 2.5,
            nodes: {"a": (0.0, 0.0), "b": (6.0, 0.0), "c": (6.0, 2.0), "d": (2.0, 2.0), "e": (2.0, 6.0), "g": (0.0, 6.0)},
            walls: [
              Wall(id: "ab", from: "a", to: "b", thickness: 0.2),
              Wall(id: "bc", from: "b", to: "c", thickness: 0.2),
              Wall(id: "cd", from: "c", to: "d", thickness: 0.2),
              Wall(id: "de", from: "d", to: "e", thickness: 0.2),
              Wall(id: "eg", from: "e", to: "g", thickness: 0.2),
              Wall(id: "ga", from: "g", to: "a", thickness: 0.2),
            ],
            rooms: [Room(id: "r1", name: "L", boundary: ["a", "b", "c", "d", "e", "g"])])])"#;
        let h = from_ron_str(text).unwrap();
        let geo = build_geometry(&h).unwrap();
        let infos = wall_infos(&h, &SlotLayout::of(&geo));
        // cd runs along y = 2 above the long arm: outside is +y (the notch)
        assert!(
            infos[2].outward.distance(Vec2::Y) < 1e-5,
            "{:?}",
            infos[2].outward
        );
        // de runs along x = 2: outside is +x (the notch)
        assert!(
            infos[3].outward.distance(Vec2::X) < 1e-5,
            "{:?}",
            infos[3].outward
        );
        assert!(infos[0].outward.distance(Vec2::NEG_Y) < 1e-5);
    }

    #[test]
    fn wall_infos_point_away_from_the_floor() {
        let h =
            floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
                .unwrap();
        let geo = floorlight_house::build_geometry(&h).unwrap();
        let layout = SlotLayout::of(&geo);
        let infos = wall_infos(&h, &layout);
        assert_eq!(infos.len(), 4);
        // w1 runs along y = 0, the room is at +y: outward is -y
        assert!(infos[0].outward.distance(Vec2::NEG_Y) < 1e-5);
        assert_eq!(infos[0].slot, layout.wall_slot(0, 0));
        assert_eq!((infos[0].base_z, infos[0].top_z), (0.0, 2.6));
    }
}
