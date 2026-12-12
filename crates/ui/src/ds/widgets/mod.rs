//! Input components (P8.1.7, design spec §4.6): every one takes its colours and sizes from
//! the tokens, has hover (mouse), pressed, disabled and keyboard-focus looks, honours Touch
//! density (≥ 44 px) and returns an `egui::Response` that is `.changed()` when its value
//! changed.

mod button;
mod check;
mod code;
mod dropdown;
mod field;
mod key;
mod number;
mod segmented;
mod select;
mod slider;
mod stepper;
mod swatch;
mod switch;

pub use button::{Button, ButtonKind, ButtonSize, IconButton};
pub use check::Checkbox;
pub use code::CodeInput;
pub use dropdown::Dropdown;
pub use field::TextField;
pub use key::{Key, KeyKind};
pub use number::NumberField;
pub use segmented::{Segmented, SegmentedBar};
pub use select::{MenuItem, Select};
pub use slider::{Slider, SliderStyle};
pub use stepper::Stepper;
pub use swatch::SwatchRow;
pub use switch::Switch;

use egui::{Color32, Rect, Stroke};

use super::Tokens;

/// Disabled widgets are drawn at this opacity.
pub(crate) const DISABLED_ALPHA: f32 = 0.45;

/// `c` faded when `enabled` is false.
pub(crate) fn fade(c: Color32, enabled: bool) -> Color32 {
    if enabled {
        c
    } else {
        c.gamma_multiply(DISABLED_ALPHA)
    }
}

/// The keyboard focus ring around `rect`.
pub(crate) fn focus_ring(
    ui: &egui::Ui,
    resp: &egui::Response,
    rect: Rect,
    radius: f32,
    t: &Tokens,
) {
    if resp.has_focus() && ui.input(|i| !i.pointer.any_down()) {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            radius + 2.0,
            Stroke::new(2.0, t.focus),
            egui::StrokeKind::Outside,
        );
    }
}

/// A text galley in `font`, not wrapping. Its colour is the placeholder, so the colour
/// given to `painter.galley` (hover, selected, disabled) is the one drawn; `_color` only
/// documents the usual colour at the call site.
pub(crate) fn galley(
    ui: &egui::Ui,
    text: &str,
    font: egui::FontId,
    _color: Color32,
) -> std::sync::Arc<egui::Galley> {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER)
}
