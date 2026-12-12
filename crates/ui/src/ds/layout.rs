//! Layout (P8.1.6, design spec §4.5, plan decision D8): breakpoints, density, column grids
//! (CSS `grid auto-fit` for egui) and the settings row.

use super::Tokens;
pub use super::tokens::{Density, TOUCH_MIN};

/// The window class the chrome adapts to (design system v2 §3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Breakpoint {
    /// width ≥ 1024 and height ≥ 560: full header with navigation tabs, docked panels.
    Desktop,
    /// 640 ≤ width < 1024, or height < 560 (kiosk 800 × 480): compact header, sheets.
    Compact,
    /// width < 640: bottom tab bar, compact header, sheets.
    Phone,
}

impl Breakpoint {
    /// Below this width a window is Phone.
    pub const PHONE_MAX: f32 = 640.0;
    /// Below this width (and at or above [`Self::PHONE_MAX`]) a window is Compact.
    pub const COMPACT_MAX: f32 = 1024.0;
    /// Below this height a window is at most Compact (kiosk 800 × 480).
    pub const SHORT_MAX: f32 = 560.0;

    pub fn of(size: egui::Vec2) -> Self {
        if size.x < Self::PHONE_MAX {
            Self::Phone
        } else if size.x < Self::COMPACT_MAX || size.y < Self::SHORT_MAX {
            Self::Compact
        } else {
            Self::Desktop
        }
    }

    /// The class of a content width alone (page grids, form rows).
    pub fn of_width(w: f32) -> Self {
        if w < Self::PHONE_MAX {
            Self::Phone
        } else if w < Self::COMPACT_MAX {
            Self::Compact
        } else {
            Self::Desktop
        }
    }

    /// Rail width (0: no rail, the phone has a tab bar).
    pub fn rail(self) -> f32 {
        match self {
            Self::Desktop => 64.0,
            Self::Compact => 56.0,
            Self::Phone => 0.0,
        }
    }

    pub fn header(self) -> f32 {
        match self {
            Self::Desktop => 56.0,
            Self::Compact | Self::Phone => 48.0,
        }
    }
}

impl Density {
    /// Touch in the kiosk, on a phone-sized window or after a touch event.
    pub fn of(kiosk: bool, bp: Breakpoint, touch_seen: bool) -> Self {
        if kiosk || bp == Breakpoint::Phone || touch_seen {
            Self::Touch
        } else {
            Self::Mouse
        }
    }
}

fn safe_id() -> egui::Id {
    egui::Id::unique("ds-safe-insets")
}

/// Stores the screen's safe-area insets `[top, right, bottom, left]` (points) for the
/// floating layers (phase 11 review I4); the shell sets them every pass.
pub fn set_safe_insets(ctx: &egui::Context, insets: [f32; 4]) {
    ctx.data_mut(|d| d.insert_temp(safe_id(), insets));
}

/// The screen without the safe-area insets: dialogs, popovers, toasts and the command
/// palette stay inside it (no title under the notch, no footer under the home indicator).
pub fn safe_rect(ctx: &egui::Context) -> egui::Rect {
    let [t, r, b, l] = ctx
        .data(|d| d.get_temp::<[f32; 4]>(safe_id()))
        .unwrap_or_default();
    let s = ctx.content_rect();
    egui::Rect::from_min_max(
        egui::pos2(s.min.x + l, s.min.y + t),
        egui::pos2(s.max.x - r, s.max.y - b),
    )
}

/// A page's content column (design system v2 §3.3): the breakpoint's page margin on both
/// sides at least, at most `max_content` wide, centred. Everything a page draws goes in
/// here, so wide screens get a calm column instead of stretched rows.
pub fn page_column<R>(
    ui: &mut egui::Ui,
    max_content: f32,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let t = crate::ds::tokens(ui.ctx());
    let avail = ui.available_width();
    let (left, w) = column_span(&t, avail, max_content);
    let min = ui.cursor().min + egui::vec2(left, 0.0);
    let rect = egui::Rect::from_min_size(min, egui::vec2(w, ui.available_height().max(0.0)));
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.set_width(w);
        add(ui)
    })
    .inner
}

/// The left offset and width of [`page_column`] inside `avail`.
pub fn column_span(t: &Tokens, avail: f32, max_content: f32) -> (f32, f32) {
    let m = t.page_margin(avail);
    let w = (avail - 2.0 * m).clamp(0.0, max_content);
    ((avail - w) / 2.0, w)
}

/// How many columns of at least `min` fit into `avail` with `gap` between them, and the
/// column width that fills the row (at least one column).
pub fn columns(avail: f32, min: f32, gap: f32) -> (usize, f32) {
    let n = (((avail + gap) / (min + gap)).floor() as usize).max(1);
    let w = ((avail - gap * (n as f32 - 1.0)) / n as f32).max(0.0);
    (n, w)
}

/// A control height at the tokens' density: at least [`TOUCH_MIN`] at Touch.
pub fn touch(t: &Tokens, h: f32) -> f32 {
    t.touch(h)
}

/// Below this width a settings row puts its control under the label.
pub const ROW_WRAP: f32 = 520.0;

/// A settings row: label (and help) on the left, the control on the right; below
/// [`ROW_WRAP`] the control goes under the label.
pub fn row(
    ui: &mut egui::Ui,
    label: &str,
    help: Option<&str>,
    control: impl FnOnce(&mut egui::Ui),
) {
    row_with(ui, label, help, |_| {}, control);
}

