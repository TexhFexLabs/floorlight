//! The command palette (P8.5.3, design spec U7): ⌘K / Ctrl+K or the header's search field
//! opens a card over a dimmed scrim with a search field and the results grouped by kind.
//! Arrow keys move the selection, Enter runs it, Escape or a click on the scrim closes.

use egui::{Key, Modifiers, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::I18n;
use crate::ds::icon;
use crate::ds::text;
use crate::search::{Item, Kind, SearchIndex};

/// The palette's state on this device.
#[derive(Default)]
pub struct PaletteState {
    pub open: bool,
    pub query: String,
    pub selected: usize,
    /// Indices into the index's items for `query` (recomputed when the query or the index
    /// changes, not per frame).
    results: Vec<usize>,
    for_query: Option<(String, u32)>,
    /// The field still has to take the keyboard focus.
    focus: bool,
}

impl PaletteState {
    /// Opens with an empty query and the keyboard focus in the field.
    pub fn open(&mut self) {
        self.open = true;
        self.query.clear();
        self.selected = 0;
        self.for_query = None;
        self.focus = true;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.query.clear();
        self.results.clear();
        self.for_query = None;
    }

    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open();
        }
    }

    fn refresh(&mut self, index: &SearchIndex) {
        let key = (self.query.clone(), index.builds());
        if self.for_query.as_ref() == Some(&key) {
            return;
        }
        self.results = index.query_indices(&self.query);
        self.selected = 0;
        self.for_query = Some(key);
    }
}

fn kind_key(k: Kind) -> &'static str {
    match k {
        Kind::Room => "search-group-rooms",
        Kind::Object => "search-group-objects",
        Kind::Entity => "search-group-entities",
        Kind::Page => "search-group-pages",
        Kind::Action => "search-group-actions",
    }
}

