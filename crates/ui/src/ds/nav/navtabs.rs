//! Navigation tabs under the header (design system v2 §5): underlined text tabs for the
//! pages on Desktop and Compact, plus trailing icon actions (the theme menu). They replace
//! the v1 navigation rail.

use egui::{Rect, Sense, Stroke, Ui, pos2, vec2};

use super::NavItem;
use crate::ds::text::{Weight, font};

/// The tab row: `items` left-aligned, `actions` (icon buttons) right-aligned.
pub struct NavTabs<'a, T: Copy + PartialEq> {
    items: &'a [NavItem<'a, T>],
    actions: &'a [NavItem<'a, T>],
    active: Option<T>,
    left: f32,
}

impl<'a, T: Copy + PartialEq> NavTabs<'a, T> {
    /// The row's height.
    pub const HEIGHT: f32 = 44.0;

    pub fn new(
        items: &'a [NavItem<'a, T>],
        actions: &'a [NavItem<'a, T>],
        active: Option<T>,
    ) -> Self {
        Self {
            items,
            actions,
            active,
            left: 0.0,
        }
    }

    /// Where the first tab starts (aligned with the header's content).
    pub fn left(mut self, x: f32) -> Self {
        self.left = x;
        self
    }

    /// Draws the row into `rect`; every item's rect goes into `rects`. Returns the clicked
    /// item.
    pub fn show(self, ui: &mut Ui, rect: Rect, rects: &mut Vec<(T, Rect)>) -> Option<T> {
        let t = crate::ds::tokens(ui.ctx());
        let p = ui.painter();
        p.rect_filled(rect, 0.0, t.surface);
        p.hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, t.line));
        let mut clicked = None;
        let mut x = rect.min.x + self.left.max(t.space[3]) - t.space[2];
        let pad = t.space[2] + 2.0;
        let item_h = t.control.m;
        for (i, it) in self.items.iter().enumerate() {
            let g = ui.painter().layout_no_wrap(
                it.label.to_owned(),
                font(Weight::Medium, t.size.body),
                t.text,
            );
            let w = g.size().x + 2.0 * pad;
            let r = Rect::from_min_size(pos2(x, rect.min.y), vec2(w, rect.height()));
            rects.push((it.id, r));
            let resp = ui.interact(r, egui::Id::unique("ds-navtab").with(i), Sense::click());
            resp.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::Role::Tab,
                    true,
                    self.active == Some(it.id),
                    it.label,
                )
            });
            let on = self.active == Some(it.id);
            let hover = crate::ds::motion::anim_bool(
                ui.ctx(),
                resp.id.with("hover"),
                resp.hovered(),
                crate::ds::motion::Anim::Fast,
            );
            let pill = Rect::from_center_size(r.center(), vec2(w, item_h));
            ui.painter().rect_filled(
                pill,
                t.radius.button,
                crate::ds::color::alpha(t.card, hover),
            );
            let fg = if on {
                t.text
            } else {
                crate::ds::color::mix_oklab(t.dim, t.text, hover)
            };
            ui.painter()
                .galley(pos2(r.min.x + pad, r.center().y - g.size().y / 2.0), g, fg);
            if on {
                let y = rect.max.y - 1.0;
                ui.painter().line_segment(
                    [pos2(r.min.x + pad - 2.0, y), pos2(r.max.x - pad + 2.0, y)],
                    Stroke::new(2.0, t.text),
                );
            }
            if resp.clicked() {
                clicked = Some(it.id);
            }
            x += w;
        }
        let mut rx = rect.max.x - t.space[3];
        for it in self.actions.iter().rev() {
            let side = t.touch(t.control.m);
            let r =
                Rect::from_center_size(pos2(rx - side / 2.0, rect.center().y), vec2(side, side));
            rects.push((it.id, r));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
            let resp = crate::ds::widgets::IconButton::new(it.icon)
                .size(t.control.m)
                .tooltip(it.label)
                .selected(self.active == Some(it.id))
                .show(&mut child);
            if resp.clicked() {
                clicked = Some(it.id);
            }
            rx -= side + t.space[1];
        }
        clicked
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ds::icon::Icon;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Id {
        A,
        B,
        Theme,
    }

    #[test]
    fn tabs_record_their_rects_and_fit_the_row() {
        let ctx = egui::Context::default();
        crate::ds::apply(&ctx, &crate::ds::Tokens::fallback(), egui::Visuals::dark());
        let items = [
            NavItem {
                id: Id::A,
                icon: Icon::Box,
                label: "3D",
            },
            NavItem {
                id: Id::B,
                icon: Icon::List,
                label: "Geräte",
            },
        ];
        let actions = [NavItem {
            id: Id::Theme,
            icon: Icon::Sun,
            label: "Theme",
        }];
        let row = Rect::from_min_size(egui::pos2(0.0, 56.0), vec2(800.0, NavTabs::<Id>::HEIGHT));
        let mut rects = Vec::new();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            NavTabs::new(&items, &actions, Some(Id::A)).show(ui, row, &mut rects);
        });
        out.textures_delta.clear();
        assert_eq!(rects.len(), 3);
        for (_, r) in &rects {
            assert!(row.expand(1.0).contains_rect(*r), "{r:?} outside {row:?}");
        }
        let a = rects.iter().find(|(id, _)| *id == Id::A).unwrap().1;
        let b = rects.iter().find(|(id, _)| *id == Id::B).unwrap().1;
        assert!(a.max.x <= b.min.x + 0.5, "tabs do not overlap");
    }
}
