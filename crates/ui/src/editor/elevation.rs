//! Wall view (P7.6.2): one wall seen from the front, length × height, with its doors and
//! windows as rectangles. Drag an opening to move it along the wall and up or down (sill);
//! drag its right edge for the width and its top edge for the height. Every finished drag
//! is one undoable `SetOpening` edit.

use floorlight_house::edit::{EditCommand, OpeningPatch};
use floorlight_house::{FloorId, House, Opening, OpeningId, OpeningKind, WallId};

use super::Editor;
use crate::I18n;

/// The smallest opening (m).
pub const MIN_OPENING_M: f32 = 0.2;
/// The grid the wall view snaps to (m).
pub const ELEVATION_SNAP_M: f32 = 0.05;
/// How close (px) a pointer must be to an edge to grab it.
const EDGE_PX: f32 = 8.0;

/// What a drag in the wall view changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    /// The whole opening: offset and sill.
    Body,
    /// The right edge: the width.
    Right,
    /// The top edge: the height.
    Top,
}

/// A wall's opening rectangle in wall metres (x along the wall, y up from the floor).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub offset: f32,
    pub width: f32,
    pub sill: f32,
    pub height: f32,
}

impl Rect {
    pub fn of(o: &Opening) -> Self {
        Self {
            offset: o.offset,
            width: o.width,
            sill: o.sill,
            height: o.height,
        }
    }
}

fn snap(v: f32) -> f32 {
    (v / ELEVATION_SNAP_M).round() * ELEVATION_SNAP_M
}

/// The opening after dragging `grip` by (`dx`, `dy`) metres on a wall `len` long and `h`
/// high. The result always fits the wall; doors stay on the floor (sill 0).
pub fn drag(r: Rect, kind: OpeningKind, grip: Grip, dx: f32, dy: f32, len: f32, h: f32) -> Rect {
    let mut out = r;
    match grip {
        Grip::Body => {
            out.offset = snap(r.offset + dx).clamp(0.0, (len - r.width).max(0.0));
            if kind.is_window() {
                out.sill = snap(r.sill + dy).clamp(0.0, (h - r.height).max(0.0));
            }
        }
        Grip::Right => {
            out.width =
                snap(r.width + dx).clamp(MIN_OPENING_M, (len - r.offset).max(MIN_OPENING_M));
        }
        Grip::Top => {
            out.height = snap(r.height + dy).clamp(MIN_OPENING_M, (h - r.sill).max(MIN_OPENING_M));
        }
    }
    out
}

/// The edit that turns `before` into `after`, or `None` if nothing changed.
pub fn patch(before: Rect, after: Rect) -> Option<OpeningPatch> {
    let ch = |a: f32, b: f32| ((a - b).abs() > 1e-4).then_some(b);
    let p = OpeningPatch {
        offset: ch(before.offset, after.offset),
        width: ch(before.width, after.width),
        sill: ch(before.sill, after.sill),
        height: ch(before.height, after.height),
        ..OpeningPatch::default()
    };
    (p != OpeningPatch::default()).then_some(p)
}

/// The open wall view: which wall, and the drag in progress.
#[derive(Clone, Debug, PartialEq)]
pub struct WallView {
    pub floor: FloorId,
    pub wall: WallId,
    /// The opening being dragged, the grip, and its rectangle before the drag.
    pub dragging: Option<(OpeningId, Grip, Rect)>,
    /// Accumulated pointer movement of the drag (m).
    pub moved: (f32, f32),
}

impl Editor {
    /// Opens the wall view of `wall` on the edited floor.
    pub fn open_wall_view(&mut self, house: &House, wall: WallId) {
        if let Some(f) = house.floors.get(self.floor) {
            self.wall_view = Some(WallView {
                floor: f.id.clone(),
                wall,
                dragging: None,
                moved: (0.0, 0.0),
            });
        }
    }

