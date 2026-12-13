//! Point sources for the heat field (1.3, ADR 0067): measurements placed in the plan (an
//! ESPHome `wifi_signal`, a lux sensor) interpolated over the rooms of their floor by
//! inverse-distance weighting. Runs when a value changes, never per frame.

use glam::Vec2;

use super::HeatField;

impl HeatField {
    /// Fills the texels inside `rooms` (outlines in floor metres) of layer `floor` from
    /// `points` (position, value), normalised to `scale` like [`HeatField::set_room`].
    ///
    /// A room with points of its own uses only those; another room uses every point of the
    /// floor (walls damp most signals, so the room's own readings are the better guess).
    /// A texel that holds a point takes the point's value exactly. Rooms stay as they are
    /// when there is no finite point at all; texels outside every room are not touched.
    pub fn set_points(
        &mut self,
        floor: usize,
        rooms: &[&[Vec2]],
        points: &[(Vec2, f32)],
        scale: (f32, f32),
    ) {
        if floor >= self.layers.len() {
            return;
        }
        let points: Vec<(Vec2, f32)> = points
            .iter()
            .copied()
            .filter(|(p, v)| v.is_finite() && p.is_finite())
            .collect();
        if points.is_empty() {
            return;
        }
        let (w, h) = self.size;
        let texel = self.texel;
        let origin = self.origin;
        let span = scale.1 - scale.0;
        let span = if span.abs() < f32::EPSILON { 1.0 } else { span };
        let mut own: Vec<(Vec2, f32)> = Vec::with_capacity(points.len());
        for poly in rooms.iter().filter(|p| p.len() >= 3) {
            own.clear();
            own.extend(
                points
                    .iter()
                    .filter(|(p, _)| floorlight_house::rooms::contains(poly, *p)),
            );
            let use_pts: &[(Vec2, f32)] = if own.is_empty() { &points } else { &own };
            let (lo, hi) = poly.iter().fold(
                (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
                |(a, b), &p| (a.min(p), b.max(p)),
            );
            let to_i = |v: f32, n: u32| (v.max(0.0) as u32).min(n.saturating_sub(1));
            let x0 = to_i(((lo.x - origin.x) / texel).floor(), w);
            let x1 = to_i(((hi.x - origin.x) / texel).ceil(), w);
            let y0 = to_i(((lo.y - origin.y) / texel).floor(), h);
            let y1 = to_i(((hi.y - origin.y) / texel).ceil(), h);
            let layer = &mut self.layers[floor];
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let c = origin + (Vec2::new(x as f32, y as f32) + 0.5) * texel;
                    if !floorlight_house::rooms::contains(poly, c) {
                        continue;
                    }
                    let v = idw(use_pts, c, texel * 0.5);
                    let t = ((v - scale.0) / span).clamp(0.0, 1.0);
                    layer[(y * w + x) as usize] = [(t * 255.0).round() as u8, 255];
                }
            }
        }
        self.dirty[floor] = true;
    }
}

/// The inverse-distance weighted value at `at` (power 2); a point closer than `exact`
/// (inside the same texel) gives its own value.
fn idw(points: &[(Vec2, f32)], at: Vec2, exact: f32) -> f32 {
    let mut num = 0.0;
    let mut den = 0.0;
    let mut nearest = (f32::MAX, 0.0);
    for &(p, v) in points {
        let d2 = p.distance_squared(at);
        if d2 < nearest.0 {
            nearest = (d2, v);
        }
        let wgt = 1.0 / d2.max(1e-6);
        num += wgt * v;
        den += wgt;
    }
    if nearest.0 <= exact * exact * 2.0 {
        return nearest.1;
    }
    num / den
}

#[cfg(test)]
mod tests {
    use super::*;
    use floorlight_house::from_ron_str;

