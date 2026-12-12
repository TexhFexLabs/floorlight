//! The page header: breadcrumb (house ▾ / page), the search field with its shortcut, the
//! Home Assistant chip, the bell with a count badge and the identity block.

use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::ds::icon::{self, Icon};
use crate::ds::layout::Breakpoint;
use crate::ds::surfaces::{Avatar, Chip, Pill};
use crate::ds::text::{Weight, font};

/// Most widgets the header can show (house, search, HA chip, mismatch pill, bell, the
/// traffic lights); a fixed array so the drag test needs no heap.
const MAX_HOT: usize = 8;

/// What was clicked in the header, and where its widgets are (the window drag area of the
/// macOS title bar, P8.12.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeaderOut {
    pub house: bool,
    pub house_rect: Rect,
    pub search: bool,
    pub search_rect: Rect,
    pub ha: bool,
    pub ha_rect: Rect,
    pub bell: bool,
    pub bell_rect: Rect,
    /// The whole header bar.
    pub rect: Rect,
    hot: [Rect; MAX_HOT],
    hot_n: usize,
}

impl Default for HeaderOut {
    fn default() -> Self {
        Self {
            house: false,
            house_rect: Rect::NOTHING,
            search: false,
            search_rect: Rect::NOTHING,
            ha: false,
            ha_rect: Rect::NOTHING,
            bell: false,
            bell_rect: Rect::NOTHING,
            rect: Rect::NOTHING,
            hot: [Rect::NOTHING; MAX_HOT],
            hot_n: 0,
        }
    }
}

impl HeaderOut {
    fn hot(&mut self, r: Rect) {
        if self.hot_n < MAX_HOT {
            self.hot[self.hot_n] = r;
            self.hot_n += 1;
        }
    }

    /// Whether a press at `p` should drag the window: inside the header and on none of its
    /// widgets (D38).
    pub fn drag_at(&self, p: egui::Pos2) -> bool {
        self.rect.contains(p) && !self.hot[..self.hot_n].iter().any(|r| r.contains(p))
    }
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
    /// Where the macOS window buttons sit (P8.12.2); the breadcrumb starts right of them.
    pub traffic_lights: Option<Rect>,
}