/// Draws the palette while open; returns the item the user ran (an index into the index's
/// items). Closes itself on Escape, a scrim click or a pick.
pub fn show(
    ctx: &egui::Context,
    st: &mut PaletteState,
    index: &SearchIndex,
    i18n: &I18n,
) -> Option<usize> {
    if !st.open {
        return None;
    }
    st.refresh(index);
    let t = crate::ds::tokens(ctx);
    let screen = crate::ds::layout::safe_rect(ctx);
    // keys before the text field sees them
    let (down, up, enter, escape) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::NONE, Key::Escape),
        )
    });
    let n = st.results.len();
    if n > 0 {
        if down {
            st.selected = (st.selected + 1) % n;
        }
        if up {
            st.selected = (st.selected + n - 1) % n;
        }
    }
    let mut pick = None;
    if enter && n > 0 {
        pick = st.results.get(st.selected.min(n - 1)).copied();
    }
    let mut close = escape;

    let w = 560.0_f32.min(screen.width() - 32.0);
    let top = screen.min.y + (screen.height() * 0.12).max(56.0);
    let card_x = screen.center().x - w / 2.0;
    crate::ds::layers::mark(ctx);
    let full = ctx.content_rect();
    egui::Area::new(egui::Id::unique("command-palette"))
        .order(egui::Order::Foreground)
        .fixed_pos(full.min)
        .fade_in(false)
        .show(ctx, |ui| {
            // the scrim: dims the app (the safe areas too) and closes on a click outside
            let scrim = ui.interact(full, egui::Id::unique("palette-scrim"), Sense::click());
            ui.painter()
                .rect_filled(full, 0.0, t.shade.gamma_multiply(0.6));
            let h_id = egui::Id::unique("palette-height");
            let h: f32 = ctx.data(|d| d.get_temp(h_id)).unwrap_or(120.0);
            let card = Rect::from_min_size(pos2(card_x, top), vec2(w, h));
            ui.painter().add(
                egui::Shadow {
                    offset: [0, 24],
                    blur: 60,
                    spread: 0,
                    color: t.shade,
                }
                .as_shape(card, t.radius.panel),
            );
            ui.painter().rect_filled(card, t.radius.panel, t.panel);
            ui.painter().rect_stroke(
                card,
                t.radius.panel,
                Stroke::new(1.0, t.line2),
                StrokeKind::Inside,
            );
            // the card takes the pointer; only the scrim outside it closes
            ui.interact(card, egui::Id::unique("palette-card"), Sense::click());
            let inner = card.shrink2(vec2(14.0, 12.0));
            let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(
                inner.min,
                pos2(inner.max.x, inner.min.y + 2000.0),
            )));
            ui.horizontal(|ui| {
                icon::show(ui, icon::Icon::Search, 16.0, t.dim);
                let id = egui::Id::unique("palette-input");
                let hint = i18n.t("nav-search-hint");
                let r = crate::ds::widgets::TextField::new(&mut st.query)
                    .id(id)
                    .placeholder(&hint)
                    .width(ui.available_width() - 44.0)
                    .show(ui);
                if std::mem::take(&mut st.focus) {
                    r.request_focus();
                }
                crate::ds::surfaces::Chip::new("Esc").mono().show(ui);
            });
            ui.add_space(8.0);
            let y = ui.cursor().min.y;
            ui.painter()
                .hline(card.x_range(), y, Stroke::new(1.0, t.line));
            ui.add_space(6.0);
            if st.results.is_empty() {
                ui.add_space(6.0);
                ui.label(text::small(i18n.t("search-empty").as_ref(), &t).color(t.dim));
                ui.add_space(6.0);
            }
            let max_h = (screen.max.y - top - 140.0).clamp(120.0, 420.0);
            egui::ScrollArea::vertical()
                .max_height(max_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let mut last_kind = None;
                    for (row, &i) in st.results.iter().enumerate() {
                        let Some(item) = index.item(i) else { continue };
                        if last_kind != Some(item.kind) {
                            last_kind = Some(item.kind);
                            ui.add_space(4.0);
                            ui.label(text::eyebrow(i18n.t(kind_key(item.kind)).as_ref(), &t));
                            ui.add_space(2.0);
                        }
                        let selected = row == st.selected;
                        if row_ui(ui, item, selected, &t).clicked() {
                            pick = Some(i);
                        }
                    }
                });
            let used = ui.min_rect().max.y - card.min.y + 12.0;
            if (used - h).abs() > 0.5 {
                ctx.data_mut(|d| d.insert_temp(h_id, used));
                ctx.request_repaint();
            }
            if scrim.clicked()
                && ctx
                    .input(|i| i.pointer.interact_pos())
                    .is_some_and(|p| !card.contains(p))
            {
                close = true;
            }
        });
    if pick.is_some() || close {
        st.close();
    }
    pick
}

/// One result row: icon, label and sub line; the selected row has a card fill.
fn row_ui(ui: &mut egui::Ui, item: &Item, selected: bool, t: &crate::ds::Tokens) -> egui::Response {
    result_row(ui, Some(item.icon), &item.label, &item.sub, selected, t)
}

/// A palette-style result row (the palette, the editor's entity picker): an optional
/// icon, the label, and a dim sub line at the right; hover and selection fill it.
pub fn result_row(
    ui: &mut egui::Ui,
    icon_kind: Option<icon::Icon>,
    label_text: &str,
    sub_text: &str,
    selected: bool,
    t: &crate::ds::Tokens,
) -> egui::Response {
    let h = t.touch(38.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let hover = resp.hovered();
    if selected || hover {
        ui.painter().rect_filled(
            rect,
            t.radius.button,
            if selected {
                t.card
            } else {
                crate::ds::color::alpha(t.card, 0.6)
            },
        );
    }
    if selected {
        ui.painter().rect_stroke(
            rect,
            t.radius.button,
            Stroke::new(1.0, t.line2),
            StrokeKind::Inside,
        );
    }
    let mut x = rect.min.x + 12.0;
    if let Some(i) = icon_kind {
        let ir = Rect::from_center_size(pos2(rect.min.x + 18.0, rect.center().y), vec2(16.0, 16.0));
        icon::paint(
            ui.painter(),
            i,
            ir,
            if selected { t.text } else { t.dim },
            1.7,
        );
        x = rect.min.x + 36.0;
    }
    let label = ui.painter().layout_no_wrap(
        label_text.to_owned(),
        text::font(text::Weight::Regular, t.size.body),
        t.text,
    );
    let sub = ui.painter().layout_no_wrap(
        sub_text.to_owned(),
        text::font(text::Weight::Mono, t.size.small),
        t.dim,
    );
    ui.painter().with_clip_rect(rect).galley(
        pos2(x, rect.center().y - label.size().y / 2.0),
        label.clone(),
        t.text,
    );
    let sx = (rect.max.x - 12.0 - sub.size().x).max(x + label.size().x + 16.0);
    ui.painter().with_clip_rect(rect).galley(
        pos2(sx, rect.center().y - sub.size().y / 2.0),
        sub,
        t.dim,
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label_text));
    resp
}

