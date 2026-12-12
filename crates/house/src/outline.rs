//! Outline segments for the edge pass (ADR 0063): segments on one support line merge into
//! one run, so no edge is drawn twice and collinear pieces never leave a seam.

use glam::Vec3;

/// Two directions are parallel below this cross-product length.
const PARALLEL: f32 = 1e-4;
/// A segment lies on a line closer than this (metres).
const ON_LINE_M: f32 = 5e-4;
/// Intervals closer than this along their line join (metres); shorter runs are dropped.
const JOIN_M: f32 = 1e-4;

/// One outline segment with the slots it follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seg {
    pub a: Vec3,
    pub b: Vec3,
    /// The wall (or other tag) the segment belongs to.
    pub tag: u32,
    /// A second wall for segments two walls share (a corner); equal to `tag` otherwise.
    pub tag2: u32,
    /// Only segments with the same key merge (the wall chain, the edge kind).
    pub key: u32,
}

impl Seg {
    /// A segment of one tag.
    pub fn new(a: Vec3, b: Vec3, tag: u32, key: u32) -> Self {
        Self {
            a,
            b,
            tag,
            tag2: tag,
            key,
        }
    }
}

/// The direction of `d` with a fixed sign, so a segment and its reverse share it.
fn canonical(d: Vec3) -> Vec3 {
    let flip = if d.x.abs() > 1e-6 {
        d.x < 0.0
    } else if d.y.abs() > 1e-6 {
        d.y < 0.0
    } else {
        d.z < 0.0
    };
    if flip { -d } else { d }
}

struct Line {
    origin: Vec3,
    dir: Vec3,
    key: u32,
    /// `(t0, t1, index of the segment)` along `dir` from `origin`.
    spans: Vec<(f32, f32, usize)>,
}

impl Line {
    fn holds(&self, s: &Seg, dir: Vec3) -> bool {
        if s.key != self.key || self.dir.cross(dir).length() > PARALLEL {
            return false;
        }
        let off = s.a - self.origin;
        (off - self.dir * off.dot(self.dir)).length() < ON_LINE_M
    }
}