    /// Draws the wall view window; finished drags are queued in `pending`.
    pub fn show_wall_view(&mut self, ctx: &egui::Context, i18n: &I18n, house: &House) {
        let Some(view) = &mut self.wall_view else {
            return;
        };
        let found = house
            .floors
            .iter()
            .find(|f| f.id == view.floor)
            .and_then(|f| {
                let w = f.walls.iter().find(|w| w.id == view.wall)?;
                let (a, b) = (f.nodes.get(&w.from)?, f.nodes.get(&w.to)?);
                let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
                Some((w, len, f.wall_height(w)))
            });
        let Some((wall, len, h)) = found else {
            // deleted or undone
            self.wall_view = None;
            return;
        };
        let mut open = true;
        let mut commit: Option<(OpeningId, OpeningPatch)> = None;
        let tokens = crate::ds::tokens(ctx);
        let title = i18n.t("elevation-title");
        crate::ds::surfaces::Dialog::new("wall-view", &title)
            .width(640.0)
            .floating(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -24.0))
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(crate::ds::text::small(i18n.t("elevation-hint"), &tokens));
                let avail = egui::vec2(ui.available_width(), 300.0);
                let scale = ((avail.x - 16.0) / len.max(0.1))
                    .min((avail.y - 16.0) / h.max(0.1))
                    .max(1.0);
                let size = egui::vec2(len * scale, h * scale);
                let (resp, painter) = ui.allocate_painter(size, egui::Sense::drag());
                let origin = resp.rect.left_bottom();
                let to_px = |x: f32, y: f32| egui::pos2(origin.x + x * scale, origin.y - y * scale);
                painter.rect_filled(resp.rect, 0.0, tokens.card);
                painter.rect_stroke(
                    resp.rect,
                    0.0,
                    egui::Stroke::new(1.0, tokens.line2),
                    egui::StrokeKind::Inside,
                );
                let rect_px = |r: Rect| {
                    egui::Rect::from_two_pos(
                        to_px(r.offset, r.sill),
                        to_px(r.offset + r.width, r.sill + r.height),
                    )
                };
                // the drag in progress shows its preview
                let preview = |o: &Opening| -> Rect {
                    match &view.dragging {
                        Some((id, grip, before)) if id == &o.id => {
                            drag(*before, o.kind, *grip, view.moved.0, view.moved.1, len, h)
                        }
                        _ => Rect::of(o),
                    }
                };
                for o in &wall.openings {
                    let r = rect_px(preview(o));
                    let fill = if o.kind == OpeningKind::Door {
                        tokens.accent
                    } else {
                        tokens.info
                    };
                    painter.rect_filled(r, 0.0, fill.gamma_multiply(0.35));
                    painter.rect_stroke(
                        r,
                        0.0,
                        egui::Stroke::new(1.5, fill),
                        egui::StrokeKind::Inside,
                    );
                    // centre mullion for double casement windows (review N2)
                    if o.kind == OpeningKind::DoubleWindow {
                        let cx = r.center().x;
                        painter.line_segment(
                            [egui::pos2(cx, r.top()), egui::pos2(cx, r.bottom())],
                            egui::Stroke::new(1.5, fill),
                        );
                    }
                }
                if resp.drag_started()
                    && let Some(p) = resp.interact_pointer_pos()
                {
                    // topmost first: the last opening drawn wins
                    for o in wall.openings.iter().rev() {
                        let r = rect_px(Rect::of(o));
                        let grip = if (p.x - r.right()).abs() <= EDGE_PX
                            && p.y >= r.top()
                            && p.y <= r.bottom()
                        {
                            Some(Grip::Right)
                        } else if (p.y - r.top()).abs() <= EDGE_PX
                            && p.x >= r.left()
                            && p.x <= r.right()
                        {
                            Some(Grip::Top)
                        } else if r.contains(p) {
                            Some(Grip::Body)
                        } else {
                            None
                        };
                        if let Some(g) = grip {
                            view.dragging = Some((o.id.clone(), g, Rect::of(o)));
                            view.moved = (0.0, 0.0);
                            break;
                        }
                    }
                }
                if view.dragging.is_some() && resp.dragged() {
                    let d = resp.drag_delta();
                    view.moved.0 += d.x / scale;
                    view.moved.1 -= d.y / scale;
                }
                if resp.drag_stopped()
                    && let Some((id, grip, before)) = view.dragging.take()
                    && let Some(o) = wall.openings.iter().find(|o| o.id == id)
                {
                    let after = drag(before, o.kind, grip, view.moved.0, view.moved.1, len, h);
                    if let Some(p) = patch(before, after) {
                        commit = Some((id, p));
                    }
                }
            });
        let wall_id = wall.id.clone();
        let floor = view.floor.clone();
        if let Some((id, patch)) = commit {
            self.pending.push(EditCommand::SetOpening {
                floor,
                wall: wall_id,
                id,
                patch,
            });
        }
        if !open {
            self.wall_view = None;
        }
    }
}
