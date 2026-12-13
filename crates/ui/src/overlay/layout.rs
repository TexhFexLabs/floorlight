//! The overlay layout solver (P4.1.1): distance fade and priority collision with
//! hysteresis. A candidate may offer a mirrored position that is tried before it hides
//! (P8.2.4, plan decision D17). Pure and allocation-free once its buffers have grown.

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
    /// The projected anchor on screen, logical px (where a callout's leader line starts).
    pub anchor: Vec2,
    /// Centre on screen, logical px.
    pub centre: Vec2,
    /// The mirrored centre, tried when `centre` is blocked.
    pub alts: [Option<Vec2>; 1],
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
    pub anchor: Vec2,
    pub min: Vec2,
    pub max: Vec2,
    pub alpha: f32,
    /// Placed at the mirrored centre.
    pub mirrored: bool,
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
    /// Ids shown last frame with their side (`true` = mirrored), sorted.
    prev: Vec<(OverlayId, bool)>,
    /// Candidate indices in placing order.
    order: Vec<usize>,
    placed: Vec<Placement>,
    /// Where overlays may lie (logical px): a side outside is not used. `None` = anywhere.
    bounds: Option<(Vec2, Vec2)>,
    /// Screen areas taken by the chrome (title, status, tool group): no overlay there.
    keep_out: Vec<(Vec2, Vec2)>,
}

impl OverlayLayout {
    pub fn new() -> Self {
        Self::default()
    }

    /// Keeps every placement inside `min..max` (the visible part of the 3D view), so a
    /// callout never sticks out of the screen edge (owner test 1.3.0-rc.1).
    pub fn set_bounds(&mut self, min: Vec2, max: Vec2) {
        self.bounds = Some((min, max));
    }

    /// Screen areas no overlay may cover (the scene chrome), replacing the last ones.
    pub fn set_keep_out(&mut self, rects: impl IntoIterator<Item = (Vec2, Vec2)>) {
        self.keep_out.clear();
        self.keep_out.extend(rects);
    }

    /// Places `cands` greedily by (`priority` desc, `id` asc). Each candidate tries its
    /// side from last frame first, then the other one (if it has a mirrored centre), then
    /// hides. A side shown last frame is blocked only if its rect shrunk by
    /// [`HYSTERESIS_PX`] overlaps a placed one; any other side needs its rect grown by
    /// [`HYSTERESIS_PX`] to be free. Equal input gives equal output.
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
            let shown_side = self
                .prev
                .binary_search_by_key(&c.id, |p| p.0)
                .ok()
                .map(|k| self.prev[k].1);
            let first = shown_side.unwrap_or(false);
            for mirrored in [first, !first] {
                let centre = if mirrored {
                    match c.alts[0] {
                        Some(a) => a,
                        None => continue,
                    }
                } else {
                    c.centre
                };
                let (min, max) = (centre - half, centre + half);
                let pad = if shown_side == Some(mirrored) {
                    -HYSTERESIS_PX
                } else {
                    HYSTERESIS_PX
                };
                if let Some((lo, hi)) = self.bounds
                    && (min.x < lo.x || min.y < lo.y || max.x > hi.x || max.y > hi.y)
                {
                    continue;
                }
                let (tmin, tmax) = (min - Vec2::splat(pad), max + Vec2::splat(pad));
                let blocked = self
                    .placed
                    .iter()
                    .any(|p| overlaps(tmin, tmax, p.min, p.max))
                    || self
                        .keep_out
                        .iter()
                        .any(|&(kmin, kmax)| overlaps(min, max, kmin, kmax));
                if !blocked {
                    self.placed.push(Placement {
                        id: c.id,
                        anchor: c.anchor,
                        min,
                        max,
                        alpha,
                        mirrored,
                    });
                    break;
                }
            }
        }
        self.prev.clear();
        self.prev
            .extend(self.placed.iter().map(|p| (p.id, p.mirrored)));
        self.prev.sort_unstable_by_key(|p| p.0);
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
