//! The settings side navigation: an eyebrow, a title, then groups of items with icons and
//! optional badges.

use egui::{Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::ds::icon::{self, Icon};
use crate::ds::text::{self, Weight, font};

#[derive(Clone, Copy, Debug)]
pub struct SideItem<'a, T> {
    pub id: T,
    pub icon: Icon,
    pub label: &'a str,
    pub badge: Option<&'a str>,
}

#[derive(Clone, Copy, Debug)]
pub struct SideGroup<'a, T> {
    pub title: &'a str,
    pub items: &'a [SideItem<'a, T>],
}

pub struct SideNav<'a, T: Copy + PartialEq> {
    eyebrow: &'a str,
    title: &'a str,
    groups: &'a [SideGroup<'a, T>],
    active: Option<T>,
}

impl<'a, T: Copy + PartialEq> SideNav<'a, T> {
    pub fn new(
        eyebrow: &'a str,
        title: &'a str,
        groups: &'a [SideGroup<'a, T>],
        active: Option<T>,
    ) -> Self {
        Self {
            eyebrow,
            title,
            groups,
            active,
        }
    }

    pub fn show(self, ui: &mut Ui) -> Option<T> {
        let t = crate::ds::tokens(ui.ctx());
        let mut clicked = None;
        ui.label(text::eyebrow(self.eyebrow, &t));
        ui.label(
            egui::RichText::new(self.title)
                .font(font(Weight::Light, t.size.section))
                .color(t.text),
        );
        ui.add_space(t.space[3]);
        for (gi, g) in self.groups.iter().enumerate() {
            if gi > 0 {
                ui.add_space(t.space[3]);
            }
            ui.label(text::eyebrow(g.title, &t));
            ui.add_space(t.space[0]);
            for it in g.items {
                let w = ui.available_width();
                let h = t.touch(38.0);
                let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
                let on = self.active == Some(it.id);
                let p = ui.painter();
                if on {
                    p.rect_filled(r, 9.0, t.card);
                    p.rect_stroke(r, 9.0, Stroke::new(1.0, t.line2), StrokeKind::Inside);
                } else if resp.hovered() {
                    p.rect_filled(r, 9.0, crate::ds::color::alpha(t.card, 0.6));
                }
                let fg = if on || resp.hovered() { t.text } else { t.dim };
                let ir =
                    Rect::from_center_size(pos2(r.min.x + 22.0, r.center().y), vec2(16.0, 16.0));
                icon::paint(p, it.icon, ir, fg, 1.7);
                let g =
                    p.layout_no_wrap(it.label.to_owned(), font(Weight::Regular, t.size.body), fg);
                p.galley(pos2(r.min.x + 40.0, r.center().y - g.size().y / 2.0), g, fg);
                if let Some(b) = it.badge {
                    let bg = p.layout_no_wrap(
                        b.to_owned(),
                        font(Weight::Mono, t.size.eyebrow - 1.0),
                        t.dim,
                    );
                    let br = Rect::from_min_size(
                        pos2(r.max.x - bg.size().x - 20.0, r.center().y - 10.0),
                        vec2(bg.size().x + 12.0, 20.0),
                    );
                    p.rect_filled(br, 999.0, t.line2);
                    p.galley(br.center() - bg.size() / 2.0, bg, t.dim);
                }
                if resp.clicked() {
                    clicked = Some(it.id);
                }
            }
        }
        clicked
    }
}