    /// A 10 m × 10 m floor (one texel ≈ 2 cm) split into two rooms at x = 5.
    fn field() -> (HeatField, Vec<Vec2>, Vec<Vec2>) {
        let mut house =
            from_ron_str(include_str!("../../../../examples/houses/minimal.ron")).unwrap();
        let f = &mut house.floors[0];
        let pts = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        for (i, (_, p)) in f.nodes.iter_mut().enumerate() {
            *p = pts[i % 4];
        }
        let left = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(5.0, 0.0),
            Vec2::new(5.0, 10.0),
            Vec2::new(0.0, 10.0),
        ];
        let right = vec![
            Vec2::new(5.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(10.0, 10.0),
            Vec2::new(5.0, 10.0),
        ];
        (HeatField::for_house(&house), left, right)
    }

    fn at(f: &HeatField, p: Vec2) -> [u8; 2] {
        let (w, _) = f.size();
        let t = f.extent().x / w as f32;
        let i = ((p - f.origin()) / t).floor();
        f.layer(0)[(i.y as u32 * w + i.x as u32) as usize]
    }

    #[test]
    fn exact_at_points_and_bounded_between() {
        let (mut f, left, _) = field();
        let pts = [(Vec2::new(1.0, 1.0), -80.0), (Vec2::new(4.0, 9.0), -40.0)];
        f.set_points(0, &[&left], &pts, (-90.0, -30.0));
        // −80 dBm on −90…−30 is 1/6, −40 is 5/6
        assert_eq!(at(&f, Vec2::new(1.0, 1.0)), [43, 255]);
        assert_eq!(at(&f, Vec2::new(4.0, 9.0)), [213, 255]);
        for t in f.layer(0).iter().filter(|t| t[1] == 255) {
            assert!((43..=213).contains(&t[0]), "{t:?} outside the readings");
        }
        // half-way lies between
        let mid = at(&f, Vec2::new(2.5, 5.0))[0];
        assert!(mid > 43 && mid < 213);
    }

    #[test]
    fn outside_the_rooms_stays_uncovered() {
        let (mut f, left, _) = field();
        f.set_points(0, &[&left], &[(Vec2::new(1.0, 1.0), -50.0)], (-90.0, -30.0));
        assert_eq!(
            at(&f, Vec2::new(8.0, 5.0)),
            [0, 0],
            "the right room has no outline"
        );
        assert_eq!(at(&f, Vec2::new(2.0, 5.0))[1], 255);
    }

    #[test]
    fn a_room_with_own_points_ignores_the_others() {
        let (mut f, left, right) = field();
        let pts = [(Vec2::new(2.0, 5.0), -80.0), (Vec2::new(8.0, 5.0), -40.0)];
        f.set_points(0, &[&left, &right], &pts, (-90.0, -30.0));
        // every texel of the left room shows the left reading only
        assert_eq!(at(&f, Vec2::new(4.9, 5.0)), [43, 255]);
        assert_eq!(at(&f, Vec2::new(5.1, 5.0)), [213, 255]);
    }

    #[test]
    fn rooms_without_points_of_their_own_use_the_floor() {
        let (mut f, left, right) = field();
        f.set_points(
            0,
            &[&left, &right],
            &[(Vec2::new(2.0, 5.0), -60.0)],
            (-90.0, -30.0),
        );
        assert_eq!(at(&f, Vec2::new(8.0, 5.0)), [128, 255]);
    }

    #[test]
    fn no_finite_point_changes_nothing() {
        let (mut f, left, _) = field();
        let mut out = Vec::new();
        f.take_dirty_layers(&mut out);
        f.set_points(0, &[&left], &[(Vec2::ONE, f32::NAN)], (0.0, 1.0));
        out.clear();
        f.take_dirty_layers(&mut out);
        assert!(out.is_empty());
        assert!(f.layer(0).iter().all(|t| t[1] == 0));
        f.set_points(9, &[&left], &[(Vec2::ONE, 1.0)], (0.0, 1.0));
    }
}
