//! The area chart of the dashboard (spec §5.3): min–max band, mean line, a dotted area fill
//! under the mean (its mesh cached per data revision and size), a dashed threshold, the end
//! dot and mono axis labels.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use egui::{Color32, Mesh, Pos2, Rect, Response, Sense, Stroke, Ui, pos2, vec2};

use super::{points, polyline, range};
use crate::ds::text::{Weight, font};

/// How often the dot mesh was built (tests check the cache).
pub static DOT_MESH_BUILDS: AtomicUsize = AtomicUsize::new(0);

/// One series: per bucket the mean, min and max (NaN = no data); `rev` changes whenever
/// the values do.
#[derive(Clone, Copy, Debug)]
pub struct Series<'a> {
    pub mean: &'a [f32],
    pub min: &'a [f32],
    pub max: &'a [f32],
    pub rev: u64,
}

pub struct AreaChart<'a> {
    id: egui::Id,
    series: Series<'a>,
    band: bool,
    dots: bool,
    threshold: Option<f32>,
    x_labels: &'a [&'a str],
    y_range: Option<(f32, f32)>,
    color: Option<Color32>,
    height: f32,
}

#[derive(Clone)]
struct DotCache {
    rev: u64,
    size: egui::Vec2,
    color: Color32,
    /// Relative to the plot's top-left corner.
    mesh: Arc<Mesh>,
}

impl<'a> AreaChart<'a> {
    pub fn new(id: impl std::hash::Hash + std::fmt::Debug, series: Series<'a>) -> Self {
        Self {
            id: egui::Id::unique("ds-area").with(id),
            series,
            band: true,
            dots: true,
            threshold: None,
            x_labels: &[],
            y_range: None,
            color: None,
            height: 200.0,
        }
    }

    pub fn band(mut self, on: bool) -> Self {
        self.band = on;
        self
    }

    pub fn dots(mut self, on: bool) -> Self {
        self.dots = on;
        self
    }

    pub fn threshold(mut self, v: Option<f32>) -> Self {
        self.threshold = v;
        self
    }

