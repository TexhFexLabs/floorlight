//! Layout (P8.1.6, design spec §4.5, plan decision D8): breakpoints, density, column grids
//! (CSS `grid auto-fit` for egui) and the settings row.

use super::Tokens;
pub use super::tokens::{Density, TOUCH_MIN};

/// The window class the chrome adapts to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Breakpoint {
    /// width ≥ 1000 and height ≥ 560: rail 64, header 56, docked detail panel.
    Desktop,
    /// 600 ≤ width < 1000, or height < 560 (kiosk 800 × 480): rail 56, header 48, sheets.
    Compact,
    /// width < 600: bottom tab bar, compact header, sheets.
    Phone,
}

impl Breakpoint {
    pub fn of(size: egui::Vec2) -> Self {
        if size.x < 600.0 {
            Self::Phone
        } else if size.x < 1000.0 || size.y < 560.0 {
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

/// [`row`] with more under the help text (P10.5.2: "Default (…)", a lock, a link).
pub fn row_with(
    ui: &mut egui::Ui,
    label: &str,
    help: Option<&str>,
    below: impl FnOnce(&mut egui::Ui),
    control: impl FnOnce(&mut egui::Ui),
) {
    let t = super::tokens(ui.ctx());
    let text = |ui: &mut egui::Ui| {
        ui.vertical(|ui| {
            ui.label(super::text::body(label, &t));
            if let Some(h) = help {
                ui.label(super::text::small(h, &t));
            }
            below(ui);
        });
    };
    if ui.available_width() < ROW_WRAP {
        ui.vertical(|ui| {
            text(ui);
            ui.add_space(t.space[0]);
            control(ui);
        });
    } else {
        ui.horizontal(|ui| {
            text(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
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
    fn phone_is_under_600() {
        assert_eq!(Breakpoint::of(egui::vec2(390.0, 844.0)), Breakpoint::Phone);
        assert_eq!(
            Breakpoint::of(egui::vec2(600.0, 844.0)),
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
