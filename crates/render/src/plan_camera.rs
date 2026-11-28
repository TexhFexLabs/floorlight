//! The editor's top-down orthographic camera (P2.2.1). Floor coordinates: x right, y up
//! on screen; screen pixels: origin top-left, y down.

use glam::{Vec2, Vec3};

use crate::camera::Aabb;
use crate::scene::CameraUniform;

/// Zoom limits: 1 mm to 1 m per logical pixel.
const M_PER_PX: (f32, f32) = (0.001, 1.0);

/// A top-down orthographic view of one floor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanCamera {
    /// The floor point in the middle of the viewport.
    pub center: Vec2,
    /// Metres per logical pixel.
    pub m_per_px: f32,
}

impl Default for PlanCamera {
    fn default() -> Self {
        Self {
            center: Vec2::ZERO,
            m_per_px: 0.02,
        }
    }
}

impl PlanCamera {
    /// Floor point under a logical pixel.
    pub fn screen_to_floor(&self, px: Vec2, viewport: Vec2) -> Vec2 {
        let d = px - viewport / 2.0;
        self.center + Vec2::new(d.x, -d.y) * self.m_per_px
    }

    /// Logical pixel of a floor point.
    pub fn floor_to_screen(&self, p: Vec2, viewport: Vec2) -> Vec2 {
        let d = (p - self.center) / self.m_per_px;
        viewport / 2.0 + Vec2::new(d.x, -d.y)
    }

    /// Moves the view with a pointer drag of `delta` logical pixels.
    pub fn pan(&mut self, delta: Vec2) {
        self.center -= Vec2::new(delta.x, -delta.y) * self.m_per_px;
    }

    /// `factor > 1` zooms in; the floor point under `focus_px` stays put.
    pub fn zoom(&mut self, factor: f32, focus_px: Vec2, viewport: Vec2) {
        if !(factor.is_finite() && factor > 0.0) {
            return;
        }
        let before = self.screen_to_floor(focus_px, viewport);
        self.m_per_px = (self.m_per_px / factor).clamp(M_PER_PX.0, M_PER_PX.1);
        self.center += before - self.screen_to_floor(focus_px, viewport);
    }

    /// Shows `bounds` (x/y) with a 5 % margin.
    pub fn fit(&mut self, bounds: Aabb, viewport: Vec2) {
        let size = (bounds.max - bounds.min).truncate().max(Vec2::splat(1.0));
        self.center = ((bounds.min + bounds.max) / 2.0).truncate();
        self.m_per_px =
            ((size / viewport.max(Vec2::ONE)).max_element() * 1.05).clamp(M_PER_PX.0, M_PER_PX.1);
    }

    /// The camera uniform: looking straight down from just above `top` (world z, the
    /// floor's ceiling) onto the floor at `elevation`; everything above the eye (upper
    /// floors) is clipped. `viewport` is in logical pixels, `size` the target in physical
    /// ones.
    pub fn uniform(
        &self,
        viewport: Vec2,
        size: (u32, u32),
        elevation: f32,
        top: f32,
    ) -> CameraUniform {
        let half = viewport / 2.0 * self.m_per_px;
        let eye = self.center.extend(top + 0.05);
        let view =
            glam::camera::rh::view::look_at_mat4(eye, self.center.extend(elevation), Vec3::Y);
        let depth = top + 0.05 - elevation + 1.0;
        let proj = glam::camera::rh::proj::directx::orthographic(
            -half.x, half.x, -half.y, half.y, 0.01, depth,
        );
        CameraUniform::new(proj * view, eye, size)
    }
}

#[cfg(test)]
mod tests {
    use glam::Mat4;

    use super::*;

    const VP: Vec2 = Vec2::new(800.0, 600.0);

    #[test]
    fn roundtrip() {
        let cam = PlanCamera {
            center: Vec2::new(3.0, 2.0),
            m_per_px: 0.01,
        };
        for p in [Vec2::ZERO, Vec2::new(5.5, -1.25), Vec2::new(3.0, 2.0)] {
            let back = cam.screen_to_floor(cam.floor_to_screen(p, VP), VP);
            assert!(back.distance(p) < 1e-4, "{p} → {back}");
        }
        // the centre is the middle of the viewport; +y floor is up on screen
        assert!(
            cam.floor_to_screen(Vec2::new(3.0, 2.0), VP)
                .distance(VP / 2.0)
                < 1e-4
        );
        assert!(cam.floor_to_screen(Vec2::new(3.0, 3.0), VP).y < 300.0);
    }

    #[test]
    fn fit_shows_the_bounds_with_a_margin() {
        let mut cam = PlanCamera::default();
        let b = Aabb {
            min: Vec3::new(0.0, 0.0, 0.0),
            max: Vec3::new(20.0, 10.0, 2.6),
        };
        cam.fit(b, VP);
        for corner in [Vec2::ZERO, Vec2::new(20.0, 10.0)] {
            let s = cam.floor_to_screen(corner, VP);
            assert!(s.x > 0.0 && s.x < VP.x && s.y > 0.0 && s.y < VP.y, "{s}");
        }
        // 5 % margin on the tighter axis (x: 20 m over 800 px)
        assert!((cam.m_per_px - 20.0 * 1.05 / 800.0).abs() < 1e-6);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        let mut cam = PlanCamera {
            center: Vec2::ZERO,
            m_per_px: 0.02,
        };
        let focus = Vec2::new(600.0, 150.0);
        let before = cam.screen_to_floor(focus, VP);
        cam.zoom(2.0, focus, VP);
        assert!((cam.m_per_px - 0.01).abs() < 1e-6);
        assert!(cam.screen_to_floor(focus, VP).distance(before) < 1e-4);
    }

    #[test]
    fn pan_follows_the_pointer() {
        let mut cam = PlanCamera {
            center: Vec2::ZERO,
            m_per_px: 0.01,
        };
        let p = Vec2::new(100.0, 100.0);
        let under = cam.screen_to_floor(p, VP);
        cam.pan(Vec2::new(40.0, -20.0));
        assert!(
            cam.screen_to_floor(p + Vec2::new(40.0, -20.0), VP)
                .distance(under)
                < 1e-5
        );
    }

    #[test]
    fn projection_matches_screen_mapping() {
        let cam = PlanCamera {
            center: Vec2::new(1.0, 1.0),
            m_per_px: 0.01,
        };
        let u = cam.uniform(VP, (800, 600), 0.0, 3.0);
        let vp = Mat4::from_cols_array_2d(&u.view_proj);
        let p = Vec2::new(2.5, 0.25);
        let clip = vp.project_point3(p.extend(1.0));
        let s = cam.floor_to_screen(p, VP);
        let ndc = Vec2::new(s.x / VP.x * 2.0 - 1.0, 1.0 - s.y / VP.y * 2.0);
        assert!(
            Vec2::new(clip.x, clip.y).distance(ndc) < 1e-4,
            "{clip} vs {ndc}"
        );
        assert!((0.0..=1.0).contains(&clip.z), "inside the depth range");
        // above the ceiling (an upper floor) is clipped
        let above = vp.project_point3(p.extend(3.2));
        assert!(
            !(0.0..=1.0).contains(&above.z),
            "upper floors are cut away: {above}"
        );
    }
}
