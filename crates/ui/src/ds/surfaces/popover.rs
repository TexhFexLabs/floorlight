//! A popover under (or above) an anchor rect: panel fill, `line2` border, popover shadow.
//! It closes on a click outside or Escape.

use egui::{Rect, Stroke, Ui};

pub struct Popover {
    id: egui::Id,
    anchor: Rect,
    width: f32,
}

impl Popover {
    pub fn new(id: impl std::hash::Hash + std::fmt::Debug, anchor: Rect) -> Self {
        Self {
            id: egui::Id::unique("ds-popover").with(id),
            anchor,
            width: 240.0,
        }
    }

    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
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
        let below = self.anchor.max.y + 8.0;
        let x = self
            .anchor
            .min
            .x
            .min(screen.max.x - self.width - 8.0)
            .max(screen.min.x + 8.0);
        let r = egui::Area::new(self.id)
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(x, below))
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
