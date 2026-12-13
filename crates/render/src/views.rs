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
/// Hysteresis below [`CUTAWAY_DOT`]: a high chain drops above `CUTAWAY_DOT` (the arc of
/// ADR 0044), a low one rises only below `CUTAWAY_DOT − H`, so walls never jump while
/// orbiting (ADR 0063).
pub const CUTAWAY_HYSTERESIS: f32 = 0.16;
/// An interior wall blocks the view when the sight line to the focus crosses it this close
/// to its ends (metres): wider while it is low (hysteresis, ADR 0063).
pub const BLOCK_MARGIN_M: (f32, f32) = (0.1, 0.4);
/// An inside wall drops once it hides more than this depth of the floor behind it
/// (metres, measured across the wall; ADR 0075)...
pub const HIDDEN_DEPTH_M: f32 = 1.0;
/// ...and rises again only below this one (hysteresis).
pub const HIDDEN_DEPTH_RISE_M: f32 = 0.7;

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
    /// The collinear wall chain (unique over all floors): one cutaway decision for all its
    /// walls (ADR 0063).
    pub chain: u32,
    /// Rooms on both sides: stays high unless it blocks the view to the focus.
    pub interior: bool,
    /// The centre line's ends.
    pub a: Vec2,
    pub b: Vec2,
}

/// The absolute z cap of every wall (`top_z` = high, `base_z + PLINTH_M` = low) for the
/// camera eye and mode, without memory: no hysteresis and no focus. Reuses `out`. The
/// app uses [`Cutaway`].
pub fn cutaway_targets(walls: &[WallInfo], eye: Vec3, mode: WallMode, out: &mut Vec<f32>) {
    Cutaway::default().targets(walls, eye, eye, mode, out);
}

/// What one chain adds up to in a frame.
#[derive(Clone, Copy, Debug, Default)]
struct ChainSum {
    centre: Vec2,
    len: f32,
    outward: Vec2,
    longest: f32,
    /// Height of the longest wall above its floor.
    height: f32,
    base_z: f32,
    interior: bool,
    blocks: bool,
}

/// The cutaway with memory (ADR 0063): one decision per collinear wall chain, hysteresis
/// on the facing test, and interior chains that drop only when they block the sight line
/// from the eye to the focus. Allocation-free once it has seen the house's chains.
#[derive(Clone, Debug, Default)]
pub struct Cutaway {
    sums: Vec<ChainSum>,
    low: Vec<bool>,
}

impl Cutaway {
    /// Forgets every decision (a new house).
    pub fn reset(&mut self) {
        self.low.clear();
    }

    /// The absolute z cap of every wall for the camera `eye` looking at `focus`. Reuses
    /// `out`.
    pub fn targets(
        &mut self,
        walls: &[WallInfo],
        eye: Vec3,
        focus: Vec3,
        mode: WallMode,
        out: &mut Vec<f32>,
    ) {
        let n = walls
            .iter()
            .map(|w| w.chain as usize + 1)
            .max()
            .unwrap_or(0);
        self.sums.clear();
        self.sums.resize(
            n,
            ChainSum {
                interior: true,
                ..ChainSum::default()
            },
        );
        self.low.resize(n, false);
        for w in walls {
            let s = &mut self.sums[w.chain as usize];
            let len = w.a.distance(w.b).max(1e-3);
            s.centre += w.centre * len;
            s.len += len;
            if len > s.longest {
                s.longest = len;
                s.outward = w.outward;
                s.height = w.top_z - w.base_z;
                s.base_z = w.base_z;
            }
            s.interior &= w.interior;
        }
        if mode == WallMode::Auto {
            for w in walls {
                let c = w.chain as usize;
                if self.sums[c].interior && !self.sums[c].blocks {
                    let margin = if self.low[c] {
                        BLOCK_MARGIN_M.1
                    } else {
                        BLOCK_MARGIN_M.0
                    };
                    self.sums[c].blocks = blocks_sight(w, eye, focus, margin);
                }
            }
        }
        for (c, s) in self.sums.iter().enumerate() {
            let was = self.low[c];
            self.low[c] = match mode {
                WallMode::AllHigh => false,
                WallMode::AllLow => true,
                WallMode::Auto if s.interior => {
                    let centre = s.centre / s.len.max(1e-6);
                    let limit = if was {
                        HIDDEN_DEPTH_RISE_M
                    } else {
                        HIDDEN_DEPTH_M
                    };
                    s.blocks || hidden_depth(s, centre, eye) > limit
                }
                WallMode::Auto => {
                    let centre = s.centre / s.len.max(1e-6);
                    let to_eye = eye.truncate() - centre;
                    let limit = if was {
                        CUTAWAY_DOT - CUTAWAY_HYSTERESIS
                    } else {
                        CUTAWAY_DOT
                    };
                    to_eye.length_squared() > 1e-6 && s.outward.dot(to_eye.normalize()) > limit
                }
            };
        }
        out.clear();
        out.extend(walls.iter().map(|w| {
            if self.low[w.chain as usize] {
                w.base_z + PLINTH_M
            } else {
                w.top_z
            }
        }));
    }
}

