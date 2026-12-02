//! Segmented controls with a sliding pill: one group ([`Segmented`]) or the 3D view's bottom
//! bar with eyebrow heads and separators ([`SegmentedBar`]).

use egui::{Id, Rect, Response, Sense, Stroke, Ui, pos2, vec2};

use super::{fade, galley};
use crate::ds::motion::{Anim, anim};
use crate::ds::text::{Weight, font};

const ITEM_H: f32 = 28.0;
const ITEM_PAD: f32 = 11.0;
const GAP: f32 = 2.0;
const INSET: f32 = 3.0;
/// Item label size.
const ITEM_TEXT: f32 = 12.0;
/// The separator between groups: margin, hairline, margin.
const SEP_MARGIN: f32 = 10.0;
/// Space before and after a group's eyebrow head.
const HEAD_LEAD: f32 = 8.0;
const HEAD_GAP: f32 = 10.0;
const HEAD_TEXT: f32 = 10.0;

/// The eyebrow head, laid out once for measuring and painting alike (owner preview 1:
/// the bar used to measure it without its letter spacing and overflowed).
fn head_galley(ui: &Ui, head: &str, color: egui::Color32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &head.to_uppercase(),
        0.0,
        egui::TextFormat {
            font_id: font(Weight::Medium, HEAD_TEXT),
            color,
            extra_letter_spacing: 0.12 * HEAD_TEXT,
            ..Default::default()
        },
    );
    ui.fonts_mut(|f| f.layout_job(job))
}

/// The width of one item.
fn item_w(ui: &Ui, label: &str, h: f32) -> f32 {
    (galley(
        ui,
        label,
        font(Weight::Regular, ITEM_TEXT),
        egui::Color32::PLACEHOLDER,
    )
    .size()
    .x + ITEM_PAD * 2.0)
        .max(h)
}

/// Draws one group's items from `x`, returns (new selection index if clicked, end x,
/// pill rect of the selection).
fn items(
    ui: &mut Ui,
    id: Id,
    labels: &[&str],
    selected: Option<usize>,
    mut x: f32,
    y: f32,
    h: f32,
) -> (Option<usize>, f32, Option<Rect>, Response) {
    let t = crate::ds::tokens(ui.ctx());
    let enabled = ui.is_enabled();
    let f = font(Weight::Regular, ITEM_TEXT);
    let mut clicked = None;
    let mut pill = None;
    let mut group: Option<Response> = None;
    for (i, label) in labels.iter().enumerate() {
        let g = galley(ui, label, f.clone(), t.text);
        let w = item_w(ui, label, h);
        let rect = Rect::from_min_size(pos2(x, y), vec2(w, h));
        let r = ui.interact(rect, id.with(i), Sense::click());
        r.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::RadioButton,
                enabled,
                selected == Some(i),
                *label,
            )
        });
        if r.clicked() {
            clicked = Some(i);
        }
        if selected == Some(i) {
            pill = Some(rect);
        }
        let on = selected == Some(i);
        let fg = if on {
            t.on_accent
        } else if r.hovered() {
            t.text
        } else {
            t.dim
        };
        // the label is painted after the pill (by the caller's order) on a later layer
        ui.painter().galley(
            pos2(
                rect.center().x - g.size().x / 2.0,
                rect.center().y - g.size().y / 2.0,
            ),
            g,
            fade(fg, enabled),
        );
        group = Some(match group {
            Some(acc) => acc.union(r),
            None => r,
        });
        x += w + GAP;
    }
    let resp = group.unwrap_or_else(|| ui.interact(Rect::NOTHING, id, Sense::hover()));
    (clicked, x - GAP, pill, resp)
}

/// Paints the sliding pill under the labels: animated from its last place.
fn paint_pill(ui: &Ui, id: Id, target: Rect, shape_idx: egui::layers::ShapeIdx) {
    let t = crate::ds::tokens(ui.ctx());
    let ctx = ui.ctx();
    let x0 = anim(ctx, id.with("pill-x0"), target.min.x, Anim::Std);
    let x1 = anim(ctx, id.with("pill-x1"), target.max.x, Anim::Std);
    let r = Rect::from_x_y_ranges(x0..=x1, target.y_range());
    let fill = fade(t.accent, ui.is_enabled());
    ui.painter().set(
        shape_idx,
        egui::Shape::rect_filled(r, t.radius.button, fill),
    );
}

/// One segmented group.
pub struct Segmented<'a, V: PartialEq + Copy> {
    id: Id,
    value: &'a mut V,
    options: &'a [(V, &'a str)],
    head: Option<&'a str>,
}

impl<'a, V: PartialEq + Copy> Segmented<'a, V> {
    pub fn new(
        id: impl std::hash::Hash + std::fmt::Debug,
        value: &'a mut V,
        options: &'a [(V, &'a str)],
    ) -> Self {
        Self {
            id: Id::unique("ds-seg").with(id),
            value,
            options,
            head: None,
        }
    }

    /// An eyebrow label before the items.
    pub fn head(mut self, head: &'a str) -> Self {
        self.head = Some(head);
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let mut bar = SegmentedBar::new(self.id);
        let labels: Vec<&str> = self.options.iter().map(|o| o.1).collect();
        let mut sel = self.options.iter().position(|o| o.0 == *self.value);
        bar.groups.push(Group {
            head: self.head,
            labels,
            selected: sel,
        });
        let (resp, changed) = bar.paint(ui);
        if let Some((_, i)) = changed {
            sel = Some(i);
        }
        let mut resp = resp;
        if let Some(i) = sel
            && self.options[i].0 != *self.value
        {
            *self.value = self.options[i].0;
            resp.mark_changed();
        }
        resp
    }
}

