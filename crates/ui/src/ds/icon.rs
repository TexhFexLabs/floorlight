//! Vector icons (P8.1.4, design spec §4.3, ADR 0040): polylines generated from the vendored
//! SVGs by `cargo xtask icons`, stroked by egui with round caps. No emoji, no symbol glyph,
//! no icon font.

pub use super::icons_gen::Icon;

/// One polyline in the 24 × 24 icon box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IconPath {
    pub closed: bool,
    pub pts: &'static [[f32; 2]],
}

/// Draws `icon` into `rect` (square; the 24-unit box is scaled to its width). `width` is
/// the stroke width in icon units, as in the SVGs (rail 1.6, buttons 1.7–1.8, markers
/// 2.0–2.2).
pub fn paint(
    painter: &egui::Painter,
    icon: Icon,
    rect: egui::Rect,
    color: egui::Color32,
    width: f32,
) {
    let side = rect.width().min(rect.height());
    let scale = side / 24.0;
    let origin = rect.center() - egui::vec2(side, side) * 0.5;
    let stroke = egui::Stroke::new(width * scale, color);
    for p in icon.paths() {
        let pts: Vec<egui::Pos2> = p
            .pts
            .iter()
            .map(|[x, y]| origin + egui::vec2(x * scale, y * scale))
            .collect();
        if p.closed {
            painter.add(egui::Shape::closed_line(pts, stroke));
        } else if pts.len() >= 2 {
            painter.add(egui::Shape::line(pts, stroke));
        }
        // round caps: a dot at each open end hides egui's butt caps at these widths
        if !p.closed && p.pts.len() >= 2 {
            for end in [p.pts[0], p.pts[p.pts.len() - 1]] {
                let c = origin + egui::vec2(end[0] * scale, end[1] * scale);
                painter.circle_filled(c, stroke.width * 0.5, color);
            }
        }
    }
}

/// An icon as a widget of `size` logical px, in `color`.
pub fn show(ui: &mut egui::Ui, icon: Icon, size: f32, color: egui::Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        paint(ui.painter(), icon, rect, color, 1.8);
    }
    resp
}

/// The icon colour for a widget response (dim when disabled).
fn fg(ui: &egui::Ui, r: &egui::Response) -> egui::Color32 {
    if ui.is_enabled() {
        ui.style().interact(r).fg_stroke.color
    } else {
        ui.visuals().widgets.noninteractive.fg_stroke.color
    }
}

/// An icon-only button of at least `size` (until the P8.1.7 components replace it).
pub fn button(ui: &mut egui::Ui, icon: Icon, size: egui::Vec2) -> egui::Response {
    button_selected(ui, icon, size, false)
}

/// [`button`] with a selected (toggled) state.
pub fn button_selected(
    ui: &mut egui::Ui,
    icon: Icon,
    size: egui::Vec2,
    selected: bool,
) -> egui::Response {
    let r = ui.add(egui::Button::new("").min_size(size).selected(selected));
    let side = (r.rect.height().min(r.rect.width()) * 0.45).clamp(14.0, 22.0);
    let rect = egui::Rect::from_center_size(r.rect.center(), egui::vec2(side, side));
    paint(ui.painter(), icon, rect, fg(ui, &r), 1.8);
    r
}

/// A button with an icon before its label.
pub fn labeled(ui: &mut egui::Ui, icon: Icon, label: &str, min: egui::Vec2) -> egui::Response {
    let side = ui.text_style_height(&egui::TextStyle::Button).max(14.0);
    // room for the icon at the label's start
    let pad = " ".repeat(((side + 6.0) / 3.4).ceil() as usize);
    let r = ui.add(egui::Button::new(format!("{pad}{label}")).min_size(min));
    let x = r.rect.left() + ui.spacing().button_padding.x + side * 0.5;
    let rect =
        egui::Rect::from_center_size(egui::pos2(x, r.rect.center().y), egui::vec2(side, side));
    paint(ui.painter(), icon, rect, fg(ui, &r), 1.8);
    r
}

/// An icon inline with text (`size` = the text height).
pub fn inline(ui: &mut egui::Ui, icon: Icon, color: egui::Color32) -> egui::Response {
    let side = ui.text_style_height(&egui::TextStyle::Body);
    show(ui, icon, side, color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_paths_inside_the_box() {
        for i in Icon::ALL {
            let paths = i.paths();
            assert!(!paths.is_empty(), "{}", i.name());
            for p in paths {
                for &[x, y] in p.pts {
                    assert!(
                        (-0.5..=24.5).contains(&x) && (-0.5..=24.5).contains(&y),
                        "{}",
                        i.name()
                    );
                }
            }
        }
    }

    #[test]
    fn paint_adds_shapes() {
        let ctx = egui::Context::default();
        let layer = egui::LayerId::background();
        let painter = egui::Painter::new(ctx, layer, egui::Rect::EVERYTHING);
        paint(
            &painter,
            Icon::House,
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(24.0, 24.0)),
            egui::Color32::WHITE,
            2.0,
        );
    }
}
