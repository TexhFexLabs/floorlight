//! A table: header in eyebrow style over a hairline, rows separated by hairlines, numeric
//! columns right-aligned in Geist Mono.

use egui::{Align, Stroke, Ui, vec2};

use crate::ds::text;

/// A column: its title, share of the width (weights) and whether it is numeric.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Col<'a> {
    pub title: &'a str,
    pub weight: f32,
    pub numeric: bool,
}

impl<'a> Col<'a> {
    pub fn text(title: &'a str, weight: f32) -> Self {
        Self {
            title,
            weight,
            numeric: false,
        }
    }

    pub fn num(title: &'a str, weight: f32) -> Self {
        Self {
            title,
            weight,
            numeric: true,
        }
    }

    /// Numbers line up on the right.
    pub fn align(&self) -> Align {
        if self.numeric { Align::Max } else { Align::Min }
    }
}

pub struct Table<'a> {
    cols: &'a [Col<'a>],
    row_h: f32,
}

impl<'a> Table<'a> {
    pub fn new(cols: &'a [Col<'a>]) -> Self {
        Self { cols, row_h: 40.0 }
    }

    /// The column widths for `avail`.
    pub fn widths(&self, avail: f32) -> Vec<f32> {
        let total: f32 = self
            .cols
            .iter()
            .map(|c| c.weight)
            .sum::<f32>()
            .max(f32::EPSILON);
        self.cols.iter().map(|c| avail * c.weight / total).collect()
    }

    /// Draws the header and `n` rows; `cell(ui, row, col)` fills each cell (use
    /// [`text::mono`] for numbers).
    pub fn rows(self, ui: &mut Ui, n: usize, mut cell: impl FnMut(&mut Ui, usize, usize)) {
        let t = crate::ds::tokens(ui.ctx());
        let w = ui.available_width();
        let widths = self.widths(w);
        let line = |ui: &mut Ui| {
            let (r, _) = ui.allocate_exact_size(vec2(w, 1.0), egui::Sense::hover());
            ui.painter()
                .hline(r.x_range(), r.center().y, Stroke::new(1.0, t.line));
        };
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.horizontal(|ui| {
            for (c, cw) in self.cols.iter().zip(&widths) {
                ui.allocate_ui_with_layout(
                    vec2(*cw, 28.0),
                    egui::Layout::left_to_right(Align::Center).with_main_align(c.align()),
                    |ui| {
                        ui.set_width(*cw);
                        ui.label(text::eyebrow(c.title, &t));
                    },
                );
            }
        });
        line(ui);
        for row in 0..n {
            ui.horizontal(|ui| {
                for (ci, (c, cw)) in self.cols.iter().zip(&widths).enumerate() {
                    ui.allocate_ui_with_layout(
                        vec2(*cw, self.row_h),
                        egui::Layout::left_to_right(Align::Center).with_main_align(c.align()),
                        |ui| {
                            ui.set_width(*cw);
                            ui.set_height(self.row_h);
                            cell(ui, row, ci);
                        },
                    );
                }
            });
            line(ui);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_columns_align_right_for_numeric() {
        let cols = [
            Col::text("Dienst", 3.0),
            Col::num("CPU", 1.0),
            Col::num("RAM", 1.0),
        ];
        assert_eq!(cols[0].align(), Align::Min);
        assert_eq!(cols[1].align(), Align::Max);
        let w = Table::new(&cols).widths(500.0);
        assert_eq!(w, vec![300.0, 100.0, 100.0]);
    }
}
