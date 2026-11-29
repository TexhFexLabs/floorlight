//! Snapping for the wall tool (P2.2.2, ADR 0015). Priority: 1 endpoint, 2 point on a wall,
//! 3 right angle to the previous segment, 4 15° steps, 5 grid. Pure geometry.

use glam::Vec2;

use crate::model::{Floor, NodeId, WallId};

/// Angle steps in degrees.
pub const ANGLE_STEP_DEG: f32 = 15.0;
/// How close (degrees) a direction must be to a right angle or a step to snap to it.
pub const ANGLE_TOL_DEG: f32 = 3.0;

/// The previous point of the chain being drawn and the direction of its last segment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapPrev {
    pub from: Vec2,
    pub dir: Option<Vec2>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapOpts {
    /// Endpoint and wall capture radius in metres (the tool converts ~12 px).
    pub radius_m: f32,
    pub grid_m: f32,
    /// `false` while Alt is held.
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SnapKind {
    Endpoint(NodeId),
    /// On a wall's centre line at `t` (0 at `from` … 1 at `to`).
    OnWall(WallId, f32),
    RightAngle,
    /// Absolute direction in degrees (a multiple of 15).
    Angle(f32),
    Grid,
    Free,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snap {
    pub pos: Vec2,
    pub kind: SnapKind,
}

fn round_to(v: f32, step: f32) -> f32 {
    if step > 0.0 {
        (v / step).round() * step
    } else {
        v
    }
}

/// Snaps `cursor` (floor coordinates) for the next wall point.
pub fn snap(floor: &Floor, cursor: Vec2, prev: Option<SnapPrev>, opts: SnapOpts) -> Snap {
    if !opts.enabled {
        return Snap {
            pos: cursor,
            kind: SnapKind::Free,
        };
    }
    // 1: endpoint
    let node = floor
        .nodes
        .iter()
        .map(|(id, &p)| (id, Vec2::from(p)))
        .map(|(id, p)| (id, p, p.distance(cursor)))
        .filter(|(.., d)| *d <= opts.radius_m)
        .min_by(|a, b| a.2.total_cmp(&b.2));
    if let Some((id, p, _)) = node {
        return Snap {
            pos: p,
            kind: SnapKind::Endpoint(id.clone()),
        };
    }
    // 2: point on a wall (not at its ends; those are endpoints)
    let on_wall = floor
        .walls
        .iter()
        .filter_map(|w| {
            let a = Vec2::from(*floor.nodes.get(&w.from)?);
            let b = Vec2::from(*floor.nodes.get(&w.to)?);
            let ab = b - a;
            let t = (cursor - a).dot(ab) / ab.length_squared();
            if !(0.0..=1.0).contains(&t) {
                return None;
            }
            let p = a + ab * t;
            let d = p.distance(cursor);
            (d <= opts.radius_m).then_some((w, t, p, d))
        })
        .min_by(|a, b| a.3.total_cmp(&b.3));
    if let Some((w, t, p, _)) = on_wall {
        return Snap {
            pos: p,
            kind: SnapKind::OnWall(w.id.clone(), t),
        };
    }
    if let Some(prev) = prev {
        let v = cursor - prev.from;
        let len = round_to(v.length(), opts.grid_m);
        if len > 0.0 {
            let ang = v.y.atan2(v.x).to_degrees();
            // 3: right angle to the previous segment
            if let Some(dir) = prev.dir.filter(|d| d.length_squared() > 0.0) {
                let base = dir.y.atan2(dir.x).to_degrees();
                for turn in [90.0f32, -90.0] {
                    let target = base + turn;
                    if angle_diff(ang, target) <= ANGLE_TOL_DEG {
                        return Snap {
                            pos: prev.from + Vec2::from_angle(target.to_radians()) * len,
                            kind: SnapKind::RightAngle,
                        };
                    }
                }
            }
            // 4: 15° steps
            let step = round_to(ang, ANGLE_STEP_DEG);
            if angle_diff(ang, step) <= ANGLE_TOL_DEG {
                let step = step.rem_euclid(360.0);
                return Snap {
                    pos: prev.from + Vec2::from_angle(step.to_radians()) * len,
                    kind: SnapKind::Angle(step),
                };
            }
        }
    }
    // 5: grid
    Snap {
        pos: Vec2::new(
            round_to(cursor.x, opts.grid_m),
            round_to(cursor.y, opts.grid_m),
        ),
        kind: SnapKind::Grid,
    }
}

/// The absolute difference of two angles in degrees, 0…180.
fn angle_diff(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}