impl Header<'_> {
    /// Header height on Desktop breakpoints (design spec §4.5).
    pub const HEIGHT_DESKTOP: f32 = 56.0;
    /// Header height on Compact and Phone breakpoints (design spec §4.5).
    pub const HEIGHT_COMPACT: f32 = 48.0;

    pub fn show(self, ui: &mut Ui, rect: Rect) -> HeaderOut {
        let t = crate::ds::tokens(ui.ctx());
        let bp = Breakpoint::of(ui.ctx().content_rect().size());
        let mut out = HeaderOut {
            rect,
            ..HeaderOut::default()
        };
        if let Some(l) = self.traffic_lights {
            out.hot(l.expand(4.0));
        }
        let p = ui.painter();
        p.rect_filled(rect, 0.0, t.surface);
        let cy = rect.center().y;
        let mut x = rect.min.x + t.page_margin(rect.width());
        if let Some(l) = self.traffic_lights {
            x = x.max(l.max.x + t.space[4]);
        }
        // the logo mark, then the house switcher (design system v2: no rail)
        let logo = Rect::from_min_size(pos2(x, cy - 12.0), vec2(24.0, 24.0));
        p.rect_filled(logo, t.radius.button, t.accent);
        icon::paint(p, Icon::FlCube, logo.shrink(4.0), t.on_accent, 1.6);
        x = logo.max.x + t.space[2];
        let slash = p.layout_no_wrap("/".to_owned(), font(Weight::Regular, t.size.title), t.line2);
        let sw = slash.size().x;
        p.galley(pos2(x, cy - slash.size().y / 2.0), slash, t.line2);
        x += sw + t.space[2];
        // breadcrumb
        let hg = p.layout_no_wrap(
            self.house.to_owned(),
            font(Weight::Medium, t.size.body),
            t.text,
        );
        let house_r = Rect::from_min_size(pos2(x, cy - 14.0), vec2(hg.size().x + 22.0, 28.0));
        out.house_rect = house_r;
        out.hot(house_r);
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
        // the navigation tabs (or the phone's tab bar) name the page
        let _ = self.page;
        let left_end = x;
        // right side, from the right edge
        let mut rx = rect.max.x - t.space[4];
        let child = |rx: &mut f32, w: f32, ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
            let r = Rect::from_min_max(pos2(*rx - w, rect.min.y), pos2(*rx, rect.max.y));
            let mut c = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(r)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            add(&mut c);
            *rx = c.min_rect().min.x - t.space[2];
        };
        if bp == Breakpoint::Desktop {
            let p = ui.painter();
            let dg = p.layout_no_wrap(
                self.device.to_owned(),
                font(Weight::Medium, t.size.small),
                t.text,
            );
            let rg = p.layout_no_wrap(
                self.role.to_owned(),
                font(Weight::Regular, t.size.small - 0.5),
                t.dim,
            );
            let text_w = dg.size().x.max(rg.size().x);
            let total_h = dg.size().y + rg.size().y + 2.0;
            let text_x = rx - text_w;
            let text_y = cy - total_h / 2.0;
            p.galley(pos2(text_x, text_y), dg.clone(), t.text);
            p.galley(pos2(text_x, text_y + dg.size().y + 2.0), rg, t.dim);
            let av_x = text_x - 10.0 - 32.0;
            let av_r = Rect::from_min_size(pos2(av_x, cy - 16.0), vec2(32.0, 32.0));
            let mut av_ui = ui.new_child(egui::UiBuilder::new().max_rect(av_r));
            Avatar::new(self.initials).show(&mut av_ui);
            rx = av_x - t.space[3];
        }
        child(&mut rx, 40.0, ui, &mut |ui| {
            let r = crate::ds::widgets::IconButton::new(Icon::Bell)
                .size(32.0)
                .show(ui);
            out.bell = r.clicked();
            out.bell_rect = r.rect;
            out.hot(r.rect);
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
        if bp != Breakpoint::Phone {
            child(&mut rx, 180.0, ui, &mut |ui| {
                let r = Chip::new(self.ha_label)
                    .dot(self.ha_status)
                    .show(ui)
                    .interact(Sense::click());
                out.ha = r.clicked();
                out.ha_rect = r.rect;
                out.hot(r.rect);
            });
        }
        if let Some(mismatch) = self.version_mismatch {
            child(&mut rx, 220.0, ui, &mut |ui| {
                let r = Pill::new(mismatch, t.warn).show(ui);
                out.hot(r.rect);
            });
        }
        let search_space = rx - left_end - 32.0;
        if bp == Breakpoint::Desktop && search_space >= 140.0 {
            let w = 420.0_f32.min(search_space);
            let cx = ((left_end + rx) * 0.5).clamp(left_end + 16.0 + w * 0.5, rx - 16.0 - w * 0.5);
            let r = Rect::from_center_size(pos2(cx, cy), vec2(w, t.control.m));
            let resp = ui.interact(r, egui::Id::unique("ds-header-search"), Sense::click());
            out.search = resp.clicked();
            out.search_rect = r;
            out.hot(r);
            let p = ui.painter();
            p.rect_filled(
                r,
                t.radius.input,
                if resp.hovered() { t.card } else { t.panel },
            );
            p.rect_stroke(
                r,
                t.radius.input,
                Stroke::new(1.0, if resp.hovered() { t.line2 } else { t.line }),
                StrokeKind::Inside,
            );
            icon::paint(
                p,
                Icon::Search,
                Rect::from_center_size(pos2(r.min.x + 18.0, cy), vec2(15.0, 15.0)),
                t.dim,
                1.5,
            );
            let k = p.layout_no_wrap(
                self.shortcut.to_owned(),
                font(Weight::Mono, t.size.eyebrow),
                t.dim,
            );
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
            child(&mut rx, 40.0, ui, &mut |ui| {
                let r = crate::ds::widgets::IconButton::new(Icon::Search)
                    .size(32.0)
                    .show(ui);
                out.search = r.clicked();
                out.search_rect = r.rect;
                out.hot(r.rect);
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
        run_header_full(size, mismatch, None).0
    }

    fn run_header_full(
        size: egui::Vec2,
        mismatch: Option<&str>,
        lights: Option<Rect>,
    ) -> (Vec<String>, HeaderOut) {
        let ctx = egui::Context::default();
        let t = crate::ds::Tokens::fallback();
        crate::ds::apply(&ctx, &t, egui::Visuals::dark());
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        };
        let mut hout = HeaderOut::default();
        let mut out = ctx.run_ui(raw, |ui| {
            let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(size.x, 56.0));
            let o = Header {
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
                traffic_lights: lights,
            }
            .show(ui, rect);
            hout = o;
        });
        out.textures_delta.clear();
        (collect_text(&out.shapes), hout)
    }

    /// P8.12.2 (D38): the empty header drags the window; its widgets and the traffic
    /// lights do not.
    #[test]
    fn header_drag_area_excludes_widgets() {
        let lights = Rect::from_min_max(pos2(20.0, 21.0), pos2(74.0, 35.0));
        let (_, out) = run_header_full(vec2(1440.0, 900.0), None, Some(lights));
        assert_eq!(out.rect.height(), 56.0);
        // the hot widgets
        for r in [out.house_rect, out.bell_rect, out.search_rect] {
            assert!(r.is_positive(), "widget rect missing: {out:?}");
            assert!(!out.drag_at(r.center()), "{r:?} must not drag");
        }
        assert!(
            !out.drag_at(lights.center()),
            "the traffic lights must not drag"
        );
        // empty space between the breadcrumb and the search field, and above the widgets
        let gap = pos2(
            (out.house_rect.max.x + out.search_rect.min.x) * 0.5 + 60.0,
            28.0,
        );
        assert!(
            out.drag_at(gap),
            "empty header at {gap:?} must drag: {out:?}"
        );
        assert!(out.drag_at(pos2(out.search_rect.center().x, 3.0)));
        // below the header: never
        assert!(!out.drag_at(pos2(gap.x, 80.0)));
    }

    /// P8.12.2: the breadcrumb starts right of the traffic lights.
    #[test]
    fn breadcrumb_leaves_the_traffic_lights_free() {
        let lights = Rect::from_min_max(pos2(20.0, 21.0), pos2(74.0, 35.0));
        let (_, out) = run_header_full(vec2(1440.0, 900.0), None, Some(lights));
        assert!(out.house_rect.min.x >= lights.max.x + 8.0, "{out:?}");
        let (_, plain) = run_header_full(vec2(1440.0, 900.0), None, None);
        assert!(plain.house_rect.min.x < out.house_rect.min.x);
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
