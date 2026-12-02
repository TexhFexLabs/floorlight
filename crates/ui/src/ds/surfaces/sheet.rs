//! A bottom sheet (Compact and Phone layouts) with half/full snap points; dragging the
//! handle moves it and the release snaps to the nearest point (a fast flick goes further).

use egui::{Stroke, Ui};

use crate::ds::motion::{Anim, anim};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Snap {
    #[default]
    Closed,
    Half,
    Full,
}

impl Snap {
    /// The sheet's height as a share of the screen.
    pub fn share(self) -> f32 {
        match self {
            Self::Closed => 0.0,
            Self::Half => 0.5,
            Self::Full => 0.92,
        }
    }
}

/// A flick faster than this (screen shares per second) moves one snap point further.
const FLICK: f32 = 1.2;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct SheetState {
    pub snap: Snap,
    /// While dragging: the current height share.
    pub drag: Option<f32>,
}

impl SheetState {
    pub fn open(&mut self) {
        if self.snap == Snap::Closed {
            self.snap = Snap::Half;
        }
    }

    /// The finger lifted at `share` with `velocity` (shares per second, up positive): snap
    /// to the nearest point, or one further in the flick's direction.
    pub fn release(&mut self, share: f32, velocity: f32) {
        self.drag = None;
        let points = [Snap::Closed, Snap::Half, Snap::Full];
        let nearest = points
            .iter()
            .copied()
            .min_by(|a, b| {
                (a.share() - share)
                    .abs()
                    .total_cmp(&(b.share() - share).abs())
            })
            .unwrap_or(Snap::Half);
        self.snap = if velocity > FLICK {
            points
                .iter()
                .copied()
                .find(|p| p.share() > share + 0.02)
                .unwrap_or(Snap::Full)
        } else if velocity < -FLICK {
            points
                .iter()
                .rev()
                .copied()
                .find(|p| p.share() < share - 0.02)
                .unwrap_or(Snap::Closed)
        } else {
            nearest
        };
    }
}

pub struct Sheet<'a> {
    id: egui::Id,
    state: &'a mut SheetState,
}

impl<'a> Sheet<'a> {
    pub fn new(id: impl std::hash::Hash + std::fmt::Debug, state: &'a mut SheetState) -> Self {
        Self {
            id: egui::Id::unique("ds-sheet").with(id),
            state,
        }
    }

    pub fn show<R>(self, ctx: &egui::Context, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        let t = crate::ds::tokens(ctx);
        let screen = ctx.content_rect();
        let target = self.state.drag.unwrap_or(self.state.snap.share());
        let share = if self.state.drag.is_some() {
            target
        } else {
            anim(ctx, self.id.with("share"), target, Anim::Sheet)
        };
        if share <= 0.001 {
            return None;
        }
        let h = screen.height() * share;
        let rect = egui::Rect::from_min_max(egui::pos2(screen.min.x, screen.max.y - h), screen.max);
        let state = self.state;
        let self_id = self.id;
        let r = egui::Area::new(self.id)
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                ui.set_min_size(rect.size());
                let rr = t.radius.large as u8;
                let corners = egui::CornerRadius {
                    nw: rr,
                    ne: rr,
                    sw: 0,
                    se: 0,
                };
                ui.painter().rect_filled(rect, corners, t.panel);
                ui.painter().rect_stroke(
                    rect,
                    corners,
                    Stroke::new(1.0, t.line2),
                    egui::StrokeKind::Inside,
                );
                // the handle
                let handle = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), 28.0));
                let hr = ui.interact(handle, self_id.with("handle"), egui::Sense::drag());
                ui.painter().rect_filled(
                    egui::Rect::from_center_size(handle.center(), egui::vec2(36.0, 4.0)),
                    2.0,
                    t.line2,
                );
                if hr.dragged() {
                    let d = -hr.drag_delta().y / screen.height();
                    state.drag =
                        Some((state.drag.unwrap_or(share) + d).clamp(0.0, Snap::Full.share()));
                }
                if hr.drag_stopped() {
                    let v = -ctx.input(|i| i.pointer.velocity().y) / screen.height();
                    state.release(state.drag.unwrap_or(share), v);
                }
                let body = egui::Rect::from_min_max(handle.left_bottom(), rect.max)
                    .shrink2(egui::vec2(t.space[3], 0.0));
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
                add(&mut child)
            });
        Some(r.inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_snaps_half_full_closed_by_drag() {
        let mut s = SheetState::default();
        s.open();
        assert_eq!(s.snap, Snap::Half);
        s.release(0.8, 0.0);
        assert_eq!(s.snap, Snap::Full, "nearest");
        s.release(0.6, -2.0);
        assert_eq!(s.snap, Snap::Half, "a flick down from above half");
        s.release(0.45, -2.0);
        assert_eq!(s.snap, Snap::Closed, "a flick down below half closes");
        s.release(0.2, 0.0);
        assert_eq!(s.snap, Snap::Closed, "nearest is closed");
        s.release(0.3, 2.0);
        assert_eq!(s.snap, Snap::Half, "a flick up");
        assert_eq!(s.drag, None);
    }
}
