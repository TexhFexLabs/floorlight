//! The floor stack (P8.9.4, design §11.2, plan decision D30): slanted plates, one per
//! floor, at the bottom right of the 3D view. The active plate is filled with `accent`,
//! the others get a `card` fill and a `faint` stroke (a `line2` stroke vanished on the
//! dark themes); the tile on top picks "All". Hovering a plate shows the floor's name in
//! a pill to its left; a double-click anywhere toggles the exploded view. The stack is one
//! interactive rect (at least the touch size), so the thin plates never become tiny touch
//! targets.

use egui::{Align2, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2};

use crate::ds::motion::{Anim, anim};
use crate::ds::text::{Weight, font};

/// Plate size on Desktop, logical px.
pub const PLATE_DESKTOP: (f32, f32) = (44.0, 14.0);
/// Plate size on Compact and Phone.
pub const PLATE_COMPACT: (f32, f32) = (36.0, 12.0);
/// Plate height when a house has more than [`MAX_FULL_PLATES`] floors.
pub const PLATE_THIN_H: f32 = 8.0;
pub const MAX_FULL_PLATES: usize = 6;
/// Horizontal offset of a plate's top edge, as a share of its width.
pub const SKEW: f32 = 0.35;
/// Space between two plates, and while exploded.
pub const GAP: f32 = 6.0;
pub const GAP_EXPLODED: f32 = 12.0;
/// Height of the "All" tile on top.
const ALL_H: f32 = 18.0;
/// Width of the short-label column on Desktop.
const LABEL_W: f32 = 30.0;

/// One floor in the stack.
pub struct StackFloor<'a> {
    /// The floor's index in the house (hidden floors leave gaps, P10.6.3).
    pub index: usize,
    /// `short_floor_label` ("EG", "OG").
    pub short: &'a str,
    /// The full name for the hover pill.
    pub name: &'a str,
}

/// Rects of the last pass (hit testing and tests).
#[derive(Default)]
pub struct FloorStackState {
    pub rect: Option<Rect>,
    /// One plate per shown floor, in floor order.
    pub plates: Vec<Rect>,
    /// The house floor index of each plate.
    pub floors: Vec<usize>,
    pub all: Option<Rect>,
}

/// What the user did this pass.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct FloorStackOut {
    /// `Some(None)` = "All", `Some(Some(i))` = floor `i`.
    pub pick: Option<Option<usize>>,
    pub toggle_exploded: bool,
}

/// Input for [`show`].
pub struct FloorStack<'a> {
    pub floors: &'a [StackFloor<'a>],
    pub active: Option<usize>,
    pub exploded: bool,
    /// Compact / Phone: smaller plates and no labels.
    pub compact: bool,
    pub all_label: &'a str,
    /// The stack's bottom right corner.
    pub anchor: Pos2,
}

/// Which target `p` hits: `Some(None)` = the "All" tile, `Some(Some(i))` = plate `i`. A
/// point between plates takes the nearest one by height.
pub fn hit(state: &FloorStackState, p: Pos2) -> Option<Option<usize>> {
    let rect = state.rect?;
    if !rect.contains(p) {
        return None;
    }
    if state.all.is_some_and(|a| p.y <= a.max.y + GAP / 2.0) {
        return Some(None);
    }
    state
        .plates
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (a.center().y - p.y)
                .abs()
                .total_cmp(&(b.center().y - p.y).abs())
        })
        .map(|(i, _)| Some(i))
}

/// The four corners of a plate in `r`, slanted to the right at the top.
fn plate(r: Rect) -> Vec<Pos2> {
    let s = SKEW * r.width() * 0.5;
    vec![
        pos2(r.min.x, r.max.y),
        pos2(r.max.x - s, r.max.y),
        pos2(r.max.x, r.min.y),
        pos2(r.min.x + s, r.min.y),
    ]
}