/// The height of a [`result_row_two_line`] (logical px, before the touch minimum).
pub const TWO_LINE_ROW_H: f32 = 48.0;

/// A result row with the name on the first line and the details (mono, dim) on the second;
/// both cut with "…" at the row's width, so the name is always readable from its start
/// (the entity picker, F3).
pub fn result_row_two_line(
    ui: &mut egui::Ui,
    icon_kind: Option<icon::Icon>,
    label_text: &str,
    sub_text: &str,
    selected: bool,
    t: &crate::ds::Tokens,
) -> egui::Response {
    result_row_two_line_meta(ui, icon_kind, label_text, "", sub_text, selected, t)
}

/// Like [`result_row_two_line`], with a right-aligned metadata label (`room · integration`,
/// F12) on the first line and the technical id on the second.
pub fn result_row_two_line_meta(
    ui: &mut egui::Ui,
    icon_kind: Option<icon::Icon>,
    label_text: &str,
    meta_text: &str,
    sub_text: &str,
    selected: bool,
    t: &crate::ds::Tokens,
) -> egui::Response {
    let h = t.touch(TWO_LINE_ROW_H);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    if selected || resp.hovered() {
        ui.painter().rect_filled(
            rect,
            t.radius.button,
            if selected {
                t.card
            } else {
                crate::ds::color::alpha(t.card, 0.6)
            },
        );
    }
    let mut x = rect.min.x + 12.0;
    if let Some(i) = icon_kind {
        let ir = Rect::from_center_size(pos2(rect.min.x + 18.0, rect.center().y), vec2(16.0, 16.0));
        icon::paint(
            ui.painter(),
            i,
            ir,
            if selected { t.text } else { t.dim },
            1.7,
        );
        x = rect.min.x + 36.0;
    }
    let w = (rect.max.x - 12.0 - x).max(0.0);
    let line = |s: &str, font: egui::FontId, color: egui::Color32, max_w: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(s.to_owned(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(0.0));
        ui.painter().layout_job(job)
    };
    let meta = (!meta_text.is_empty()).then(|| {
        let cap = (w * 0.45).max(80.0).min(w);
        line(
            meta_text,
            text::font(text::Weight::Regular, t.size.small),
            t.dim,
            cap,
        )
    });
    let label_w = match &meta {
        Some(m) => (w - m.size().x - 12.0).max(40.0),
        None => w,
    };
    let label = line(
        label_text,
        text::font(text::Weight::Regular, t.size.body),
        t.text,
        label_w,
    );
    let sub = line(
        sub_text,
        text::font(text::Weight::Mono, t.size.small),
        t.dim,
        w,
    );
    let gap = 2.0;
    let top = rect.center().y - (label.size().y + gap + sub.size().y) / 2.0;
    let p = ui.painter().with_clip_rect(rect);
    let label_h = label.size().y;
    p.galley(pos2(x, top), label, t.text);
    if let Some(m) = meta {
        let mx = (rect.max.x - 12.0 - m.size().x).max(x + label_w + 8.0);
        let my = top + (label_h - m.size().y) / 2.0;
        p.galley(pos2(mx, my), m, t.dim);
    }
    p.galley(pos2(x, top + label_h + gap), sub, t.dim);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label_text));
    resp
}
