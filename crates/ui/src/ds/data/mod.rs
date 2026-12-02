//! Data components (P8.1.8, design spec §4.6): sparkline, area chart, disk cell bar,
//! table and KPI tile.

mod cells;
mod chart;
mod kpi;
mod spark;
mod table;

pub use cells::CellBar;
pub use chart::{AreaChart, DOT_MESH_BUILDS, Series};
pub use kpi::KpiTile;
pub use spark::Sparkline;
pub use table::{Col, Table};

/// Points of `values` (NaN = gap) scaled into `rect` between `lo` and `hi`.
pub(crate) fn points(
    values: &[f32],
    rect: egui::Rect,
    lo: f32,
    hi: f32,
) -> Vec<Option<egui::Pos2>> {
    let n = values.len().max(2) - 1;
    let span = (hi - lo).max(f32::EPSILON);
    values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            v.is_finite().then(|| {
                egui::pos2(
                    rect.min.x + rect.width() * i as f32 / n as f32,
                    rect.max.y - rect.height() * ((v - lo) / span).clamp(0.0, 1.0),
                )
            })
        })
        .collect()
}

/// The finite min and max of `values` (0..1 when none).
pub(crate) fn range(values: &[f32]) -> (f32, f32) {
    let (lo, hi) = values
        .iter()
        .filter(|v| v.is_finite())
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), &v| {
            (a.min(v), b.max(v))
        });
    if lo.is_finite() { (lo, hi) } else { (0.0, 1.0) }
}

/// Draws the runs of `pts` between gaps as lines.
pub(crate) fn polyline(p: &egui::Painter, pts: &[Option<egui::Pos2>], stroke: egui::Stroke) {
    let mut run: Vec<egui::Pos2> = Vec::new();
    for q in pts.iter().chain(std::iter::once(&None)) {
        match q {
            Some(q) => run.push(*q),
            None => {
                if run.len() >= 2 {
                    p.add(egui::Shape::line(std::mem::take(&mut run), stroke));
                }
                run.clear();
            }
        }
    }
}