/// Paints the stack and handles its input. Hidden (returns nothing) with fewer than two
/// floors.
pub fn show(ctx: &egui::Context, state: &mut FloorStackState, s: FloorStack<'_>) -> FloorStackOut {
    let mut out = FloorStackOut::default();
    state.plates.clear();
    state.floors.clear();
    state.floors.extend(s.floors.iter().map(|f| f.index));
    if s.floors.len() < 2 {
        state.rect = None;
        state.all = None;
        return out;
    }
    let t = crate::ds::tokens(ctx);
    let (w, mut h) = if s.compact {
        PLATE_COMPACT
    } else {
        PLATE_DESKTOP
    };
    if s.floors.len() > MAX_FULL_PLATES {
        h = PLATE_THIN_H;
    }
    let gap = GAP
        + (GAP_EXPLODED - GAP)
            * anim(
                ctx,
                egui::Id::unique("floor-stack-spread"),
                if s.exploded { 1.0 } else { 0.0 },
                Anim::Std,
            );
    let label_w = if s.compact { 0.0 } else { LABEL_W };
    let n = s.floors.len() as f32;
    // sized for the spread stack, so the area keeps its size while the spread animates
    // (a bottom-anchored area that resizes lags a frame and wobbles)
    let content = vec2(label_w + w, ALL_H + GAP + n * h + (n - 1.0) * GAP_EXPLODED);
    let min = t.touch(44.0);
    let size = vec2(content.x.max(min), content.y.max(min));
    let resp = egui::Area::new(egui::Id::unique("scene-floor-stack"))
        .order(egui::Order::Middle)
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(s.anchor)
        .fade_in(false)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
            // plates and the "All" tile, right-aligned and bottom-aligned in the rect
            let x1 = rect.max.x;
            let x0 = x1 - w;
            let mut y = rect.max.y;
            for _ in s.floors {
                state
                    .plates
                    .push(Rect::from_min_max(pos2(x0, y - h), pos2(x1, y)));
                y -= h + gap;
            }
            let all = Rect::from_min_max(pos2(x0, y + gap - GAP - ALL_H), pos2(x1, y + gap - GAP));
            state.all = Some(all);
            state.rect = Some(rect);
            let hovered = resp
                .hover_pos()
                .or_else(|| {
                    resp.is_pointer_button_down_on()
                        .then(|| resp.interact_pointer_pos())
                        .flatten()
                })
                .and_then(|p| hit(state, p));

            let p = ui.painter();
            // the "All" tile
            let all_on = s.active.is_none();
            let (fill, fg) = if all_on {
                (t.accent, t.on_accent)
            } else if hovered == Some(None) {
                (t.card, t.text)
            } else {
                (egui::Color32::TRANSPARENT, t.dim)
            };
            p.rect(
                all,
                6.0,
                fill,
                Stroke::new(1.0, t.line2),
                egui::StrokeKind::Inside,
            );
            p.text(
                all.center(),
                Align2::CENTER_CENTER,
                s.all_label,
                font(Weight::Mono, t.size.eyebrow - 1.5),
                fg,
            );
            // plates
            for (i, (r, f)) in state.plates.iter().zip(s.floors).enumerate() {
                let on = s.active == Some(f.index);
                let hot = hovered == Some(Some(i));
                let fill = if on { t.accent } else { t.card };
                let stroke = if on {
                    Stroke::new(1.0, t.accent)
                } else {
                    Stroke::new(1.0, if hot { t.dim } else { t.faint })
                };
                p.add(Shape::convex_polygon(plate(*r), fill, stroke));
                if label_w > 0.0 {
                    p.text(
                        pos2(r.min.x - 6.0, r.center().y),
                        Align2::RIGHT_CENTER,
                        f.short,
                        font(Weight::Mono, t.size.eyebrow - 1.5),
                        if on { t.text } else { t.faint },
                    );
                }
                if hot {
                    // the floor's name in a pill left of the stack
                    let g = p.layout_no_wrap(
                        f.name.to_owned(),
                        font(Weight::Medium, t.size.eyebrow - 1.0),
                        t.text,
                    );
                    let pill = Rect::from_center_size(
                        pos2(rect.min.x - 8.0 - (g.size().x + 16.0) / 2.0, r.center().y),
                        vec2(g.size().x + 16.0, 20.0),
                    );
                    p.rect(
                        pill,
                        999.0,
                        t.panel,
                        Stroke::new(1.0, t.line2),
                        egui::StrokeKind::Inside,
                    );
                    p.galley(pill.center() - g.size() / 2.0, g, t.text);
                }
            }
            resp
        })
        .inner;
    if resp.double_clicked() {
        out.toggle_exploded = true;
    } else if resp.clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        // plate positions to house floor indices
        out.pick = hit(state, p).map(|o| o.and_then(|i| state.floors.get(i).copied()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> FloorStackState {
        FloorStackState {
            rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(50.0, 80.0))),
            plates: vec![
                Rect::from_min_max(pos2(0.0, 66.0), pos2(44.0, 80.0)),
                Rect::from_min_max(pos2(0.0, 46.0), pos2(44.0, 60.0)),
            ],
            all: Some(Rect::from_min_max(pos2(0.0, 22.0), pos2(44.0, 40.0))),
            floors: vec![0, 1],
        }
    }

    #[test]
    fn hit_picks_plate_all_or_nothing() {
        let s = state();
        assert_eq!(hit(&s, pos2(20.0, 70.0)), Some(Some(0)));
        assert_eq!(hit(&s, pos2(20.0, 50.0)), Some(Some(1)));
        // between the plates: the nearer one
        assert_eq!(hit(&s, pos2(20.0, 65.0)), Some(Some(0)));
        assert_eq!(hit(&s, pos2(20.0, 61.0)), Some(Some(1)));
        assert_eq!(hit(&s, pos2(20.0, 30.0)), Some(None));
        // the padding above the "All" tile still picks it
        assert_eq!(hit(&s, pos2(20.0, 5.0)), Some(None));
        assert_eq!(hit(&s, pos2(80.0, 50.0)), None);
    }
}
