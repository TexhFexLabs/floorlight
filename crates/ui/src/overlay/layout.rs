//! The overlay layout solver (P4.1.1): distance fade and priority collision with
//! hysteresis. Pure and allocation-free once its buffers have grown.

use glam::Vec2;

use super::OverlayId;

/// How far a shown overlay may be overlapped before it hides, and how far a hidden one must
/// be clear before it shows again (logical px).
pub const HYSTERESIS_PX: f32 = 4.0;

/// Alpha is 1 up to this fraction of the maximum distance, then falls linearly to 0.
pub const FADE_START: f32 = 0.6;

/// One overlay that passed the selection rules, already projected to the screen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Candidate {
    pub id: OverlayId,
    /// Centre on screen, logical px.
    pub centre: Vec2,
    /// Size on screen, logical px (constant: overlays do not scale with distance).
    pub size: Vec2,
    /// Higher wins collisions.
    pub priority: u8,
    /// Distance from the camera to the anchor, metres.
    pub dist: f32,
}

/// Where an overlay is drawn this frame.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Placement {
    pub id: OverlayId,
    pub min: Vec2,
    pub max: Vec2,
    pub alpha: f32,
}

/// The fade for an anchor `dist` metres away: `None` at or beyond `max_dist`.
pub fn fade(dist: f32, max_dist: f32) -> Option<f32> {
    if dist.is_nan() || dist >= max_dist {
        return None;
    }
    let start = FADE_START * max_dist;
    if dist <= start {
        Some(1.0)
    } else {
        Some(((max_dist - dist) / (max_dist - start)).clamp(0.0, 1.0))
    }
}

fn overlaps(a_min: Vec2, a_max: Vec2, b_min: Vec2, b_max: Vec2) -> bool {
    a_min.x < b_max.x && b_min.x < a_max.x && a_min.y < b_max.y && b_min.y < a_max.y
}

/// The collision solver. Keeps last frame's shown set for the hysteresis.
#[derive(Default)]
pub struct OverlayLayout {
    /// Ids shown last frame, sorted.
    prev: Vec<OverlayId>,
    /// Candidate indices in placing order.
    order: Vec<usize>,
    placed: Vec<Placement>,
}

impl OverlayLayout {
    pub fn new() -> Self {
        Self::default()
    }

    /// Places `cands` greedily by (`priority` desc, `id` asc). A candidate shown last frame
    /// is blocked only if its rect shrunk by [`HYSTERESIS_PX`] overlaps a placed one; a
    /// hidden one needs its rect grown by [`HYSTERESIS_PX`] to be free. Equal input gives
    /// equal output.
    pub fn solve(&mut self, cands: &[Candidate], max_dist: f32) -> &[Placement] {
        self.order.clear();
        self.order.extend(0..cands.len());
        self.order.sort_unstable_by(|&a, &b| {
            let (a, b) = (&cands[a], &cands[b]);
            b.priority.cmp(&a.priority).then(a.id.cmp(&b.id))
        });
        self.placed.clear();
        for &i in &self.order {
            let c = &cands[i];
            let Some(alpha) = fade(c.dist, max_dist) else {
                continue;
            };
            let half = c.size * 0.5;
            let (min, max) = (c.centre - half, c.centre + half);
            let was_shown = self.prev.binary_search(&c.id).is_ok();
            let pad = if was_shown {
                -HYSTERESIS_PX
            } else {
                HYSTERESIS_PX
            };
            let (tmin, tmax) = (min - Vec2::splat(pad), max + Vec2::splat(pad));
            let blocked = self
                .placed
                .iter()
                .any(|p| overlaps(tmin, tmax, p.min, p.max));
            if !blocked {
                self.placed.push(Placement {
                    id: c.id,
                    min,
                    max,
                    alpha,
                });
            }
        }
        self.prev.clear();
        self.prev.extend(self.placed.iter().map(|p| p.id));
        self.prev.sort_unstable();
        &self.placed
    }

    /// Last solve's placements.
    pub fn placed(&self) -> &[Placement] {
        &self.placed
    }

    /// Forgets the shown set (a new house).
    pub fn reset(&mut self) {
        self.prev.clear();
        self.placed.clear();
    }
}
