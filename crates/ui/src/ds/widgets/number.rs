//! A number field (editor forms): the text field's frame around an egui `DragValue`, so a
//! value can be dragged and typed. Geist Mono, a unit suffix, 34 px (44 at Touch).

use egui::{Response, Stroke, Ui};

use crate::ds::text::{Weight, font};

pub struct NumberField<'a> {
    value: &'a mut f32,
    speed: f32,
    decimals: usize,
    suffix: &'a str,
    range: Option<std::ops::RangeInclusive<f32>>,
    width: f32,
}

impl<'a> NumberField<'a> {
    pub fn new(value: &'a mut f32) -> Self {
        Self {
            value,
            speed: 0.01,
            decimals: 2,
            suffix: "",
            range: None,
            width: 104.0,
        }
    }

    /// The change per dragged pixel.
    pub fn speed(mut self, s: f32) -> Self {
        self.speed = s;
        self
    }

    pub fn decimals(mut self, d: usize) -> Self {
        self.decimals = d;
        self
    }

    /// The unit after the value (" m", " °").
    pub fn suffix(mut self, s: &'a str) -> Self {
        self.suffix = s;
        self
    }

    pub fn range(mut self, r: std::ops::RangeInclusive<f32>) -> Self {
        self.range = Some(r);
        self
    }

    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }

    /// The response of the inner `DragValue`: `.drag_stopped()`, `.lost_focus()` and
    /// `.changed()` work as on egui's widget.
    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let enabled = ui.is_enabled();
        let h = t.touch(34.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(self.width, h), egui::Sense::hover());
        let mut dv = egui::DragValue::new(self.value)
            .speed(self.speed)
            .fixed_decimals(self.decimals)
            .suffix(self.suffix);
        if let Some(r) = self.range {
            dv = dv.range(r);
        }
        // the value fills the box, so the whole field drags and takes the click
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        let style = child.style_mut();
        style.override_font_id = Some(font(Weight::Mono, t.size.body));
        style.spacing.interact_size.y = h;
        style.spacing.button_padding = egui::vec2(10.0, 0.0);
        for w in [
            &mut style.visuals.widgets.inactive,
            &mut style.visuals.widgets.hovered,
            &mut style.visuals.widgets.active,
        ] {
            w.weak_bg_fill = egui::Color32::TRANSPARENT;
            w.bg_fill = egui::Color32::TRANSPARENT;
            w.bg_stroke = Stroke::NONE;
            w.fg_stroke.color = t.text;
            w.expansion = 0.0;
        }
        style.visuals.extreme_bg_color = egui::Color32::TRANSPARENT;
        style.visuals.selection.stroke = Stroke::NONE;
        let fill_at = child.painter().add(egui::Shape::Noop);
        let resp = child.put(rect, dv);
        let border = if resp.has_focus() || resp.dragged() {
            t.accent
        } else if resp.hovered() {
            crate::ds::color::mix_oklab(t.line2, t.dim, 0.5)
        } else {
            t.line2
        };
        child.painter().set(
            fill_at,
            egui::Shape::Vec(vec![
                egui::Shape::rect_filled(rect, t.radius.input, super::fade(t.card, enabled)),
                egui::Shape::rect_stroke(
                    rect,
                    t.radius.input,
                    Stroke::new(1.0, super::fade(border, enabled)),
                    egui::StrokeKind::Inside,
                ),
            ]),
        );
        resp
    }
}
