//! Sparklines and detail line charts for dashboard tiles (P4.4.3).
//!
//! [`SparkCache`] caches the screen-space points per entity and rebuilds them only when
//! [`HistoryStore::revision`] or the tile's chart rect changes. Unchanged frames draw with
//! `Painter::line_segment` calls from the cached `Vec<egui::Pos2>` and allocate nothing on
//! our side (D16).

use std::collections::HashMap;
use std::fmt::Write as _;

use floorlight_core::history::{Bucket, HistoryStore, MINUTES};
use floorlight_protocol::EntityRef;

struct SparkEntry {
    present: bool,
    revision: u32,
    rect: egui::Rect,
    points: Vec<egui::Pos2>,
}

/// Cached sparkline points per tile entity.
#[derive(Default)]
pub struct SparkCache {
    entries: HashMap<EntityRef, SparkEntry>,
    rebuilds: u64,
    scratch: Vec<Bucket>,
}

impl SparkCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// How many times any sparkline point buffer has been rebuilt (tests assert no rebuild
    /// when revision and rect stay equal).
    pub fn rebuilds(&self) -> u64 {
        self.rebuilds
    }

    /// The cached points of `id`, if built.
    pub fn points(&self, id: &EntityRef) -> Option<&[egui::Pos2]> {
        self.entries.get(id).map(|e| e.points.as_slice())
    }

    /// Ensures the cached points for `id` in `rect` match `store`'s revision. Returns the
    /// cached points (NaN separates empty gaps).
    pub fn ensure(
        &mut self,
        id: &EntityRef,
        rect: egui::Rect,
        store: &HistoryStore,
    ) -> &[egui::Pos2] {
        let series = store.series(id);
        let present = series.is_some();
        let revision = series.map_or(0, |s| store.revision(s));

        let stale = match self.entries.get(id) {
            Some(e) => e.present != present || e.revision != revision || e.rect != rect,
            None => true,
        };
        if stale {
            self.rebuilds += 1;
            self.scratch.clear();
            if let Some(s) = series {
                let (_, it) = store.buckets(s);
                self.scratch.extend(it);
            }
            let entry = match self.entries.get_mut(id) {
                Some(e) => e,
                None => self
                    .entries
                    .entry(id.clone())
                    .or_insert_with(|| SparkEntry {
                        present,
                        revision,
                        rect,
                        points: Vec::new(),
                    }),
            };
            entry.present = present;
            entry.revision = revision;
            entry.rect = rect;
            rebuild_points(&self.scratch, rect, &mut entry.points);
        }
        self.entries.get(id).map_or(&[], |e| e.points.as_slice())
    }

    /// Draws the 24 h sparkline of `id` into `rect` with `Painter::line_segment`.
    pub fn draw(
        &mut self,
        painter: &egui::Painter,
        rect: egui::Rect,
        id: &EntityRef,
        store: &HistoryStore,
        stroke: egui::Stroke,
    ) {
        let pts = self.ensure(id, rect, store);
        for w in pts.windows(2) {
            if w[0].x.is_finite() && w[1].x.is_finite() {
                painter.line_segment([w[0], w[1]], stroke);
            }
        }
    }
}

/// Downsamples `buckets` (oldest → newest) into at most `floor(rect.width() / 2)` points
/// (≥ 2 when wide enough), preserving NaN gaps without consecutive NaNs.
fn rebuild_points(buckets: &[Bucket], rect: egui::Rect, out: &mut Vec<egui::Pos2>) {
    out.clear();
    if buckets.is_empty() || rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for b in buckets {
        if b.avg.is_finite() {
            lo = lo.min(b.avg);
            hi = hi.max(b.avg);
        }
    }
    if !lo.is_finite() {
        return;
    }
    let span = hi - lo;
    let cols = ((rect.width() / 2.0).floor() as usize).clamp(2, buckets.len());
    let n = buckets.len();
    let mut prev_gap = true;
    for c in 0..cols {
        let start = c * n / cols;
        let end = ((c + 1) * n / cols).max(start + 1).min(n);
        let mut sum = 0.0f64;
        let mut count = 0u32;
        for b in &buckets[start..end] {
            if b.avg.is_finite() {
                sum += f64::from(b.avg);
                count += 1;
            }
        }
        if count == 0 {
            if !prev_gap {
                out.push(egui::pos2(f32::NAN, f32::NAN));
                prev_gap = true;
            }
            continue;
        }
        let avg = (sum / f64::from(count)) as f32;
        let tx = if cols <= 1 {
            1.0
        } else {
            c as f32 / (cols - 1) as f32
        };
        let ty = if span.abs() < 1e-6 {
            0.5
        } else {
            ((avg - lo) / span).clamp(0.0, 1.0)
        };
        let x = rect.left() + tx * rect.width();
        let y = rect.bottom() - ty * rect.height();
        out.push(egui::pos2(x, y));
        prev_gap = false;
    }
    if out.last().is_some_and(|p| !p.x.is_finite()) {
        out.pop();
    }
}

fn fmt_axis(v: f32, lang: &str) -> String {
    let mut s = String::new();
    if v.abs() >= 100.0 {
        let _ = write!(s, "{v:.0}");
    } else {
        let _ = write!(s, "{v:.1}");
    }
    if lang == "de"
        && let Some(i) = s.find('.')
    {
        s.replace_range(i..=i, ",");
    }
    s
}

