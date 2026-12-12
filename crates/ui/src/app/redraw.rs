//! Which entity changes need a frame (P4.1.2, SPEC §8.4).
//!
//! Every binding (scene object, overlay, open panel, dashboard tile) sets a bit per entity.
//! Changes to bound entities are always applied at the next frame; only changes to
//! *visible* bindings request one. Numeric values refresh at most once per second (every
//! 5 s when only the dashboard shows them); discrete changes and flips between a number and
//! anything else are never throttled.

use std::collections::HashMap;
use std::sync::Arc;

use floorlight_protocol::{EntityRef, EntityState};

/// Numeric values shown in the scene, on overlays or panels refresh at most this often.
pub const NUMERIC_REFRESH_MS: u64 = 1_000;
/// Fast numbers (presence targets) refresh at most this often (10 Hz).
pub const FAST_REFRESH_MS: u64 = 100;
/// Numeric values shown only on the dashboard page refresh at most this often.
pub const DASHBOARD_REFRESH_MS: u64 = 5_000;

/// The binding bits.
pub struct Vis;

impl Vis {
    pub const SCENE: u8 = 1;
    pub const OVERLAY: u8 = 2;
    pub const PANEL: u8 = 4;
    pub const DASHBOARD: u8 = 8;
    /// The heatmap's room values (P4.1.4).
    pub const HEAT: u8 = 16;
    /// Presence markers and occupied rooms (P7.3.1, P7.3.2).
    pub const PRESENCE: u8 = 32;
    /// An extra heatmap source's sensors (ADR 0067): its own bit, so the built-in
    /// heatmap clearing its bindings never drops these (phase 12 review I3).
    pub const HEAT_SOURCE: u8 = 64;
}

/// How a binding shows its entity. When an entity is visible through both, discrete wins.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    /// States, colours, on/off: every change shows at once.
    Discrete,
    /// A number: refreshed at the numeric cadence.
    Numeric,
    /// A number that moves (radar target coordinates, P7.3.1): at most every
    /// [`FAST_REFRESH_MS`].
    Fast,
}

/// What a change asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Redraw {
    /// A frame now.
    Now,
    /// A frame at this time (ms since start); [`RedrawPolicy::next_due_ms`] includes it.
    At(u64),
    /// No frame; the change is applied by the next frame drawn for another reason.
    No,
}

#[derive(Debug, Default)]
struct Binding {
    discrete: u8,
    numeric: u8,
    fast: u8,
    visible: u8,
    last_state: Option<Arc<str>>,
}

impl Binding {
    fn bound(&self) -> u8 {
        self.discrete | self.numeric | self.fast
    }
}

/// The redraw policy: visibility bits per entity and the numeric cadence.
#[derive(Debug, Default)]
pub struct RedrawPolicy {
    map: HashMap<EntityRef, Binding>,
    last_frame: Option<u64>,
    due: Option<u64>,
}

fn is_number(s: Option<&str>) -> bool {
    s.and_then(|s| s.trim().parse::<f64>().ok())
        .is_some_and(f64::is_finite)
}

impl RedrawPolicy {
    pub fn new() -> Self {
        Self::default()
    }

    /// Binds `id` through `bit` (scene, overlay, panel or dashboard build time).
    pub fn bind(&mut self, id: &EntityRef, bit: u8, class: Class) {
        let b = match self.map.get_mut(id) {
            Some(b) => b,
            None => self.map.entry(id.clone()).or_default(),
        };
        match class {
            Class::Discrete => b.discrete |= bit,
            Class::Numeric => b.numeric |= bit,
            Class::Fast => b.fast |= bit,
        }
    }

    /// Drops every binding through `bit` (and its visibility).
    pub fn clear_bound(&mut self, bit: u8) {
        for b in self.map.values_mut() {
            b.discrete &= !bit;
            b.numeric &= !bit;
            b.fast &= !bit;
            b.visible &= !bit;
        }
    }

    /// Whether `id` is visible through `bit` now. Does not allocate.
    pub fn set_visible(&mut self, id: &EntityRef, bit: u8, on: bool) {
        if let Some(b) = self.map.get_mut(id) {
            if on {
                b.visible |= bit;
            } else {
                b.visible &= !bit;
            }
        }
    }

    /// Nothing is visible through `bit`.
    pub fn clear_visible(&mut self, bit: u8) {
        for b in self.map.values_mut() {
            b.visible &= !bit;
        }
    }

    /// Whether anything shows `id` (visible or not).
    pub fn is_bound(&self, id: &EntityRef) -> bool {
        self.map.get(id).is_some_and(|b| b.bound() != 0)
    }

    /// Whether `id` is bound and visible through any bit.
    pub fn is_visible(&self, id: &EntityRef) -> bool {
        self.map.get(id).is_some_and(|b| b.visible & b.bound() != 0)
    }

    /// Whether `id` is bound and visible through `bit` (P7.1.2: a fan spins only while the
    /// scene shows it, not because an overlay or dashboard shows its entity).
    pub fn is_visible_in(&self, id: &EntityRef, bit: u8) -> bool {
        self.map
            .get(id)
            .is_some_and(|b| b.visible & b.bound() & bit != 0)
    }

