//! The navigation rail: the logo tile, the page items, and at the bottom further items and
//! the connection dot.

use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::ds::icon::{self, Icon};

/// One rail or tab-bar item.
#[derive(Clone, Copy, Debug)]
pub struct NavItem<'a, T> {
    pub id: T,
    pub icon: Icon,
    pub label: &'a str,
}

pub struct NavRail<'a, T: Copy + PartialEq> {
    top: &'a [NavItem<'a, T>],
    bottom: &'a [NavItem<'a, T>],
    active: Option<T>,
    logo: Option<T>,
    status: Option<(Color32, &'a str)>,
    status_id: Option<T>,
    head: f32,
}

impl<'a, T: Copy + PartialEq> NavRail<'a, T> {
    /// Rail width on Desktop breakpoints (design spec §4.5).
    pub const WIDTH_DESKTOP: f32 = 64.0;
    /// Rail width on Compact breakpoints (design spec §4.5).
    pub const WIDTH_COMPACT: f32 = 56.0;

    pub fn new(top: &'a [NavItem<'a, T>], bottom: &'a [NavItem<'a, T>], active: Option<T>) -> Self {
        Self {
            top,
            bottom,
            active,
            logo: None,
            status: None,
            status_id: None,
            head: 0.0,
        }
    }

    /// Makes the connection dot clickable, returning `id` (its popover, P8.12.3).
    pub fn status_click(mut self, id: T) -> Self {
        self.status_id = Some(id);
        self
    }

    /// Reserves `h` logical px at the top for the macOS window buttons (P8.12.2, D38): the
    /// logo and the items move down by `h`, and the head band reads as part of the header
    /// (no separator beside it, the header's bottom line continues across).
    pub fn head(mut self, h: f32) -> Self {
        self.head = h.max(0.0);
        self
    }

    /// Where the logo tile sits in a rail at `rect` with a head band of `head` px.
    pub fn logo_rect(rect: Rect, head: f32) -> Rect {
        let logo_side = 34.0;
        Rect::from_min_size(
            pos2(rect.center().x - logo_side / 2.0, rect.min.y + head + 11.0),
            vec2(logo_side, logo_side),
        )
    }

    /// Makes the top logo tile clickable, returning `id` when clicked.
    pub fn logo(mut self, id: T) -> Self {
        self.logo = Some(id);
        self
    }

    /// The connection dot at the very bottom, with its tooltip.
    pub fn status(mut self, color: Color32, tooltip: &'a str) -> Self {
        self.status = Some((color, tooltip));
        self
    }

    /// Paints the rail into `rect`; returns the clicked item's id.
    pub fn show(self, ui: &mut Ui, rect: Rect) -> Option<T> {
        let mut rects = Vec::new();
        self.show_with_rects(ui, rect, &mut rects)
    }

    /// Like [`NavRail::show`], also recording each item's screen rect into `rects` (for
    /// popover anchoring and tests).
    pub fn show_with_rects(self, ui: &mut Ui, rect: Rect, rects: &mut Vec<(T, Rect)>) -> Option<T> {
        let t = crate::ds::tokens(ui.ctx());
        let p = ui.painter();
        p.rect_filled(rect, 0.0, t.surface);
        let line_top = rect.min.y + self.head;
        p.vline(
            rect.max.x - 0.5,
            line_top..=rect.max.y,
            Stroke::new(1.0, t.line),
        );
        if self.head > 0.0 {
            p.hline(rect.x_range(), line_top - 0.5, Stroke::new(1.0, t.line));
        }
        let side = 40.0;
        let x = rect.center().x - side / 2.0;
        let mut clicked = None;
        // logo tile (34px inside top 56px band, matching FL Sidebar.dc.html)
        let logo = Self::logo_rect(rect, self.head);
        if let Some(logo_id) = self.logo {
            let resp = ui
                .interact(logo, egui::Id::unique("ds-rail-logo"), Sense::click())
                .on_hover_text("floorlight"); // i18n-ok: the product name
            if resp.clicked() {
                clicked = Some(logo_id);
            }
        }
        let p = ui.painter();
        p.rect_filled(logo, 9.0, t.accent);
        icon::paint(p, Icon::FlCube, logo.shrink(8.0), t.on_accent, 2.0);
        let mut item = |ui: &mut Ui, it: &NavItem<'a, T>, y: f32| {
            let r = Rect::from_min_size(pos2(x, y), vec2(side, side));
            rects.push((it.id, r));
            let resp = ui
                .interact(
                    r,
                    egui::Id::unique("ds-rail").with(it.label),
                    Sense::click(),
                )
                .on_hover_text(it.label);
            let on = self.active == Some(it.id);
            let p = ui.painter();
            if on {
                p.rect_filled(r, t.radius.input, t.card);
                p.rect_stroke(
                    r,
                    t.radius.input,
                    Stroke::new(1.0, t.line2),
                    StrokeKind::Inside,
                );
            } else if resp.hovered() {
                p.rect_filled(r, t.radius.input, crate::ds::color::alpha(t.card, 0.7));
            }
            let fg = if on || resp.hovered() { t.text } else { t.dim };
            icon::paint(
                p,
                it.icon,
                Rect::from_center_size(r.center(), vec2(20.0, 20.0)),
                fg,
                1.6,
            );
            if resp.clicked() {
                clicked = Some(it.id);
            }
        };
        let mut y = logo.max.y + 22.0;
        for it in self.top {
            item(ui, it, y);
            y += side + 6.0;
        }
        let dot_h = if self.status.is_some() { 28.0 } else { 0.0 };
        let mut y = rect.max.y - 12.0 - dot_h - self.bottom.len() as f32 * (side + 6.0);
        for it in self.bottom {
            item(ui, it, y);
            y += side + 6.0;
        }
        if let Some((c, tip)) = self.status {
            let sep_y = rect.max.y - 12.0 - dot_h - 4.0;
            ui.painter().hline(
                (rect.center().x - 18.0)..=(rect.center().x + 18.0),
                sep_y,
                Stroke::new(1.0, t.line),
            );
            let at = pos2(rect.center().x, rect.max.y - 12.0 - dot_h / 2.0 + 2.0);
            let r = Rect::from_center_size(at, vec2(24.0, 24.0));
            let sense = if self.status_id.is_some() {
                Sense::click()
            } else {
                Sense::hover()
            };
            let resp = ui
                .interact(r, egui::Id::unique("ds-rail-status"), sense)
                .on_hover_text(tip);
            if let Some(id) = self.status_id {
                rects.push((id, r));
                if resp.clicked() {
                    clicked = Some(id);
                }
            }
            crate::ds::surfaces::StatusDot::paint(ui.painter(), at, 8.0, c);
        }
        clicked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item_rects(head: f32) -> Vec<(u8, Rect)> {
        let ctx = egui::Context::default();
        let t = crate::ds::Tokens::fallback();
        crate::ds::apply(&ctx, &t, egui::Visuals::dark());
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0))),
            ..Default::default()
        };
        let top = [NavItem {
            id: 1u8,
            icon: Icon::Box,
            label: "3D",
        }];
        let mut rects = Vec::new();
        let mut out = ctx.run_ui(raw, |ui| {
            let r = Rect::from_min_size(egui::Pos2::ZERO, vec2(64.0, 800.0));
            NavRail::new(&top, &[], None)
                .head(head)
                .show_with_rects(ui, r, &mut rects);
        });
        out.textures_delta.clear();
        rects
    }

    /// P8.12.2 (D38): with the macOS window buttons in the head band, the logo and the
    /// items move below it.
    #[test]
    fn rail_head_reserves_traffic_lights_on_macos() {
        let rail = Rect::from_min_size(egui::Pos2::ZERO, vec2(64.0, 800.0));
        let lights_bottom = 35.0;
        let logo = NavRail::<u8>::logo_rect(rail, 56.0);
        assert!(logo.min.y >= lights_bottom + 8.0, "{logo:?}");
        assert_eq!(NavRail::<u8>::logo_rect(rail, 0.0).min.y, 11.0);
        let plain = item_rects(0.0)[0].1;
        let mac = item_rects(56.0)[0].1;
        assert_eq!(mac.min.y - plain.min.y, 56.0);
    }
}
