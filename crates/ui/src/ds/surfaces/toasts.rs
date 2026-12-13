//! The toast host (design system v2 §4, ADR 0061): short notices stacked at the bottom
//! right of the stage (bottom centre above the tab bar on a phone), each with a status
//! icon and a close button, gone after their time. It replaces the v1 one-off notices
//! drawn at fixed heights.

use egui::{Align2, Rect, Stroke, pos2, vec2};

use super::BannerKind;
use crate::ds::icon::{self, Icon};
use crate::ds::text;

/// At most this many toasts show at once (the newest).
const MAX_SHOWN: usize = 3;

#[derive(Clone, Debug, PartialEq)]
struct Item {
    id: u64,
    kind: BannerKind,
    text: String,
    until_ms: u64,
}

/// The open toasts.
#[derive(Clone, Debug, Default)]
pub struct Toasts {
    items: Vec<Item>,
    next_id: u64,
}

impl Toasts {
    /// Shows `text` until `until_ms`. The same text again only extends the time.
    pub fn push(&mut self, kind: BannerKind, text: impl Into<String>, until_ms: u64) {
        let text = text.into();
        if let Some(it) = self.items.iter_mut().find(|i| i.text == text) {
            it.until_ms = it.until_ms.max(until_ms);
            it.kind = kind;
            return;
        }
        self.next_id += 1;
        self.items.push(Item {
            id: self.next_id,
            kind,
            text,
            until_ms,
        });
    }

    /// Drops the expired toasts; `true` when one went.
    pub fn prune(&mut self, now_ms: u64) -> bool {
        let n = self.items.len();
        self.items.retain(|i| i.until_ms > now_ms);
        n != self.items.len()
    }

    /// When the next toast expires (one repaint then takes it away).
    pub fn next_expiry(&self) -> Option<u64> {
        self.items.iter().map(|i| i.until_ms).min()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The texts shown, oldest first (tests).
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.items.iter().map(|i| i.text.as_str())
    }

    /// Draws the toasts inside `area` (the stage without the tab bar and the insets).
    pub fn show(&mut self, ctx: &egui::Context, area: Rect, now_ms: u64) {
        self.prune(now_ms);
        if self.items.is_empty() {
            return;
        }
        let t = crate::ds::tokens(ctx);
        let phone = area.width() < crate::ds::layout::Breakpoint::PHONE_MAX;
        let w = if phone {
            area.width() - 2.0 * t.space[3]
        } else {
            360.0_f32.min(area.width() - 2.0 * t.space[4])
        };
        let gap = t.space[1];
        let mut y = area.max.y - t.space[3];
        let mut closed = None;
        let start = self.items.len().saturating_sub(MAX_SHOWN);
        for it in self.items[start..].iter().rev() {
            let (anchor_x, align) = if phone {
                (area.center().x, Align2::CENTER_BOTTOM)
            } else {
                (area.max.x - t.space[4], Align2::RIGHT_BOTTOM)
            };
            let r = egui::Area::new(egui::Id::unique("ds-toast").with(it.id))
                .order(egui::Order::Foreground)
                .pivot(align)
                .fixed_pos(pos2(anchor_x, y))
                .fade_in(true)
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(t.panel)
                        .stroke(Stroke::new(1.0, t.line2))
                        .corner_radius(t.radius.section)
                        .inner_margin(egui::Margin::symmetric(t.space[3] as i8, t.space[2] as i8))
                        .shadow(egui::Shadow {
                            offset: [0, 8],
                            blur: 24,
                            spread: 0,
                            color: t.shade,
                        })
                        .show(ui, |ui| {
                            ui.set_width(w - 2.0 * t.space[3]);
                            ui.horizontal(|ui| {
                                icon::show(ui, it.kind.icon(), 16.0, it.kind.color(&t));
                                let close_w = t.touch(t.control.s);
                                let text_w = (ui.available_width() - close_w - t.space[1]).max(0.0);
                                ui.allocate_ui(vec2(text_w, 0.0), |ui| {
                                    ui.set_width(text_w);
                                    ui.add(egui::Label::new(text::body(&it.text, &t)).wrap());
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if crate::ds::widgets::IconButton::new(Icon::X)
                                            .size(t.control.s)
                                            .show(ui)
                                            .clicked()
                                        {
                                            closed = Some(it.id);
                                        }
                                    },
                                );
                            });
                        });
                });
            y = r.response.rect.min.y - gap;
        }
        if let Some(id) = closed {
            self.items.retain(|i| i.id != id);
            ctx.request_repaint();
        }
        if let Some(at) = self.next_expiry() {
            ctx.request_repaint_after(std::time::Duration::from_millis(
                at.saturating_sub(now_ms).max(1),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_text_extends_instead_of_stacking() {
        let mut t = Toasts::default();
        t.push(BannerKind::Info, "Saved", 1_000);
        t.push(BannerKind::Info, "Saved", 3_000);
        assert_eq!(t.texts().count(), 1);
        assert_eq!(t.next_expiry(), Some(3_000));
    }

    #[test]
    fn expired_toasts_go() {
        let mut t = Toasts::default();
        t.push(BannerKind::Info, "a", 1_000);
        t.push(BannerKind::Alert, "b", 5_000);
        assert!(t.prune(2_000));
        assert_eq!(t.texts().collect::<Vec<_>>(), ["b"]);
        assert!(!t.prune(2_500));
        assert!(t.prune(5_000));
        assert!(t.is_empty());
    }
}
