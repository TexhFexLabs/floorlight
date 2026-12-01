//! Rows for the editor's forms (P8.7.2): a dim label on the left, the control on the
//! right, all from the design system.

use egui::Ui;

use crate::ds::Tokens;
use crate::ds::text;
use crate::ds::widgets::{Button, ButtonKind, ButtonSize, NumberField, Segmented};

/// A form row: `label` left, `add` right-aligned.
pub fn row<R>(ui: &mut Ui, t: &Tokens, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.set_min_height(t.touch(34.0));
        ui.label(text::body(label, t).color(t.dim));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add)
            .inner
    })
    .inner
}

/// A number row; `true` when an edit is finished (drag released, focus lost, or a
/// typed/stepped change), the moment to queue one undoable command.
pub fn number(ui: &mut Ui, t: &Tokens, label: &str, v: &mut f32, suffix: &str, speed: f32) -> bool {
    row(ui, t, label, |ui| {
        let r = NumberField::new(v).speed(speed).suffix(suffix).show(ui);
        r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged())
    })
}

/// A segmented choice row; `true` when the value changed.
pub fn choice<V: PartialEq + Copy>(
    ui: &mut Ui,
    t: &Tokens,
    label: &str,
    id: &str,
    v: &mut V,
    options: &[(V, &str)],
) -> bool {
    row(ui, t, label, |ui| {
        Segmented::new(id, v, options).show(ui).changed()
    })
}

/// An entity row: the label, then the id in mono (or a dash) over a small Choose button;
/// `true` when Choose was clicked.
pub fn entity(ui: &mut Ui, t: &Tokens, label: &str, id: Option<&str>, choose: &str) -> bool {
    let clicked = row(ui, t, label, |ui| {
        Button::new(choose)
            .kind(ButtonKind::Secondary)
            .size(ButtonSize::S)
            .show(ui)
            .clicked()
    });
    ui.label(
        egui::RichText::new(id.unwrap_or("–"))
            .font(text::font(text::Weight::Mono, t.size.small))
            .color(if id.is_some() { t.text } else { t.faint }),
    );
    clicked
}

/// A small button of `kind` (form actions: delete, redraw, bind).
pub fn action(ui: &mut Ui, label: &str, kind: ButtonKind) -> bool {
    Button::new(label)
        .kind(kind)
        .size(ButtonSize::S)
        .show(ui)
        .clicked()
}

/// An entity slot that can be cleared: like [`entity`] with an X button when bound.
/// Returns (choose clicked, clear clicked).
pub fn entity_slot(
    ui: &mut Ui,
    t: &Tokens,
    label: &str,
    id: Option<&str>,
    choose: &str,
    clear: &str,
) -> (bool, bool) {
    let mut cleared = false;
    let chosen = row(ui, t, label, |ui| {
        if id.is_some() {
            cleared = crate::ds::widgets::IconButton::new(crate::ds::icon::Icon::X)
                .tooltip(clear)
                .show(ui)
                .clicked();
        }
        !choose.is_empty()
            && Button::new(choose)
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::S)
                .show(ui)
                .clicked()
    });
    ui.label(
        egui::RichText::new(id.unwrap_or("–"))
            .font(text::font(text::Weight::Mono, t.size.small))
            .color(if id.is_some() { t.text } else { t.faint }),
    );
    (chosen, cleared)
}