    pub fn x_labels(mut self, labels: &'a [&'a str]) -> Self {
        self.x_labels = labels;
        self
    }

    /// A fixed value range (percent charts: 0–100).
    pub fn y_range(mut self, lo: f32, hi: f32) -> Self {
        self.y_range = Some((lo, hi));
        self
    }

    pub fn color(mut self, c: Color32) -> Self {
        self.color = Some(c);
        self
    }

    pub fn height(mut self, h: f32) -> Self {
        self.height = h;
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let t = crate::ds::tokens(ui.ctx());
        let w = ui.available_width();
        let (outer, resp) = ui.allocate_exact_size(vec2(w, self.height), Sense::hover());
        if !ui.is_rect_visible(outer) {
            return resp;
        }
        let label_h = if self.x_labels.is_empty() { 0.0 } else { 18.0 };
        let plot = Rect::from_min_max(outer.min, pos2(outer.max.x, outer.max.y - label_h));
        let (lo, hi) = self.y_range.unwrap_or_else(|| {
            let (a, _) = range(self.series.min);
            let (_, b) = range(self.series.max);
            let (m0, m1) = range(self.series.mean);
            let (lo, hi) = (a.min(m0), b.max(m1));
            let pad = (hi - lo).max(1.0) * 0.1;
            (lo - pad, hi + pad)
        });
        let c = self.color.unwrap_or(t.text);
        let p = ui.painter();
        // grid: three faint horizontal lines
        for k in 1..4 {
            let y = plot.min.y + plot.height() * k as f32 / 4.0;
            p.hline(plot.x_range(), y, Stroke::new(1.0, t.line));
        }
        if self.band {
            let top = points(self.series.max, plot, lo, hi);
            let bot = points(self.series.min, plot, lo, hi);
            let mut mesh = Mesh::default();
            let fill = crate::ds::color::alpha(c, 0.10);
            for (a, b) in top.iter().zip(&bot) {
                let base = mesh.vertices.len() as u32;
                if let (Some(a), Some(b)) = (a, b) {
                    mesh.colored_vertex(*a, fill);
                    mesh.colored_vertex(*b, fill);
                    if base >= 2 {
                        mesh.add_triangle(base - 2, base - 1, base);
                        mesh.add_triangle(base - 1, base, base + 1);
                    }
                }
            }
            p.add(mesh);
        }
        let mean = points(self.series.mean, plot, lo, hi);
        if self.dots {
            let mesh = self.dot_mesh(ui, plot, &mean, c);
            let mut m = (*mesh).clone();
            m.translate(plot.min.to_vec2());
            ui.painter().add(m);
        }
        let p = ui.painter();
        if let Some(th) = self.threshold {
            let y = plot.max.y
                - plot.height() * ((th - lo) / (hi - lo).max(f32::EPSILON)).clamp(0.0, 1.0);
            let dash = egui::Shape::dashed_line(
                &[pos2(plot.min.x, y), pos2(plot.max.x, y)],
                Stroke::new(1.0, t.warn),
                6.0,
                5.0,
            );
            p.extend(dash);
        }
        polyline(p, &mean, Stroke::new(1.6, c));
        if let Some(Some(end)) = mean.iter().rev().find(|q| q.is_some()) {
            p.circle_filled(*end, 6.0, crate::ds::color::alpha(c, 0.2));
            p.circle_filled(*end, 3.5, c);
        }
        let n = self.x_labels.len();
        for (i, l) in self.x_labels.iter().enumerate() {
            let x = plot.min.x + plot.width() * i as f32 / (n.max(2) - 1) as f32;
            let g = p.layout_no_wrap(
                (*l).to_owned(),
                font(Weight::Mono, t.size.eyebrow - 1.5),
                t.faint,
            );
            let gx = (x - g.size().x / 2.0).clamp(outer.min.x, outer.max.x - g.size().x);
            p.galley(pos2(gx, plot.max.y + 4.0), g, t.faint);
        }
        resp
    }

    /// The dotted fill under the mean line, from the cache when revision, size and colour
    /// match.
    fn dot_mesh(&self, ui: &Ui, plot: Rect, mean: &[Option<Pos2>], c: Color32) -> Arc<Mesh> {
        let key = self.id.with("dots");
        if let Some(hit) = ui.ctx().data(|d| d.get_temp::<DotCache>(key))
            && hit.rev == self.series.rev
            && hit.size == plot.size()
            && hit.color == c
        {
            return hit.mesh;
        }
        DOT_MESH_BUILDS.fetch_add(1, Ordering::Relaxed);
        let mut mesh = Mesh::default();
        let step = 6.0;
        let dot = crate::ds::color::alpha(c, 0.22);
        let n = mean.len();
        let mut x = step / 2.0;
        while x < plot.width() {
            // the mean's height at this x (linear between buckets)
            let f = x / plot.width() * (n.max(2) - 1) as f32;
            let i = (f.floor() as usize).min(n.saturating_sub(2));
            let top = match (
                mean.get(i).copied().flatten(),
                mean.get(i + 1).copied().flatten(),
            ) {
                (Some(a), Some(b)) => Some(a.y + (b.y - a.y) * (f - i as f32)),
                (Some(a), None) | (None, Some(a)) => Some(a.y),
                _ => None,
            };
            if let Some(top) = top {
                let mut y = plot.height() - step / 2.0;
                while y + plot.min.y > top {
                    mesh.add_colored_rect(Rect::from_center_size(pos2(x, y), vec2(1.6, 1.6)), dot);
                    y -= step;
                }
            }
            x += step;
        }
        let mesh = Arc::new(mesh);
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                key,
                DotCache {
                    rev: self.series.rev,
                    size: plot.size(),
                    color: c,
                    mesh: mesh.clone(),
                },
            );
        });
        mesh
    }
}
