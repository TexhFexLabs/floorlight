//! Screen chrome placement (phase 6 plan, Task 5.F.1): the fixed 2D furniture (menus,
//! HUD, legend, floor switcher, buttons) is stacked into named corner slots, so two
//! elements never share a spot.

/// Gap between stacked elements and margin to the free rect's edge (logical px).
pub const CHROME_GAP: f32 = 8.0;

/// A corner (or the top centre) of the free screen area.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Slot {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Slot {
    const ALL: usize = 5;

    fn index(self) -> usize {
        self as usize
    }

    fn pivot(self) -> egui::Align2 {
        match self {
            Slot::TopLeft => egui::Align2::LEFT_TOP,
            Slot::TopCenter => egui::Align2::CENTER_TOP,
            Slot::TopRight => egui::Align2::RIGHT_TOP,
            Slot::BottomLeft => egui::Align2::LEFT_BOTTOM,
            Slot::BottomRight => egui::Align2::RIGHT_BOTTOM,
        }
    }
}

/// Places chrome areas for one frame. Elements of a slot stack in call order: top slots
/// downward, bottom slots upward. An element's size is the one egui measured in the last
/// frame, so a newly shown element may overlap for its first frame only.
#[derive(Clone, Debug)]
pub struct Chrome {
    free: egui::Rect,
    used: [f32; Slot::ALL],
}

impl Default for Chrome {
    fn default() -> Self {
        Self {
            free: egui::Rect::EVERYTHING,
            used: [0.0; Slot::ALL],
        }
    }
}

impl Chrome {
    /// Starts a frame; `free` is the rect the panels left for the 3D view.
    pub fn begin(&mut self, free: egui::Rect) {
        self.free = free;
        self.used = [0.0; Slot::ALL];
    }

    /// The free rect of this frame.
    pub fn free(&self) -> egui::Rect {
        self.free
    }

    /// Shows `add` in an `egui::Area` with id `id`, as the next element of `slot`, and
    /// stacks the following elements of that slot past its measured rect.
    pub fn show<R>(
        &mut self,
        ctx: &egui::Context,
        slot: Slot,
        id: &str,
        add: impl FnOnce(&mut egui::Ui) -> R,
    ) -> egui::InnerResponse<R> {
        self.show_with(ctx, slot, id, |a| a, add)
    }

    /// Like [`Chrome::show`], with `configure` applied to the area (order, interactable).
    pub fn show_with<R>(
        &mut self,
        ctx: &egui::Context,
        slot: Slot,
        id: &str,
        configure: impl FnOnce(egui::Area) -> egui::Area,
        add: impl FnOnce(&mut egui::Ui) -> R,
    ) -> egui::InnerResponse<R> {
        let i = slot.index();
        let offset = CHROME_GAP + self.used[i];
        let f = self.free;
        let pos = match slot {
            Slot::TopLeft => egui::pos2(f.left() + CHROME_GAP, f.top() + offset),
            Slot::TopCenter => egui::pos2(f.center().x, f.top() + offset),
            Slot::TopRight => egui::pos2(f.right() - CHROME_GAP, f.top() + offset),
            Slot::BottomLeft => egui::pos2(f.left() + CHROME_GAP, f.bottom() - offset),
            Slot::BottomRight => egui::pos2(f.right() - CHROME_GAP, f.bottom() - offset),
        };
        let area = egui::Area::new(egui::Id::unique(id))
            .pivot(slot.pivot())
            .fixed_pos(pos);
        let r = configure(area).show(ctx, add);
        self.used[i] += r.response.rect.height() + CHROME_GAP;
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bottom_left_stacks_upward() {
        let ctx = egui::Context::default();
        let mut c = Chrome::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 480.0));
        let mut rects = Vec::new();
        for _ in 0..1 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    c.begin(screen);
                    for id in ["a", "b"] {
                        c.show(ui.ctx(), Slot::BottomLeft, id, |ui| {
                            ui.allocate_exact_size(egui::vec2(100.0, 40.0), egui::Sense::hover());
                        });
                    }
                },
            );
            out.textures_delta.clear();
        }
        for id in ["a", "b"] {
            rects.push(ctx.memory(|m| m.area_rect(egui::Id::unique(id))).unwrap());
        }
        assert!(!rects[0].intersects(rects[1]), "{rects:?}");
        assert!(rects[1].bottom() < rects[0].top());
        assert!((rects[0].bottom() - (480.0 - CHROME_GAP)).abs() < 0.5);
    }
}