/// How deep (metres, across the wall) the floor behind a chain is hidden from `eye`: the
/// eye at height E above the floor and d from the wall's line sees past a wall of height
/// H only from d · H / (E − H) on. Infinite when the eye is not above the wall.
fn hidden_depth(s: &ChainSum, centre: Vec2, eye: Vec3) -> f32 {
    let above = eye.z - s.base_z - s.height;
    if above <= 1e-3 {
        return f32::INFINITY;
    }
    let d = s.outward.dot(eye.truncate() - centre).abs();
    d * s.height / above
}

/// Whether the sight line `eye → focus` passes through the wall (its centre line widened
/// by `margin` at both ends) below the wall's top.
fn blocks_sight(w: &WallInfo, eye: Vec3, focus: Vec3, margin: f32) -> bool {
    let d = (w.b - w.a).normalize_or_zero();
    let (a, b) = (w.a - d * margin, w.b + d * margin);
    let (p, q) = (eye.truncate(), focus.truncate());
    let (r, s) = (q - p, b - a);
    let den = r.perp_dot(s);
    if den.abs() < 1e-9 {
        return false;
    }
    let t = (a - p).perp_dot(s) / den;
    let u = (a - p).perp_dot(r) / den;
    if !(0.0..=1.0).contains(&t) || !(0.0..=1.0).contains(&u) {
        return false;
    }
    let z = eye.z + (focus.z - eye.z) * t;
    z < w.top_z + margin && z > w.base_z
}

/// The walls of every floor, in slot order.
pub fn wall_infos(house: &floorlight_house::House, layout: &SlotLayout) -> Vec<WallInfo> {
    let mut out = Vec::new();
    let mut chain_base = 0;
    for (fi, f) in house.floors.iter().enumerate() {
        let chains = floorlight_house::wall_chains(f);
        let n = f.nodes.len().max(1) as f32;
        let centroid = f
            .nodes
            .values()
            .fold(Vec2::ZERO, |acc, &p| acc + Vec2::from(p))
            / n;
        let rooms: Vec<(bool, Vec<Vec2>)> = f
            .rooms
            .iter()
            .map(|r| {
                let pts = r
                    .boundary
                    .iter()
                    .filter_map(|n| f.nodes.get(n).map(|&q| Vec2::from(q)))
                    .collect();
                (r.outdoor, pts)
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
            let probe_in = |side: Vec2, indoor_only: bool| {
                let p = centre + side * (w.thickness / 2.0 + 0.05);
                rooms.iter().any(|(outdoor, r)| {
                    !(indoor_only && *outdoor) && floorlight_house::rooms::contains(r, p)
                })
            };
            let probe = |side: Vec2| probe_in(side, false);
            let (inside_n, inside_m) = (probe_in(n, true), probe_in(-n, true));
            let interior = inside_n && inside_m;
            // the outside is the side without an indoor room, so a facade on a terrace
            // faces the terrace (ADR 0075); then any room, then the node centroid
            match (inside_n, inside_m, probe(n), probe(-n)) {
                (true, false, ..) | (false, false, true, false) => n = -n,
                (false, true, ..) | (false, false, false, true) => {}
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
                chain: chain_base + chains[wi],
                interior,
                a,
                b,
            });
        }
        chain_base += chains.iter().map(|c| c + 1).max().unwrap_or(0);
    }
    split_mixed_chains(&mut out);
    out
}