/// Merges the segments of each support line (and key) into disjoint runs: duplicates
/// collapse, overlapping and touching pieces join, gaps stay open. A run takes the tags of
/// its first piece. The order is deterministic: lines in the order they first appear,
/// runs along each line.
pub fn merge_segments(segs: &[Seg]) -> Vec<Seg> {
    let mut lines: Vec<Line> = Vec::new();
    for (i, s) in segs.iter().enumerate() {
        let d = s.b - s.a;
        let len = d.length();
        if !len.is_finite() || len < JOIN_M {
            continue;
        }
        let dir = canonical(d / len);
        let line = match lines.iter().position(|l| l.holds(s, dir)) {
            Some(k) => &mut lines[k],
            None => {
                lines.push(Line {
                    origin: s.a,
                    dir,
                    key: s.key,
                    spans: Vec::new(),
                });
                lines.last_mut().expect("just pushed")
            }
        };
        let (ta, tb) = (
            (s.a - line.origin).dot(line.dir),
            (s.b - line.origin).dot(line.dir),
        );
        line.spans.push((ta.min(tb), ta.max(tb), i));
    }
    let mut out = Vec::new();
    for line in &mut lines {
        line.spans
            .sort_by(|x, y| x.0.total_cmp(&y.0).then(x.2.cmp(&y.2)));
        let mut run: Option<(f32, f32, usize)> = None;
        let emit = |r: (f32, f32, usize), out: &mut Vec<Seg>| {
            if r.1 - r.0 >= JOIN_M {
                let first = segs[r.2];
                out.push(Seg {
                    a: line.origin + line.dir * r.0,
                    b: line.origin + line.dir * r.1,
                    ..first
                });
            }
        };
        for &span in &line.spans {
            run = match run {
                Some(r) if span.0 <= r.1 + JOIN_M => Some((r.0, r.1.max(span.1), r.2.min(span.2))),
                Some(r) => {
                    emit(r, &mut out);
                    Some(span)
                }
                None => Some(span),
            };
        }
        if let Some(r) = run {
            emit(r, &mut out);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn s(a: [f32; 3], b: [f32; 3], tag: u32) -> Seg {
        Seg::new(Vec3::from(a), Vec3::from(b), tag, 0)
    }

    fn ends(v: &[Seg]) -> Vec<([f32; 3], [f32; 3])> {
        v.iter()
            .map(|s| {
                let r = |p: Vec3| (p * 1e4).round().to_array().map(|c| c / 1e4);
                (r(s.a), r(s.b))
            })
            .collect()
    }

    #[test]
    fn duplicates_collapse() {
        let out = merge_segments(&[
            s([0.0, 0.0, 2.5], [4.0, 0.0, 2.5], 1),
            s([4.0, 0.0, 2.5], [0.0, 0.0, 2.5], 2),
            s([0.0, 0.0, 2.5], [4.0, 0.0, 2.5], 3),
        ]);
        assert_eq!(ends(&out), [([0.0, 0.0, 2.5], [4.0, 0.0, 2.5])]);
        assert_eq!(out[0].tag, 1, "the first piece's tag");
    }

    #[test]
    fn collinear_touching_pieces_join() {
        let out = merge_segments(&[
            s([0.0, 1.0, 0.0], [0.0, 1.0, 0.9], 0),
            s([0.0, 1.0, 0.9], [0.0, 1.0, 2.1], 0),
            s([0.0, 1.0, 2.1], [0.0, 1.0, 2.5], 0),
        ]);
        assert_eq!(ends(&out), [([0.0, 1.0, 0.0], [0.0, 1.0, 2.5])]);
    }

    #[test]
    fn overlapping_pieces_join() {
        let out = merge_segments(&[
            s([0.0, 0.0, 0.0], [3.0, 0.0, 0.0], 0),
            s([2.0, 0.0, 0.0], [5.0, 0.0, 0.0], 0),
        ]);
        assert_eq!(ends(&out), [([0.0, 0.0, 0.0], [5.0, 0.0, 0.0])]);
    }

    #[test]
    fn gaps_stay_open() {
        let out = merge_segments(&[
            s([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0),
            s([2.0, 0.0, 0.0], [3.0, 0.0, 0.0], 0),
        ]);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn different_keys_never_merge() {
        let mut b = s([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0);
        b.key = 7;
        let out = merge_segments(&[s([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0), b]);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn parallel_lines_stay_apart() {
        let out = merge_segments(&[
            s([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0),
            s([0.0, 0.01, 0.0], [1.0, 0.01, 0.0], 0),
            s([0.0, 0.0, 0.01], [1.0, 0.0, 0.01], 0),
        ]);
        assert_eq!(out.len(), 3);
    }

    #[test]
    fn zero_length_segments_are_dropped() {
        assert!(merge_segments(&[s([1.0, 1.0, 1.0], [1.0, 1.0, 1.0], 0)]).is_empty());
    }

    /// Whether `t` lies in one of the closed intervals.
    fn covered(spans: &[(f32, f32)], t: f32) -> bool {
        spans.iter().any(|&(a, b)| t >= a && t <= b)
    }

    proptest! {
        /// The merged runs cover exactly the inputs' union, are disjoint and sorted.
        #[test]
        fn merge_preserves_covered_set(
            raw in proptest::collection::vec((-50i32..50, 1i32..20), 1..12),
            angle in 0.0f32..std::f32::consts::TAU,
        ) {
            let dir = Vec3::new(angle.cos(), angle.sin(), 0.0);
            let origin = Vec3::new(1.5, -2.0, 2.5);
            let spans: Vec<(f32, f32)> = raw
                .iter()
                .map(|&(start, len)| (start as f32 * 0.1, (start + len) as f32 * 0.1))
                .collect();
            let segs: Vec<Seg> = spans
                .iter()
                .enumerate()
                .map(|(i, &(a, b))| {
                    // alternate the direction: reversed segments count the same
                    let (p, q) = (origin + dir * a, origin + dir * b);
                    if i % 2 == 0 { Seg::new(p, q, 0, 0) } else { Seg::new(q, p, 0, 0) }
                })
                .collect();
            let out = merge_segments(&segs);
            let mut runs: Vec<(f32, f32)> = out
                .iter()
                .map(|s| {
                    let (a, b) = ((s.a - origin).dot(dir), (s.b - origin).dot(dir));
                    (a.min(b), a.max(b))
                })
                .collect();
            runs.sort_by(|x, y| x.0.total_cmp(&y.0));
            for w in runs.windows(2) {
                prop_assert!(w[0].1 < w[1].0, "runs overlap or touch: {:?}", runs);
            }
            // sample between the 0.1 m grid points: in a run ⇔ in an input
            for k in -500..700 {
                let t = k as f32 * 0.1 + 0.05;
                prop_assert_eq!(covered(&runs, t), covered(&spans, t), "t = {}", t);
            }
        }
    }
}
