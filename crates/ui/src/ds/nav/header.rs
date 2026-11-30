//! The page header: breadcrumb (house ▾ / page), the search field with its shortcut, the
//! Home Assistant chip, the bell with a count badge and the identity block.

use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::ds::icon::{self, Icon};
use crate::ds::layout::Breakpoint;
use crate::ds::surfaces::{Avatar, Chip, Pill};
use crate::ds::text::{self, Weight, font};

/// What was clicked in the header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeaderOut {
    pub house: bool,
    pub search: bool,
    pub ha: bool,
    pub bell: bool,
}

pub struct Header<'a> {
    pub house: &'a str,
    pub page: &'a str,
    pub search_hint: &'a str,
    pub shortcut: &'a str,
    pub ha_label: &'a str,
    pub ha_status: Color32,
    pub notices: usize,
    pub initials: &'a str,
    pub device: &'a str,
    pub role: &'a str,
    /// Hub vs. client version mismatch banner shown prominently in the header (P8.3.3, review focus 4).
    pub version_mismatch: Option<&'a str>,
}

impl Header<'_> {
    pub fn show(self, ui: &mut Ui, rect: Rect) -> HeaderOut {
        let t = crate::ds::tokens(ui.ctx());
        let bp = Breakpoint::of(ui.ctx().content_rect().size());
        let mut out = HeaderOut::default();
        let p = ui.painter();
        p.hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, t.line));
        let cy = rect.center().y;
        // breadcrumb
        let hg = p.layout_no_wrap(
            self.house.to_owned(),
            font(Weight::Medium, t.size.body),
            t.text,
        );
        let mut x = rect.min.x + t.space[4];
        let house_r = Rect::from_min_size(pos2(x, cy - 14.0), vec2(hg.size().x + 22.0, 28.0));
        let hr = ui.interact(house_r, egui::Id::unique("ds-header-house"), Sense::click());
        out.house = hr.clicked();
        let p = ui.painter();
        p.galley(pos2(x, cy - hg.size().y / 2.0), hg.clone(), t.text);
        icon::paint(
            p,
            Icon::ChevronDown,
            Rect::from_center_size(pos2(x + hg.size().x + 10.0, cy), vec2(12.0, 12.0)),
            t.dim,
            2.0,
        );
        x += hg.size().x + 26.0;
        let sep = p.layout_no_wrap("/".to_owned(), font(Weight::Regular, t.size.body), t.faint);
        p.galley(pos2(x, cy - sep.size().y / 2.0), sep, t.faint);
        x += 14.0;
        let pg = p.layout_no_wrap(
            self.page.to_owned(),
            font(Weight::Regular, t.size.body),
            t.dim,
        );
        p.galley(pos2(x, cy - pg.size().y / 2.0), pg, t.dim);
        // right side, from the right edge
        let mut rx = rect.max.x - t.space[4];
        let mut child = |w: f32, ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
            let r = Rect::from_min_max(pos2(rx - w, rect.min.y), pos2(rx, rect.max.y));
            let mut c = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(r)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            add(&mut c);
            rx = c.min_rect().min.x - t.space[2];
        };
        if bp == Breakpoint::Desktop {
            child(200.0, ui, &mut |ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(self.device)
                            .font(font(Weight::Medium, t.size.small))
                            .color(t.text),
                    );
                    ui.label(text::small(self.role, &t));
                });
                Avatar::new(self.initials).show(ui);
            });
        }
        child(40.0, ui, &mut |ui| {
            let r = crate::ds::widgets::IconButton::new(Icon::Bell)
                .size(32.0)
                .show(ui);
            out.bell = r.clicked();
            if self.notices > 0 {
                let at = r.rect.right_top() + vec2(-6.0, 6.0);
                ui.painter().circle_filled(at, 7.0, t.alert);
                let g = ui.painter().layout_no_wrap(
                    self.notices.min(99).to_string(),
                    font(Weight::SemiBold, 9.5),
                    t.on_accent,
                );
                ui.painter().galley(at - g.size() / 2.0, g, Color32::WHITE); // style-ok: badge text
            }
        });
        child(180.0, ui, &mut |ui| {
            out.ha = Chip::new(self.ha_label)
                .dot(self.ha_status)
                .show(ui)
                .interact(Sense::click())
                .clicked();
        });
        if let Some(mismatch) = self.version_mismatch {
            child(220.0, ui, &mut |ui| {
                Pill::new(mismatch, t.warn).show(ui);
            });
        }
        if bp == Breakpoint::Desktop {
            let w = 280.0_f32.min(rx - x - 40.0).max(120.0);
            let r = Rect::from_min_size(pos2(rx - w, cy - 17.0), vec2(w, 34.0));
            let resp = ui.interact(r, egui::Id::unique("ds-header-search"), Sense::click());
            out.search = resp.clicked();
            let p = ui.painter();
            p.rect_filled(
                r,
                t.radius.input,
                if resp.hovered() { t.card } else { t.surface },
            );
            p.rect_stroke(
                r,
                t.radius.input,
                Stroke::new(1.0, t.line2),
                StrokeKind::Inside,
            );
            icon::paint(
                p,
                Icon::Search,
                Rect::from_center_size(pos2(r.min.x + 18.0, cy), vec2(15.0, 15.0)),
                t.dim,
                1.8,
            );
            let k = p.layout_no_wrap(self.shortcut.to_owned(), font(Weight::Mono, 11.0), t.dim);
            // the hint is cut with an ellipsis before the shortcut
            let mut job = egui::text::LayoutJob::simple_singleline(
                self.search_hint.to_owned(),
                font(Weight::Regular, t.size.small),
                t.faint,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(
                (r.width() - 34.0 - k.size().x - 30.0).max(0.0),
            );
            let g = p.layout_job(job);
            p.galley(pos2(r.min.x + 34.0, cy - g.size().y / 2.0), g, t.faint);
            let kr = Rect::from_min_size(
                pos2(r.max.x - k.size().x - 18.0, cy - 10.0),
                vec2(k.size().x + 10.0, 20.0),
            );
            p.rect_stroke(kr, 5.0, Stroke::new(1.0, t.line2), StrokeKind::Inside);
            p.galley(kr.center() - k.size() / 2.0, k, t.dim);
        } else {
            child(40.0, ui, &mut |ui| {
                out.search = crate::ds::widgets::IconButton::new(Icon::Search)
                    .size(32.0)
                    .show(ui)
                    .clicked();
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect_text(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        fn walk(s: &egui::Shape, out: &mut Vec<String>) {
            match s {
                egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::Shape::Vec(v) => {
                    for c in v {
                        walk(c, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for cs in shapes {
            walk(&cs.shape, &mut out);
        }
        out
    }

    fn run_header(size: egui::Vec2, mismatch: Option<&str>) -> Vec<String> {
        let ctx = egui::Context::default();
        let t = crate::ds::Tokens::fallback();
        crate::style::apply(&ctx, &t, egui::Visuals::dark());
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(size.x, 56.0));
            Header {
                house: "Unser Zuhause",
                page: "3D-Ansicht",
                search_hint: "Suchen",
                shortcut: "Ctrl K",
                ha_label: "Home Assistant",
                ha_status: t.ok,
                notices: 2,
                initials: "WF",
                device: "Wanddisplay Flur",
                role: "Hub mit App · Admin",
                version_mismatch: mismatch,
            }
            .show(ui, rect);
        });
        out.textures_delta.clear();
        collect_text(&out.shapes)
    }

    /// P8.3.3: desktop header renders the device name, initials and role.
    #[test]
    fn header_shows_name_and_role() {
        let texts = run_header(vec2(1440.0, 900.0), None);
        assert!(
            texts.iter().any(|s| s.contains("Wanddisplay Flur")),
            "device name missing: {texts:?}"
        );
        assert!(
            texts.iter().any(|s| s.contains("Hub mit App · Admin")),
            "role missing: {texts:?}"
        );
        assert!(
            texts.iter().any(|s| s == "WF"),
            "initials missing: {texts:?}"
        );
    }

    /// Review focus 4 (P8.3.3): a hub/client version mismatch is visible in the new header.
    #[test]
    fn version_mismatch_banner_visible_in_new_header() {
        for size in [vec2(1440.0, 900.0), vec2(800.0, 480.0)] {
            let texts = run_header(size, Some("Hub 0.2.0 / 0.1.0"));
            assert!(
                texts.iter().any(|s| s.contains("Hub 0.2.0 / 0.1.0")),
                "mismatch missing at {size:?}: {texts:?}"
            );
        }
    }
}