/// Splits every collinear chain by kind (ADR 0075): its inside walls form one chain, its
/// facades one per outward side, so a facade never decides for an inside wall on the same
/// line. Chain ids are renumbered densely.
fn split_mixed_chains(walls: &mut [WallInfo]) {
    let mut keys: Vec<(u32, bool, Vec2)> = Vec::new();
    for w in walls.iter_mut() {
        let same = |k: &(u32, bool, Vec2)| {
            k.0 == w.chain && k.1 == w.interior && (w.interior || k.2.dot(w.outward) > 0.5)
        };
        let id = match keys.iter().position(same) {
            Some(i) => i,
            None => {
                keys.push((w.chain, w.interior, w.outward));
                keys.len() - 1
            }
        };
        w.chain = id as u32;
    }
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
            chain: i as u32,
            interior: false,
            a: c - n.perp() * 2.0,
            b: c + n.perp() * 2.0,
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
            chain: 0,
            interior: false,
            a: Vec2::new(0.0, -1.0),
            b: Vec2::new(0.0, 1.0),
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

    fn wall(chain: u32, a: [f32; 2], b: [f32; 2], outward: Vec2, interior: bool) -> WallInfo {
        let (a, b) = (Vec2::from(a), Vec2::from(b));
        WallInfo {
            slot: chain,
            floor: 0,
            centre: (a + b) / 2.0,
            outward,
            base_z: 0.0,
            top_z: 2.6,
            chain,
            interior,
            a,
            b,
        }
    }

    /// ADR 0063: the walls of one collinear chain go low or stay high together; per wall,
    /// the far half of this facade would drop and the near half would not.
    #[test]
    fn collinear_chain_shares_one_decision() {
        let walls = [
            wall(0, [0.0, 0.0], [2.0, 0.0], Vec2::NEG_Y, false),
            wall(0, [4.0, 0.0], [6.0, 0.0], Vec2::NEG_Y, false),
        ];
        let eye = Vec3::new(5.2, 0.05, 5.0);
        // per wall (each its own chain) they disagree
        let mut split = walls;
        split[1].chain = 1;
        let mut caps = Vec::new();
        cutaway_targets(&split, eye, WallMode::Auto, &mut caps);
        assert_ne!(caps[0], caps[1], "per wall: half high, half low");
        let mut cut = Cutaway::default();
        cut.targets(&walls, eye, eye, WallMode::Auto, &mut caps);
        assert_eq!(caps[0], caps[1], "one chain, one decision: {caps:?}");
    }

    #[test]
    fn interior_walls_stay_high_unless_blocking() {
        let walls = [wall(0, [2.0, 0.0], [2.0, 4.0], Vec2::X, true)];
        let mut cut = Cutaway::default();
        let mut caps = Vec::new();
        // the eye looks through the wall at a low angle at the focus behind it: low
        let focus = Vec3::new(0.0, 2.0, 0.5);
        cut.targets(
            &walls,
            Vec3::new(8.0, 2.0, 2.0),
            focus,
            WallMode::Auto,
            &mut caps,
        );
        assert!((caps[0] - PLINTH_M).abs() < 1e-6, "blocks: {caps:?}");
        // seen from high above, the sight line passes over it: high again
        cut.targets(
            &walls,
            Vec3::new(5.0, 2.0, 20.0),
            focus,
            WallMode::Auto,
            &mut caps,
        );
        assert_eq!(caps[0], 2.6);
        // "all low" lowers it
        cut.targets(
            &walls,
            Vec3::new(8.0, 2.0, 20.0),
            focus,
            WallMode::AllLow,
            &mut caps,
        );
        assert!((caps[0] - PLINTH_M).abs() < 1e-6);
    }

    /// Whether the inside wall along x = 2 is low for the eye, the focus on the eye's side.
    fn inside_low(cut: &mut Cutaway, eye: Vec3) -> bool {
        let walls = [wall(0, [2.0, 0.0], [2.0, 4.0], Vec2::X, true)];
        let mut caps = Vec::new();
        let focus = Vec3::new(eye.x.signum() * 3.0 + 2.0, 2.0, 0.0);
        cut.targets(&walls, eye, focus, WallMode::Auto, &mut caps);
        (caps[0] - PLINTH_M).abs() < 1e-6
    }

    /// ADR 0075: an inside wall drops when it hides more than [`HIDDEN_DEPTH_M`] of the
    /// floor behind it, from either side, and stays up when seen along it or from above.
    #[test]
    fn inside_walls_drop_when_they_hide_the_room_behind() {
        let mut cut = Cutaway::default();
        assert!(inside_low(&mut cut, Vec3::new(8.0, 2.0, 6.0)), "across it");
        let mut cut = Cutaway::default();
        assert!(
            inside_low(&mut cut, Vec3::new(-4.0, 2.0, 6.0)),
            "the other side"
        );
        let mut cut = Cutaway::default();
        assert!(!inside_low(&mut cut, Vec3::new(2.3, 12.0, 6.0)), "along it");
        let mut cut = Cutaway::default();
        assert!(
            !inside_low(&mut cut, Vec3::new(5.0, 2.0, 30.0)),
            "from above"
        );
    }

    /// ADR 0075: between the rise and the drop depth an inside wall keeps its state.
    #[test]
    fn inside_walls_do_not_flicker() {
        // hidden depth = d · H / (E − H) with H = 2.6, E = 6: d = 1.2 → 0.92 m
        let band = Vec3::new(3.2, 2.0, 6.0);
        let mut cut = Cutaway::default();
        assert!(!inside_low(&mut cut, band), "starting high: stays high");
        assert!(inside_low(&mut cut, Vec3::new(8.0, 2.0, 6.0)));
        assert!(inside_low(&mut cut, band), "starting low: stays low");
        assert!(!inside_low(&mut cut, Vec3::new(2.5, 2.0, 6.0)), "rises");
    }

    /// The eye 10 m from a wall facing +X whose normal and eye direction have `dot`.
    fn eye_at_dot(dot: f32) -> Vec3 {
        let a = dot.acos();
        Vec3::new(10.0 * a.cos(), 10.0 * a.sin(), 5.0)
    }

    /// ADR 0063: around the threshold a wall keeps its state; it changes only after the
    /// dot passes the hysteresis band.
    #[test]
    fn no_flicker_at_the_threshold() {
        let walls = [wall(0, [0.0, -1.0], [0.0, 1.0], Vec2::X, false)];
        let mut cut = Cutaway::default();
        let mut caps = Vec::new();
        let mut low_at = |dot: f32, cut: &mut Cutaway| {
            let eye = eye_at_dot(dot);
            cut.targets(&walls, eye, eye, WallMode::Auto, &mut caps);
            (caps[0] - PLINTH_M).abs() < 1e-6
        };
        assert!(
            !low_at(-0.15, &mut cut),
            "inside the band, starting high: stays high"
        );
        assert!(
            low_at(-0.05, &mut cut),
            "above the band: drops (ADR 0044's arc)"
        );
        assert!(low_at(-0.15, &mut cut), "back inside the band: stays low");
        assert!(low_at(-0.24, &mut cut));
        assert!(!low_at(-0.3, &mut cut), "below the band: rises");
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

    /// Rooms A (south west), B (south east), C (north west) and an outdoor terrace T
    /// (north east). y = 2 is A|C inside and B's facade towards T; x = 4 is A|B inside
    /// and C's facade towards T.
    fn t_house() -> floorlight_house::House {
        floorlight_house::from_ron_str(r#"House(schema: 1, name: "T", north_deg: 0.0, floors: [Floor(id: "eg", name: "eg", elevation: 0.0, height: 2.5,
            nodes: {"a": (0.0, 0.0), "b": (4.0, 0.0), "c": (8.0, 0.0), "d": (8.0, 2.0), "e": (4.0, 2.0), "f": (4.0, 4.0), "g": (0.0, 4.0), "h": (0.0, 2.0), "t1": (8.0, 4.0)},
            walls: [
              Wall(id: "ab", from: "a", to: "b", thickness: 0.2),
              Wall(id: "bc", from: "b", to: "c", thickness: 0.2),
              Wall(id: "cd", from: "c", to: "d", thickness: 0.2),
              Wall(id: "de", from: "d", to: "e", thickness: 0.2),
              Wall(id: "ef", from: "e", to: "f", thickness: 0.2),
              Wall(id: "fg", from: "f", to: "g", thickness: 0.2),
              Wall(id: "gh", from: "g", to: "h", thickness: 0.2),
              Wall(id: "ha", from: "h", to: "a", thickness: 0.2),
              Wall(id: "he", from: "h", to: "e", thickness: 0.1),
              Wall(id: "be", from: "b", to: "e", thickness: 0.1),
            ],
            rooms: [
              Room(id: "A", name: "A", boundary: ["a", "b", "e", "h"]),
              Room(id: "B", name: "B", boundary: ["b", "c", "d", "e"]),
              Room(id: "C", name: "C", boundary: ["h", "e", "f", "g"]),
              Room(id: "T", name: "T", boundary: ["e", "d", "t1", "f"], outdoor: true),
            ])])"#).unwrap()
    }

    /// ADR 0075: a facade next to a terrace is a facade, its outside is the terrace.
    #[test]
    fn a_facade_on_a_terrace_faces_the_terrace() {
        let h = t_house();
        let geo = floorlight_house::build_geometry(&h).unwrap();
        let infos = wall_infos(&h, &SlotLayout::of(&geo));
        let (de, ef) = (&infos[3], &infos[4]);
        assert!(!de.interior && !ef.interior);
        assert!(de.outward.distance(Vec2::Y) < 1e-5, "{:?}", de.outward);
        assert!(ef.outward.distance(Vec2::X) < 1e-5, "{:?}", ef.outward);
        assert!(infos[8].interior && infos[9].interior);
    }

    /// ADR 0075: a collinear line that is a facade in one part and an inside wall in the
    /// other is two chains, so neither decides for the other.
    #[test]
    fn facade_and_inside_wall_never_share_a_chain() {
        let h = t_house();
        let geo = floorlight_house::build_geometry(&h).unwrap();
        let infos = wall_infos(&h, &SlotLayout::of(&geo));
        let (de, ef, he, be) = (&infos[3], &infos[4], &infos[8], &infos[9]);
        assert_ne!(de.chain, he.chain, "y = 2");
        assert_ne!(ef.chain, be.chain, "x = 4");
        // the plain facades along y = 0 still share theirs
        assert_eq!(infos[0].chain, infos[1].chain);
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