/// The width of a settings-row text field or select, so the right edge column reads as
/// one (1.2.1).
pub const FIELD_W: f32 = 240.0;

/// A field for long values (URLs, tokens); its neighbours in the same card use it too.
pub const FIELD_W_WIDE: f32 = 320.0;

/// The height every settings-row control lines up on: a text field, a select and a
/// segmented control are this tall (44 at Touch).
pub fn control_h(t: &Tokens) -> f32 {
    t.touch(34.0)
}

/// [`row`] with more under the help text (P10.5.2: "Default (…)", a lock, a link).
///
/// The label's first line and the control share one centre line, whatever stands under
/// the label: the control sits in a [`control_h`] box at the top right, the label is
/// padded down to its middle.
pub fn row_with(
    ui: &mut egui::Ui,
    label: &str,
    help: Option<&str>,
    below: impl FnOnce(&mut egui::Ui),
    control: impl FnOnce(&mut egui::Ui),
) {
    let t = super::tokens(ui.ctx());
    let ctl = control_h(&t);
    let font = super::text::font(super::text::Weight::Regular, t.size.body);
    let line = ui.fonts_mut(|f| f.row_height(&font));
    let text = |ui: &mut egui::Ui, pad: f32| {
        ui.vertical(|ui| {
            // label, help and the meta line read as one block
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add_space(pad);
            ui.label(super::text::body(label, &t));
            if let Some(h) = help {
                ui.label(super::text::small(h, &t));
            }
            below(ui);
        });
    };
    if ui.available_width() < ROW_WRAP {
        ui.vertical(|ui| {
            text(ui, 0.0);
            ui.add_space(t.space[1]);
            ui.horizontal(|ui| {
                ui.set_min_height(ctl);
                control(ui);
            });
        });
    } else {
        ui.horizontal_top(|ui| {
            // the text wraps at a bit over half the row; the control keeps the rest
            let full = ui.available_width();
            ui.scope(|ui| {
                ui.set_max_width((full * 0.55).max(200.0));
                text(ui, ((ctl - line) / 2.0).max(0.0));
            });
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), ctl),
                egui::Layout::right_to_left(egui::Align::Center),
                control,
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breakpoints_800x480_is_compact() {
        assert_eq!(
            Breakpoint::of(egui::vec2(800.0, 480.0)),
            Breakpoint::Compact
        );
        assert_eq!(
            Breakpoint::of(egui::vec2(1440.0, 900.0)),
            Breakpoint::Desktop
        );
        assert_eq!(
            Breakpoint::of(egui::vec2(1440.0, 500.0)),
            Breakpoint::Compact,
            "short"
        );
        assert_eq!(
            Breakpoint::of(egui::vec2(820.0, 1180.0)),
            Breakpoint::Compact
        );
    }

    #[test]
    fn the_safe_rect_leaves_the_insets_free() {
        let ctx = egui::Context::default();
        set_safe_insets(&ctx, [44.0, 0.0, 34.0, 0.0]);
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(390.0, 844.0),
            )),
            ..Default::default()
        };
        let mut o = ctx.run_ui(raw, |_| {});
        o.textures_delta.clear();
        let r = safe_rect(&ctx);
        assert_eq!((r.min.y, r.max.y), (44.0, 810.0));
    }

    #[test]
    fn page_columns_are_capped_and_centred() {
        let t = Tokens::fallback();
        assert_eq!(column_span(&t, 2000.0, 1200.0), (400.0, 1200.0));
        assert_eq!(column_span(&t, 390.0, 1200.0), (16.0, 358.0));
        assert_eq!(column_span(&t, 1100.0, 1200.0), (32.0, 1036.0));
    }

    #[test]
    fn phone_is_under_640() {
        assert_eq!(Breakpoint::of(egui::vec2(390.0, 844.0)), Breakpoint::Phone);
        assert_eq!(Breakpoint::of(egui::vec2(600.0, 844.0)), Breakpoint::Phone);
        assert_eq!(
            Breakpoint::of(egui::vec2(640.0, 844.0)),
            Breakpoint::Compact
        );
        assert_eq!(Breakpoint::Phone.rail(), 0.0);
        assert_eq!(Density::of(false, Breakpoint::Phone, false), Density::Touch);
        assert_eq!(
            Density::of(false, Breakpoint::Desktop, false),
            Density::Mouse
        );
        assert_eq!(
            Density::of(true, Breakpoint::Desktop, false),
            Density::Touch
        );
        assert_eq!(
            Density::of(false, Breakpoint::Desktop, true),
            Density::Touch
        );
    }

    #[test]
    fn columns_fit_min_width() {
        assert_eq!(columns(1000.0, 300.0, 16.0).0, 3);
        let (n, w) = columns(1000.0, 300.0, 16.0);
        assert!((w * n as f32 + 16.0 * (n as f32 - 1.0) - 1000.0).abs() < 1e-3);
        assert_eq!(columns(200.0, 300.0, 16.0).0, 1, "at least one");
        assert_eq!(columns(616.0, 300.0, 16.0).0, 2, "exactly two");
    }

    #[test]
    fn touch_density_raises_targets() {
        let mut t = Tokens::fallback();
        assert_eq!(touch(&t, 30.0), 30.0);
        t.density = Density::Touch;
        assert_eq!(touch(&t, 30.0), 44.0);
    }
}
