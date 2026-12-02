//! A popover under (or above) an anchor rect: panel fill, `line2` border, popover shadow.
//! It closes on a click outside or Escape.

use egui::{Align2, Rect, Stroke, Ui};

/// Where the popover opens relative to its anchor rect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PopoverPlace {
    /// Under the anchor, left-aligned (clamped inside the screen); above it when it does
    /// not fit below.
    #[default]
    Below,
    /// To the right of the anchor, bottom-aligned with the anchor (for items at the bottom
    /// of the navigation rail).
    RightBottom,
    /// To the left of the anchor, bottom-aligned or top-aligned inside the screen (for the
    /// right-edge 3D tool column).
    LeftTop,
}

pub struct Popover {
    id: egui::Id,
    anchor: Rect,
    width: f32,
    place: PopoverPlace,
}

impl Popover {
    pub fn new(id: impl std::hash::Hash + std::fmt::Debug, anchor: Rect) -> Self {
        Self {
            id: egui::Id::unique("ds-popover").with(id),
            anchor,
            width: 240.0,
            place: PopoverPlace::Below,
        }
    }

    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }

    pub fn place(mut self, place: PopoverPlace) -> Self {
        self.place = place;
        self
    }

    /// Shows while `*open`; sets it to `false` on a click outside or Escape.
    pub fn show<R>(
        self,
        ctx: &egui::Context,
        open: &mut bool,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> Option<R> {
        if !*open {
            return None;
        }
        let t = crate::ds::tokens(ctx);
        let screen = ctx.content_rect();
        let (pos, pivot) = match self.place {
            PopoverPlace::Below => {
                let below = self.anchor.max.y + 8.0;
                let x = self
                    .anchor
                    .min
                    .x
                    .min(screen.max.x - self.width - 8.0)
                    .max(screen.min.x + 8.0);
                // flip above the anchor when last frame's height does not fit below
                let h = ctx
                    .memory(|m| m.area_rect(self.id))
                    .map_or(0.0, |r| r.height());
                let above = self.anchor.min.y - 8.0;
                if below + h > screen.max.y - 8.0 && above - h >= screen.min.y + 8.0 {
                    (egui::pos2(x, above), Align2::LEFT_BOTTOM)
                } else {
                    (egui::pos2(x, below), Align2::LEFT_TOP)
                }
            }
            PopoverPlace::RightBottom => {
                let x = (self.anchor.max.x + 8.0)
                    .min(screen.max.x - self.width - 8.0)
                    .max(screen.min.x + 8.0);
                let y = self
                    .anchor
                    .max
                    .y
                    .min(screen.max.y - 12.0)
                    .max(screen.min.y + 40.0);
                (egui::pos2(x, y), Align2::LEFT_BOTTOM)
            }
            PopoverPlace::LeftTop => {
                let x = (self.anchor.min.x - 8.0)
                    .max(screen.min.x + self.width + 8.0)
                    .min(screen.max.x - 8.0);
                let y = self
                    .anchor
                    .min
                    .y
                    .min(screen.max.y - 260.0)
                    .max(screen.min.y + 8.0);
                (egui::pos2(x, y), Align2::RIGHT_TOP)
            }
        };
        let r = egui::Area::new(self.id)
            .order(egui::Order::Foreground)
            .pivot(pivot)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(t.panel)
                    .stroke(Stroke::new(1.0, t.line2))
                    .corner_radius(t.radius.section)
                    .inner_margin(t.space[2])
                    .shadow(egui::Shadow {
                        offset: [0, 24],
                        blur: 60,
                        spread: 0,
                        color: t.shade,
                    })
                    .show(ui, |ui| {
                        ui.set_width(self.width - 2.0 * t.space[2]);
                        add(ui)
                    })
                    .inner
            });
        let outside = ctx.input(|i| i.pointer.any_click())
            && ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| !r.response.rect.contains(p) && !self.anchor.contains(p));
        if outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            *open = false;
        }
        Some(r.inner)
    }
}