struct Group<'a> {
    head: Option<&'a str>,
    labels: Vec<&'a str>,
    selected: Option<usize>,
}

/// Several groups in one glass bar, separated by hairlines (the 3D bottom bar). Each group
/// works on an index.
pub struct SegmentedBar<'a> {
    id: Id,
    groups: Vec<Group<'a>>,
    targets: Vec<&'a mut usize>,
}

impl<'a> SegmentedBar<'a> {
    pub fn new(id: impl std::hash::Hash + std::fmt::Debug) -> Self {
        Self {
            id: Id::unique("ds-segbar").with(id),
            groups: Vec::new(),
            targets: Vec::new(),
        }
    }

    /// A group: `head` (eyebrow), the labels and the selected index.
    pub fn group(mut self, head: &'a str, selected: &'a mut usize, labels: &[&'a str]) -> Self {
        self.groups.push(Group {
            head: Some(head),
            labels: labels.to_vec(),
            selected: Some(*selected),
        });
        self.targets.push(selected);
        self
    }

    /// Returns the bar's response (changed when a group changed).
    pub fn show(mut self, ui: &mut Ui) -> Response {
        let (mut resp, changed) = self.paint(ui);
        if let Some((g, i)) = changed
            && let Some(target) = self.targets.get_mut(g)
            && **target != i
        {
            **target = i;
            resp.mark_changed();
        }
        resp
    }

    /// The bar's width in logical px: exactly what [`SegmentedBar::show`] paints.
    pub fn width(&self, ui: &Ui) -> f32 {
        let t = crate::ds::tokens(ui.ctx());
        let h = t.touch(ITEM_H);
        let mut w = INSET;
        for (gi, g) in self.groups.iter().enumerate() {
            if gi > 0 {
                w += SEP_MARGIN * 2.0 + 1.0;
            }
            if let Some(head) = g.head {
                w += HEAD_LEAD + head_galley(ui, head, t.faint).size().x + HEAD_GAP;
            }
            for l in &g.labels {
                w += item_w(ui, l, h) + GAP;
            }
            w -= GAP;
        }
        w + INSET
    }

    /// Paints the bar; returns its response and the (group, index) clicked.
    fn paint(&mut self, ui: &mut Ui) -> (Response, Option<(usize, usize)>) {
        let t = crate::ds::tokens(ui.ctx());
        let h = t.touch(ITEM_H);
        let w = self.width(ui);
        let (outer, _) = ui.allocate_exact_size(vec2(w, h + INSET * 2.0), Sense::hover());
        let r = t.radius.button + INSET;
        crate::ds::surfaces::paint_glass(ui, outer, r, false);
        let p = ui.painter().clone();
        let mut x = outer.min.x + INSET;
        let y = outer.min.y + INSET;
        let mut clicked = None;
        let mut resp: Option<Response> = None;
        for (gi, g) in self.groups.iter().enumerate() {
            if gi > 0 {
                let sx = x + SEP_MARGIN + 0.5;
                p.line_segment(
                    [pos2(sx, y + h / 2.0 - 8.0), pos2(sx, y + h / 2.0 + 8.0)],
                    Stroke::new(1.0, t.line2),
                );
                x += SEP_MARGIN * 2.0 + 1.0;
            }
            if let Some(head) = g.head {
                let gal = head_galley(ui, head, t.faint);
                p.galley(
                    pos2(x + HEAD_LEAD, y + h / 2.0 - gal.size().y / 2.0),
                    gal.clone(),
                    t.faint,
                );
                x += HEAD_LEAD + gal.size().x + HEAD_GAP;
            }
            let pill_slot = p.add(egui::Shape::Noop);
            let gid = self.id.with(gi);
            let (c, end, pill, r) = items(ui, gid, &g.labels, g.selected, x, y, h);
            let shown = c.map_or(pill, |i| {
                // jump the target at once; the pill animates there
                let mut xx = x;
                let mut out = None;
                for (k, l) in g.labels.iter().enumerate() {
                    let ww = item_w(ui, l, h);
                    if k == i {
                        out = Some(Rect::from_min_size(pos2(xx, y), vec2(ww, h)));
                    }
                    xx += ww + GAP;
                }
                out
            });
            if let Some(pr) = shown {
                paint_pill(ui, gid, pr, pill_slot);
            }
            if let Some(i) = c {
                clicked = Some((gi, i));
            }
            resp = Some(match resp {
                Some(acc) => acc.union(r),
                None => r,
            });
            x = end;
        }
        let resp = resp.unwrap_or_else(|| ui.interact(outer, self.id, Sense::hover()));
        (resp, clicked)
    }
}
