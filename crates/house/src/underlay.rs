//! Floor-plan underlay geometry (1.3, ADR 0067): where an image's pixels lie on the floor
//! and the two-point calibration. Image pixels run right (+x) and down (+y); the floor's
//! y runs up, so an unturned image maps pixel (x, y) to `origin + (x, -y) · m_per_px`.
//! The image turns counter-clockwise around its origin (the top-left pixel corner).

use glam::Vec2;

use crate::model::Underlay;

/// The floor point of image pixel position `px` (fractional pixels).
pub fn pixel_to_floor(u: &Underlay, px: Vec2) -> Vec2 {
    let local = Vec2::new(px.x, -px.y) * u.m_per_px;
    Vec2::from(u.origin) + Vec2::from_angle(u.rotation_deg.to_radians()).rotate(local)
}

/// The image pixel position at floor point `p` (the inverse of [`pixel_to_floor`]).
pub fn floor_to_pixel(u: &Underlay, p: Vec2) -> Vec2 {
    let local = Vec2::from_angle(-u.rotation_deg.to_radians()).rotate(p - Vec2::from(u.origin));
    Vec2::new(local.x, -local.y) / u.m_per_px.max(1e-9)
}

/// The image's corners on the floor: top-left, top-right, bottom-right, bottom-left.
pub fn corners(u: &Underlay) -> [Vec2; 4] {
    let (w, h) = (u.px.0 as f32, u.px.1 as f32);
    [
        Vec2::ZERO,
        Vec2::new(w, 0.0),
        Vec2::new(w, h),
        Vec2::new(0.0, h),
    ]
    .map(|p| pixel_to_floor(u, p))
}

/// The scale from two image points `a`, `b` (pixels) that are `metres` apart in reality.
/// `None` when the points coincide or the distance is not positive.
pub fn calibrate_scale(a: Vec2, b: Vec2, metres: f32) -> Option<f32> {
    let d = a.distance(b);
    (d > 1.0 && metres.is_finite() && metres > 0.0).then_some(metres / d)
}

/// `u` with the scale of a two-point calibration, keeping image point `a` where it is on
/// the floor (so the part of the plan the user looked at does not jump).
pub fn calibrated(u: &Underlay, a: Vec2, b: Vec2, metres: f32) -> Option<Underlay> {
    let scale = calibrate_scale(a, b, metres)?;
    let anchor = pixel_to_floor(u, a);
    let mut out = u.clone();
    out.m_per_px = scale;
    let moved = pixel_to_floor(&out, a);
    out.origin = (Vec2::from(out.origin) + anchor - moved).into();
    Some(out)
}

/// A new underlay for an image of `px` pixels, centred on `centre` at a first guess of
/// 1 cm per pixel (the user calibrates it next), half transparent.
pub fn placed(asset: &str, px: (u32, u32), centre: Vec2) -> Underlay {
    let m = 0.01;
    let half = Vec2::new(px.0 as f32, -(px.1 as f32)) * m / 2.0;
    Underlay {
        asset: asset.into(),
        px,
        origin: (centre - half).into(),
        m_per_px: m,
        rotation_deg: 0.0,
        opacity: 0.5,
        locked: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u() -> Underlay {
        Underlay {
            asset: "ab".repeat(32).into(),
            px: (1000, 500),
            origin: (2.0, 10.0),
            m_per_px: 0.01,
            rotation_deg: 0.0,
            opacity: 0.5,
            locked: false,
        }
    }

    fn close(a: Vec2, b: Vec2) -> bool {
        a.distance(b) < 1e-4
    }

    #[test]
    fn pixels_map_right_and_down_from_the_origin() {
        let u = u();
        assert!(close(pixel_to_floor(&u, Vec2::ZERO), Vec2::new(2.0, 10.0)));
        assert!(close(
            pixel_to_floor(&u, Vec2::new(100.0, 50.0)),
            Vec2::new(3.0, 9.5)
        ));
        let c = corners(&u);
        assert!(close(c[2], Vec2::new(12.0, 5.0)));
    }

    #[test]
    fn turning_and_the_inverse() {
        let mut u = u();
        u.rotation_deg = 90.0;
        // +x pixels now run along floor +y
        assert!(close(
            pixel_to_floor(&u, Vec2::new(100.0, 0.0)),
            Vec2::new(2.0, 11.0)
        ));
        for p in [Vec2::new(10.0, 20.0), Vec2::new(-3.0, 700.0)] {
            assert!(close(floor_to_pixel(&u, pixel_to_floor(&u, p)), p));
        }
    }

    #[test]
    fn calibration_sets_the_scale_and_keeps_the_first_point() {
        let u = u();
        let (a, b) = (Vec2::new(100.0, 100.0), Vec2::new(500.0, 100.0));
        assert_eq!(calibrate_scale(a, b, 8.0), Some(0.02));
        let before = pixel_to_floor(&u, a);
        let c = calibrated(&u, a, b, 8.0).unwrap();
        assert!((c.m_per_px - 0.02).abs() < 1e-7);
        assert!(close(pixel_to_floor(&c, a), before));
        assert!((pixel_to_floor(&c, a).distance(pixel_to_floor(&c, b)) - 8.0).abs() < 1e-4);
        assert!(calibrated(&u, a, a, 8.0).is_none());
        assert!(calibrated(&u, a, b, 0.0).is_none());
    }

    #[test]
    fn a_new_underlay_is_centred() {
        let p = placed(&"cd".repeat(32), (400, 200), Vec2::new(5.0, 5.0));
        let c = corners(&p);
        assert!(close((c[0] + c[2]) / 2.0, Vec2::new(5.0, 5.0)));
        assert!(p.is_valid());
    }
}
