//! The rail's theme switcher popover (P8.3.1, design spec §5.1, `FL Sidebar.dc.html`):
//! three-swatch previews, theme name, dark/light tag, and a link to Settings → Hub.

use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use floorlight_protocol::theme::ThemePalette;

use crate::ds::surfaces::{Popover, PopoverPlace};
use crate::ds::text::{self, Weight, font};

/// What the user clicked inside the theme popover.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThemePopoverOut {
    pub picked: Option<String>,
    pub open_hub_settings: bool,
}

pub struct ThemePopover<'a> {
    pub anchor: Rect,
    pub palettes: &'a [ThemePalette],
    pub active_name: Option<&'a str>,
    pub title: &'a str,
    pub dark_label: &'a str,
    pub light_label: &'a str,
    pub all_themes_label: Option<&'a str>,
    /// The admin locked this device's dark / light theme (ADR 0054): those rows show a
    /// lock instead of their tag and do not pick.
    pub locked_dark: bool,
    pub locked_light: bool,
    /// Shown under the title while a base is locked.
    pub locked_hint: &'a str,
}

fn srgb(c: [f32; 4]) -> Color32 {
    egui::Rgba::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]).into()
}

impl ThemePopover<'_> {
    pub fn show(
        self,
        ctx: &egui::Context,
        open: &mut bool,
        rects: &mut Vec<(String, Rect)>,
    ) -> ThemePopoverOut {
        rects.clear();
        let mut out = ThemePopoverOut::default();
        if !*open {
            return out;
        }
        let t = crate::ds::tokens(ctx);
        // under the theme button in the navigation tabs (design system v2); beside it when
        // the anchor sits low on the screen
        let place = if self.anchor.center().y < ctx.content_rect().center().y {
            PopoverPlace::Below
        } else {
            PopoverPlace::RightBottom
        };
        let close_after = Popover::new("rail-theme", self.anchor)
            .width(248.0)
            .place(place)
            .show(ctx, open, |ui: &mut Ui| {
                let mut picked_any = false;
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    ui.label(text::eyebrow(self.title, &t));
                });
                ui.add_space(6.0);
                if self.locked_dark || self.locked_light {
                    ui.horizontal(|ui| {
                        ui.add_space(6.0);
                        crate::ds::icon::show(ui, crate::ds::icon::Icon::Lock, 14.0, t.dim);
                        ui.label(text::small(self.locked_hint, &t).color(t.dim));
                    });
                    ui.add_space(4.0);
                }
                for pal in self.palettes {
                    let (name, dark) = (pal.name.as_ref(), &pal.dark);
                    let locked = if *dark {
                        self.locked_dark
                    } else {
                        self.locked_light
                    };
                    let active = self.active_name == Some(name);
                    let (r, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
                    rects.push((name.to_owned(), r));
                    let p = ui.painter();
                    if active || (resp.hovered() && !locked) {
                        p.rect_filled(r, 9.0, t.card);
                    }
                    // 3-swatch strip (bg, card, accent)
                    let (c1, c2, c3) = (srgb(pal.background), srgb(pal.card), srgb(pal.accent));
                    let sw = Rect::from_min_size(
                        pos2(r.min.x + 8.0, r.center().y - 11.0),
                        vec2(44.0, 22.0),
                    );
                    let s1 = Rect::from_min_max(sw.min, pos2(sw.min.x + 16.0, sw.max.y));
                    let s2 = Rect::from_min_max(
                        pos2(sw.min.x + 16.0, sw.min.y),
                        pos2(sw.min.x + 32.0, sw.max.y),
                    );
                    let s3 = Rect::from_min_max(pos2(sw.min.x + 32.0, sw.min.y), sw.max);
                    p.rect_filled(
                        s1,
                        egui::CornerRadius {
                            nw: 5,
                            sw: 5,
                            ne: 0,
                            se: 0,
                        },
                        c1,
                    );
                    p.rect_filled(s2, 0.0, c2);
                    p.rect_filled(
                        s3,
                        egui::CornerRadius {
                            nw: 0,
                            sw: 0,
                            ne: 5,
                            se: 5,
                        },
                        c3,
                    );
                    p.rect_stroke(sw, 5.0, Stroke::new(1.0, t.line2), StrokeKind::Inside);

                    let mode = if *dark {
                        self.dark_label
                    } else {
                        self.light_label
                    };
                    let mg = p.layout_no_wrap(
                        mode.to_owned(),
                        font(Weight::Regular, t.size.eyebrow - 1.0),
                        t.faint,
                    );
                    let ng = p.layout_no_wrap(
                        (*name).to_owned(),
                        font(
                            if active {
                                Weight::Medium
                            } else {
                                Weight::Regular
                            },
                            t.size.body,
                        ),
                        t.text,
                    );
                    p.galley(
                        pos2(sw.max.x + 10.0, r.center().y - ng.size().y / 2.0),
                        ng,
                        t.text,
                    );
                    if locked {
                        let ir = Rect::from_center_size(
                            pos2(r.max.x - 8.0 - 7.0, r.center().y),
                            vec2(14.0, 14.0),
                        );
                        crate::ds::icon::paint(p, crate::ds::icon::Icon::Lock, ir, t.faint, 1.7);
                    } else {
                        p.galley(
                            pos2(
                                r.max.x - 8.0 - mg.size().x,
                                r.center().y - mg.size().y / 2.0,
                            ),
                            mg,
                            t.faint,
                        );
                    }
                    if resp.clicked() && !locked {
                        out.picked = Some((*name).to_owned());
                        picked_any = true;
                    }
                }
                if let Some(link) = self.all_themes_label {
                    ui.add_space(4.0);
                    let (sep, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                    ui.painter()
                        .hline(sep.x_range(), sep.center().y, Stroke::new(1.0, t.line));
                    ui.add_space(4.0);
                    let (lr, lresp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                    let col = if lresp.hovered() { t.text } else { t.dim };
                    let lg = ui.painter().layout_no_wrap(
                        link.to_owned(),
                        font(Weight::Regular, t.size.small),
                        col,
                    );
                    ui.painter().galley(
                        pos2(lr.min.x + 8.0, lr.center().y - lg.size().y / 2.0),
                        lg,
                        col,
                    );
                    if lresp.clicked() {
                        out.open_hub_settings = true;
                        picked_any = true;
                    }
                }
                picked_any
            });
        if close_after == Some(true) {
            *open = false;
        }
        out
    }
}
