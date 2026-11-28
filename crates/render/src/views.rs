//! Wall cutaway and floor views (P2.3.1, P2.3.2, ADR 0018): pure maths that turns the
//! camera and the view mode into per-slot states for the slot texture.

use glam::{Vec2, Vec3};

use crate::slots::SlotLayout;

/// Lowered walls keep this much height (metres).
pub const PLINTH_M: f32 = 0.30;
/// A wall is lowered when its outward normal faces the camera more than this.
pub const CUTAWAY_DOT: f32 = 0.2;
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
        for (wi, w) in f.walls.iter().enumerate() {
            let (Some(&a), Some(&b)) = (f.nodes.get(&w.from), f.nodes.get(&w.to)) else {
                continue;
            };
            let (a, b) = (Vec2::from(a), Vec2::from(b));
            let centre = (a + b) / 2.0;
            let mut n = (b - a).perp().normalize_or_zero();
            if n.dot(centre - centroid) < 0.0 {
                n = -n;
            }
            out.push(WallInfo {
                slot: layout.wall_slot(fi, wi as u32),
                centre,
                outward: n,
                base_z: f.elevation,
                top_z: f.elevation + f.wall_height(w),
            });
        }
    }
    out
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