/// Draws a 24 h detail line chart with min/max band, avg curve and optional threshold lines.
#[allow(clippy::too_many_arguments)]
pub fn draw_detail_chart(
    ui: &mut egui::Ui,
    id: &EntityRef,
    store: &HistoryStore,
    warn: Option<f32>,
    crit: Option<f32>,
    accent: egui::Color32,
    lang: &str,
    empty_label: &str,
) {
    let width = ui.available_width().max(260.0);
    let height = 220.0;
    let (full, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let painter = ui.painter_at(full);
    painter.rect_filled(
        full,
        6.0,
        egui::Color32::from_rgba_unmultiplied(14, 22, 32, 230),
    );
    let pad_l = 48.0;
    let pad_r = 12.0;
    let pad_t = 12.0;
    let pad_b = 24.0;
    let plot = egui::Rect::from_min_max(
        egui::pos2(full.left() + pad_l, full.top() + pad_t),
        egui::pos2(full.right() - pad_r, full.bottom() - pad_b),
    );
    if plot.width() < 8.0 || plot.height() < 8.0 {
        return;
    }
    let Some(s) = store.series(id) else {
        painter.text(
            plot.center(),
            egui::Align2::CENTER_CENTER,
            empty_label,
            egui::FontId::proportional(14.0),
            egui::Color32::from_gray(160),
        );
        return;
    };
    let (_, it) = store.buckets(s);
    let buckets: Vec<Bucket> = it.collect();
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for b in &buckets {
        if b.avg.is_finite() {
            lo = lo.min(b.min).min(b.avg);
            hi = hi.max(b.max).max(b.avg);
        }
    }
    if !lo.is_finite() {
        painter.text(
            plot.center(),
            egui::Align2::CENTER_CENTER,
            empty_label,
            egui::FontId::proportional(14.0),
            egui::Color32::from_gray(160),
        );
        return;
    }
    if (hi - lo).abs() < 1e-4 {
        lo -= 1.0;
        hi += 1.0;
    } else {
        let margin = (hi - lo) * 0.08;
        lo -= margin;
        hi += margin;
    }
    let y_of = |v: f32| -> f32 {
        let t = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
        plot.bottom() - t * plot.height()
    };

    // subtle horizontal grid + axis labels
    let grid_col = egui::Color32::from_rgba_unmultiplied(255, 255, 255, 22);
    let text_col = egui::Color32::from_gray(175);
    let font = egui::FontId::proportional(11.0);
    for step in 0..=2 {
        let f = step as f32 / 2.0;
        let v = lo + (hi - lo) * f;
        let y = plot.bottom() - f * plot.height();
        painter.line_segment(
            [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
            egui::Stroke::new(1.0, grid_col),
        );
        painter.text(
            egui::pos2(plot.left() - 6.0, y),
            egui::Align2::RIGHT_CENTER,
            fmt_axis(v, lang),
            font.clone(),
            text_col,
        );
    }

    // threshold lines if within the visible range
    for (thresh, col) in [
        (
            warn,
            egui::Color32::from_rgba_unmultiplied(245, 175, 50, 150),
        ),
        (
            crit,
            egui::Color32::from_rgba_unmultiplied(235, 85, 75, 170),
        ),
    ] {
        if let Some(t) = thresh
            && t >= lo
            && t <= hi
        {
            let y = y_of(t);
            painter.line_segment(
                [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
                egui::Stroke::new(1.0, col),
            );
        }
    }

    // downsample into columns for min/max band and avg curve
    let cols = ((plot.width() / 2.0).floor() as usize).clamp(2, MINUTES);
    let n = buckets.len();
    let band_col = accent.linear_multiply(0.3);
    let mut prev_avg: Option<egui::Pos2> = None;
    for c in 0..cols {
        let start = c * n / cols;
        let end = ((c + 1) * n / cols).max(start + 1).min(n);
        let mut b_min = f32::INFINITY;
        let mut b_max = f32::NEG_INFINITY;
        let mut sum = 0.0f64;
        let mut count = 0u32;
        for b in &buckets[start..end] {
            if b.avg.is_finite() {
                b_min = b_min.min(b.min);
                b_max = b_max.max(b.max);
                sum += f64::from(b.avg);
                count += 1;
            }
        }
        if count == 0 {
            prev_avg = None;
            continue;
        }
        let x = plot.left() + (c as f32 / (cols - 1) as f32) * plot.width();
        let y_lo = y_of(b_min);
        let y_hi = y_of(b_max);
        if (y_lo - y_hi).abs() >= 1.0 {
            painter.line_segment(
                [egui::pos2(x, y_hi), egui::pos2(x, y_lo)],
                egui::Stroke::new(2.0, band_col),
            );
        }
        let pt = egui::pos2(x, y_of((sum / f64::from(count)) as f32));
        if let Some(prev) = prev_avg {
            painter.line_segment([prev, pt], egui::Stroke::new(2.0, accent));
        }
        prev_avg = Some(pt);
    }

    // X-axis time labels
    for (frac, label, align) in [
        (0.0, "-24 h", egui::Align2::LEFT_TOP),
        (0.5, "-12 h", egui::Align2::CENTER_TOP),
        (1.0, "0 h", egui::Align2::RIGHT_TOP),
    ] {
        painter.text(
            egui::pos2(plot.left() + frac * plot.width(), plot.bottom() + 4.0),
            align,
            label,
            font.clone(),
            text_col,
        );
    }
}