    /// `id` changed to `view` (`None`: removed). Remembers the state for the next change
    /// and says whether a frame is needed.
    pub fn on_change(&mut self, id: &EntityRef, view: Option<&EntityState>, now_ms: u64) -> Redraw {
        let Some(b) = self.map.get_mut(id) else {
            return Redraw::No;
        };
        let bound = b.bound();
        if bound == 0 {
            return Redraw::No;
        }
        // an Arc clone, no allocation
        let old = std::mem::replace(&mut b.last_state, view.map(|v| v.state.clone()));
        let vis = b.visible & bound;
        if vis == 0 {
            return Redraw::No;
        }
        let numeric = vis & b.discrete == 0
            && is_number(old.as_deref())
            && is_number(view.map(|v| &*v.state));
        if !numeric {
            return Redraw::Now;
        }
        let cadence = if vis & b.fast != 0 {
            FAST_REFRESH_MS
        } else if vis == Vis::DASHBOARD {
            DASHBOARD_REFRESH_MS
        } else {
            NUMERIC_REFRESH_MS
        };
        let at = match self.last_frame {
            Some(f) => (f + cadence).max(now_ms),
            None => now_ms,
        };
        if at <= now_ms {
            return Redraw::Now;
        }
        self.due = Some(self.due.map_or(at, |d| d.min(at)));
        Redraw::At(at)
    }

    /// When a throttled change is due.
    pub fn next_due_ms(&self) -> Option<u64> {
        self.due
    }

    /// Whether a throttled change is due at `now_ms`; clears it if so.
    pub fn take_due(&mut self, now_ms: u64) -> bool {
        if self.due.is_some_and(|d| d <= now_ms) {
            self.due = None;
            true
        } else {
            false
        }
    }

    /// A frame was drawn: every change so far is on screen, and the numeric cadence
    /// window starts now.
    pub fn frame_drawn(&mut self, now_ms: u64) {
        self.last_frame = Some(now_ms);
        self.due = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use floorlight_protocol::SourceId;

    fn st(s: &str) -> EntityState {
        EntityState {
            state: s.into(),
            attributes: vec![],
            last_changed: 0.0,
            last_updated: 0.0,
        }
    }

    #[test]
    fn fast_class_coalesces_to_10_hz() {
        let id = EntityRef::new(SourceId(0), "sensor.ld_t1_x");
        let mut p = RedrawPolicy::new();
        p.bind(&id, Vis::SCENE, Class::Fast);
        p.set_visible(&id, Vis::SCENE, true);
        p.on_change(&id, Some(&st("100")), 0);
        p.frame_drawn(1_000);
        assert_eq!(
            p.on_change(&id, Some(&st("120")), 1_020),
            Redraw::At(1_000 + FAST_REFRESH_MS)
        );
        assert_eq!(p.on_change(&id, Some(&st("140")), 1_200), Redraw::Now);
        // a numeric binding of the same entity does not slow it down
        p.bind(&id, Vis::OVERLAY, Class::Numeric);
        p.set_visible(&id, Vis::OVERLAY, true);
        p.frame_drawn(2_000);
        assert_eq!(
            p.on_change(&id, Some(&st("160")), 2_010),
            Redraw::At(2_000 + FAST_REFRESH_MS)
        );
    }

    #[test]
    fn unbound_and_invisible_need_no_frame() {
        let mut p = RedrawPolicy::new();
        let id = EntityRef::new(SourceId(0), "sensor.x");
        assert_eq!(p.on_change(&id, Some(&st("1")), 0), Redraw::No);
        p.bind(&id, Vis::OVERLAY, Class::Numeric);
        assert_eq!(p.on_change(&id, Some(&st("2")), 0), Redraw::No);
        p.set_visible(&id, Vis::OVERLAY, true);
        assert_eq!(p.on_change(&id, Some(&st("3")), 0), Redraw::Now);
        p.clear_bound(Vis::OVERLAY);
        assert!(!p.is_bound(&id));
        assert_eq!(p.on_change(&id, Some(&st("4")), 0), Redraw::No);
    }

    #[test]
    fn discrete_wins_over_numeric() {
        let mut p = RedrawPolicy::new();
        let id = EntityRef::new(SourceId(0), "sensor.x");
        p.bind(&id, Vis::OVERLAY, Class::Numeric);
        p.bind(&id, Vis::SCENE, Class::Discrete);
        p.set_visible(&id, Vis::OVERLAY, true);
        p.set_visible(&id, Vis::SCENE, true);
        p.on_change(&id, Some(&st("1")), 0);
        p.frame_drawn(0);
        assert_eq!(p.on_change(&id, Some(&st("2")), 10), Redraw::Now);
    }

    /// Phase 12 review I3: the built-in heatmap and an extra source keep their bindings
    /// apart.
    #[test]
    fn heat_bits_do_not_clear_each_other() {
        let mut p = RedrawPolicy::default();
        let a = EntityRef::new(floorlight_protocol::SourceId(0), "sensor.signal");
        p.bind(&a, Vis::HEAT_SOURCE, Class::Numeric);
        p.clear_bound(Vis::HEAT);
        assert!(p.is_bound(&a));
        p.clear_bound(Vis::HEAT_SOURCE);
        assert!(!p.is_bound(&a));
    }
}
