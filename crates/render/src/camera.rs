//! Orbit camera with clamps and exponential inertia (SPEC §8.5, ADR 0020).

use glam::{Mat4, Vec2, Vec3, Vec4Swizzles};

use crate::scene::{CameraUniform, look_at_view_proj};

/// Axis-aligned bounding box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub fn centre(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    pub fn radius(&self) -> f32 {
        (self.max - self.min).length() * 0.5
    }

    /// The bounds of a set of points (`None` when empty).
    pub fn of_points(points: impl IntoIterator<Item = Vec3>) -> Option<Self> {
        points.into_iter().fold(None, |acc, p| match acc {
            None => Some(Self { min: p, max: p }),
            Some(b) => Some(Self {
                min: b.min.min(p),
                max: b.max.max(p),
            }),
        })
    }
}

/// A ray with a unit direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: Vec3,
    pub dir: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Motion {
    Idle,
    Dragging,
    Coasting { elapsed_ms: f32 },
}

/// Orbits around a target on the ground plane; Z is up.
#[derive(Clone, Debug, PartialEq)]
pub struct OrbitCamera {
    pub target: Vec3,
    /// Direction the camera looks from, around +Z.
    pub yaw_deg: f32,
    /// Elevation above the ground plane.
    pub pitch_deg: f32,
    pub distance: f32,
    bounds: Aabb,
    motion: Motion,
    /// Movement since the last `update` while dragging: (yaw°, pitch°, pan in world units).
    pending: (f32, f32, Vec3),
    /// Velocities per ms: (yaw°, pitch°, pan).
    velocity: (f32, f32, Vec3),
}

impl OrbitCamera {
    pub const PITCH_MIN_DEG: f32 = 20.0;
    pub const PITCH_MAX_DEG: f32 = 89.0;
    pub const INERTIA_TAU_MS: f32 = 100.0;
    /// Coasting stops after this many τ (5 % of the release speed is left).
    const COAST_TAUS: f32 = 3.0;
    pub const FOV_Y_DEG: f32 = 45.0;
    /// Orbit speed in degrees per pixel.
    pub const DEG_PER_PX: f32 = 0.3;

    /// Frames `bounds` from the default angle (yaw 45°, pitch 55°).
    pub fn framing(bounds: Aabb) -> Self {
        let centre = bounds.centre();
        let mut cam = Self {
            target: Vec3::new(centre.x, centre.y, bounds.min.z),
            yaw_deg: 45.0,
            pitch_deg: 55.0,
            distance: 1.0,
            bounds,
            motion: Motion::Idle,
            pending: (0.0, 0.0, Vec3::ZERO),
            velocity: (0.0, 0.0, Vec3::ZERO),
        };
        cam.distance = cam.fit_distance();
        cam
    }

    /// Distance at which a sphere around the target that contains the bounds fits the view.
    fn fit_distance(&self) -> f32 {
        let (lo, hi) = (self.bounds.min, self.bounds.max);
        let reach = [lo.x, hi.x]
            .iter()
            .flat_map(|&x| [lo.y, hi.y].map(move |y| (x, y)))
            .flat_map(|(x, y)| [lo.z, hi.z].map(move |z| Vec3::new(x, y, z)))
            .map(|c| c.distance(self.target))
            .fold(0.0f32, f32::max);
        (reach / (Self::FOV_Y_DEG.to_radians() * 0.5).sin() * 1.05).max(self.min_distance())
    }

    pub fn bounds(&self) -> Aabb {
        self.bounds
    }

    pub fn min_distance(&self) -> f32 {
        1.0
    }

    pub fn max_distance(&self) -> f32 {
        (self.bounds.radius() / (Self::FOV_Y_DEG.to_radians() * 0.5).sin() * 2.5)
            .max(self.min_distance() * 2.0)
    }

    /// Unit vector from the target to the eye.
    fn back(&self) -> Vec3 {
        let (yaw, pitch) = (self.yaw_deg.to_radians(), self.pitch_deg.to_radians());
        Vec3::new(
            -yaw.cos() * pitch.cos(),
            -yaw.sin() * pitch.cos(),
            pitch.sin(),
        )
    }

    pub fn eye(&self) -> Vec3 {
        self.target + self.back() * self.distance
    }

    /// A pointer is down on the scene: stop coasting.
    pub fn grab(&mut self) {
        self.motion = Motion::Dragging;
        self.pending = (0.0, 0.0, Vec3::ZERO);
        self.velocity = (0.0, 0.0, Vec3::ZERO);
    }

    fn drag(&mut self) {
        if self.motion != Motion::Dragging {
            self.grab();
        }
    }

    pub fn orbit(&mut self, dx_px: f32, dy_px: f32) {
        self.drag();
        let (dyaw, dpitch) = (-dx_px * Self::DEG_PER_PX, dy_px * Self::DEG_PER_PX);
        self.apply_orbit(dyaw, dpitch);
        self.pending.0 += dyaw;
        self.pending.1 += dpitch;
    }

    fn apply_orbit(&mut self, dyaw: f32, dpitch: f32) {
        self.yaw_deg = (self.yaw_deg + dyaw).rem_euclid(360.0);
        self.pitch_deg = (self.pitch_deg + dpitch).clamp(Self::PITCH_MIN_DEG, Self::PITCH_MAX_DEG);
    }

    /// World units per pixel at the target distance.
    fn units_per_px(&self, viewport: Vec2) -> f32 {
        2.0 * self.distance * (Self::FOV_Y_DEG.to_radians() * 0.5).tan() / viewport.y.max(1.0)
    }

    /// Moves the scene with the pointer.
    pub fn pan(&mut self, dx_px: f32, dy_px: f32, viewport: Vec2) {
        self.drag();
        let s = self.units_per_px(viewport);
        let fwd = (-self.back() * Vec3::new(1.0, 1.0, 0.0)).normalize_or(Vec3::Y);
        let right = fwd.cross(Vec3::Z).normalize_or(Vec3::X);
        let delta = -right * dx_px * s + fwd * dy_px * s;
        self.apply_pan(delta);
        self.pending.2 += delta;
    }

    fn apply_pan(&mut self, delta: Vec3) {
        let t = self.target + Vec3::new(delta.x, delta.y, 0.0);
        self.target = Vec3::new(
            t.x.clamp(self.bounds.min.x, self.bounds.max.x),
            t.y.clamp(self.bounds.min.y, self.bounds.max.y),
            self.target.z,
        );
    }

    /// `factor > 1` zooms in, towards the point under `focus_px`.
    pub fn zoom(&mut self, factor: f32, focus_px: Vec2, viewport: Vec2) {
        if !(factor.is_finite() && factor > 0.0) {
            return;
        }
        let old = self.distance;
        let new = (old / factor).clamp(self.min_distance(), self.max_distance());
        if let Some(hit) = self.ground_hit(focus_px, viewport) {
            let k = 1.0 - new / old;
            self.apply_pan((hit - self.target) * k);
        }
        self.distance = new;
    }

    /// Where the ray under `px` meets the target's ground plane.
    fn ground_hit(&self, px: Vec2, viewport: Vec2) -> Option<Vec3> {
        let r = self.ray(px, viewport);
        if r.dir.z.abs() < 1e-6 {
            return None;
        }
        let t = (self.target.z - r.origin.z) / r.dir.z;
        (t > 0.0).then(|| r.origin + r.dir * t)
    }

    /// The pointer was released: keep moving with the last velocity, decaying.
    pub fn release(&mut self) {
        let moving =
            self.velocity.0.abs() + self.velocity.1.abs() + self.velocity.2.length() > 1e-6;
        self.motion = if moving {
            Motion::Coasting { elapsed_ms: 0.0 }
        } else {
            Motion::Idle
        };
    }

    /// Advances inertia. Returns `true` while the camera still moves (keep redrawing).
    pub fn update(&mut self, dt_ms: f32) -> bool {
        let dt = dt_ms.max(1e-3);
        match self.motion {
            Motion::Idle => false,
            Motion::Dragging => {
                let (y, p, pan) = std::mem::replace(&mut self.pending, (0.0, 0.0, Vec3::ZERO));
                // light smoothing of the drag velocity
                self.velocity = (
                    0.5 * self.velocity.0 + 0.5 * y / dt,
                    0.5 * self.velocity.1 + 0.5 * p / dt,
                    0.5 * self.velocity.2 + 0.5 * pan / dt,
                );
                y != 0.0 || p != 0.0 || pan != Vec3::ZERO
            }
            Motion::Coasting { elapsed_ms } => {
                let elapsed = elapsed_ms + dt;
                if elapsed >= Self::COAST_TAUS * Self::INERTIA_TAU_MS {
                    self.motion = Motion::Idle;
                    self.velocity = (0.0, 0.0, Vec3::ZERO);
                    return false;
                }
                let (vy, vp, vpan) = self.velocity;
                self.apply_orbit(vy * dt, vp * dt);
                self.apply_pan(vpan * dt);
                let decay = (-dt / Self::INERTIA_TAU_MS).exp();
                self.velocity = (vy * decay, vp * decay, vpan * decay);
                self.motion = Motion::Coasting {
                    elapsed_ms: elapsed,
                };
                true
            }
        }
    }

    pub fn is_moving(&self) -> bool {
        self.motion != Motion::Idle
    }

    fn near_far(&self) -> (f32, f32) {
        (
            (self.distance * 0.01).max(0.05),
            self.distance + self.bounds.radius() * 4.0 + 10.0,
        )
    }

    pub fn view_proj(&self, viewport: Vec2) -> Mat4 {
        let (near, far) = self.near_far();
        let aspect = viewport.x.max(1.0) / viewport.y.max(1.0);
        look_at_view_proj(
            self.eye(),
            self.target,
            Self::FOV_Y_DEG.to_radians(),
            aspect,
            near,
            far,
        )
    }

    pub fn uniform(&self, size: (u32, u32)) -> CameraUniform {
        CameraUniform::new(
            self.view_proj(Vec2::new(size.0 as f32, size.1 as f32)),
            self.eye(),
            size,
        )
    }

    /// The ray from the eye through pixel `px` (origin top-left, y down).
    pub fn ray(&self, px: Vec2, viewport: Vec2) -> Ray {
        let inv = self.view_proj(viewport).inverse();
        let ndc = Vec2::new(
            px.x / viewport.x.max(1.0) * 2.0 - 1.0,
            1.0 - px.y / viewport.y.max(1.0) * 2.0,
        );
        let far = inv * ndc.extend(1.0).extend(1.0);
        let far = far.xyz() / far.w;
        let eye = self.eye();
        Ray {
            origin: eye,
            dir: (far - eye).normalize(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam() -> OrbitCamera {
        OrbitCamera::framing(Aabb {
            min: Vec3::new(0.0, 0.0, 0.0),
            max: Vec3::new(10.0, 8.0, 2.6),
        })
    }

    const VP: Vec2 = Vec2::new(800.0, 600.0);

    #[test]
    fn framing_looks_at_the_centre() {
        let c = cam();
        assert!(
            c.target.distance(Vec3::new(5.0, 4.0, 0.0)) < 1e-5,
            "target on the floor plane at the centre"
        );
        assert_eq!((c.yaw_deg, c.pitch_deg), (45.0, 55.0));
        assert!(c.distance > 5.0);
    }

    #[test]
    fn pitch_clamped() {
        let mut c = cam();
        c.orbit(0.0, 10_000.0);
        assert_eq!(c.pitch_deg, OrbitCamera::PITCH_MAX_DEG);
        c.orbit(0.0, -10_000.0);
        assert_eq!(c.pitch_deg, OrbitCamera::PITCH_MIN_DEG);
    }

    #[test]
    fn orbit_changes_yaw() {
        let mut c = cam();
        let before = c.yaw_deg;
        c.orbit(100.0, 0.0);
        assert!((c.yaw_deg - before).abs() > 10.0);
    }

    #[test]
    fn zoom_clamped_to_bounds() {
        let mut c = cam();
        for _ in 0..200 {
            c.zoom(1.5, VP * 0.5, VP);
        }
        assert!(
            (c.distance - c.min_distance()).abs() < 1e-4,
            "{}",
            c.distance
        );
        for _ in 0..200 {
            c.zoom(1.0 / 1.5, VP * 0.5, VP);
        }
        assert!((c.distance - c.max_distance()).abs() < 1e-3);
        assert!(c.max_distance() > c.min_distance());
    }

    #[test]
    fn zoom_towards_cursor_moves_target() {
        let mut c = cam();
        let t0 = c.target;
        c.zoom(1.5, Vec2::new(700.0, 300.0), VP);
        assert!(
            c.target.distance(t0) > 0.1,
            "zooming at the right edge pulls the target right"
        );
        let mut c2 = cam();
        c2.zoom(1.5, VP * 0.5, VP);
        assert!(
            c2.target.distance(t0) < 1e-3,
            "zooming at the centre keeps the target"
        );
    }

    #[test]
    fn pan_moves_target_and_stays_in_bounds() {
        let mut c = cam();
        let t0 = c.target;
        c.pan(50.0, 0.0, VP);
        assert!(c.target.distance(t0) > 0.1);
        assert!(
            (c.target.z - t0.z).abs() < 1e-6,
            "pan stays on the ground plane"
        );
        for _ in 0..1000 {
            c.pan(500.0, 500.0, VP);
        }
        assert!(c.target.x >= 0.0 && c.target.x <= 10.0 && c.target.y >= 0.0 && c.target.y <= 8.0);
    }

    #[test]
    fn inertia_settles_within_400ms() {
        let mut c = cam();
        // drag for a few frames, then let go
        for _ in 0..5 {
            c.orbit(20.0, 0.0);
            assert!(c.update(16.0));
        }
        c.release();
        let mut t = 0.0;
        let mut moving = true;
        let before = c.yaw_deg;
        while moving && t < 1000.0 {
            moving = c.update(16.0);
            t += 16.0;
        }
        assert!(!moving && t <= 400.0, "settled after {t} ms");
        assert!(
            (c.yaw_deg - before).abs() > 1.0,
            "inertia carried the camera on"
        );
        assert!(!c.update(16.0), "stays settled");
    }

    #[test]
    fn idle_camera_does_not_move() {
        let mut c = cam();
        assert!(!c.update(16.0));
    }

    #[test]
    fn grabbing_again_stops_inertia() {
        let mut c = cam();
        c.orbit(20.0, 0.0);
        c.update(16.0);
        c.release();
        c.update(16.0);
        c.grab();
        let yaw = c.yaw_deg;
        c.update(16.0);
        assert_eq!(c.yaw_deg, yaw);
    }

    #[test]
    fn ray_through_centre_hits_target() {
        let c = cam();
        let r = c.ray(VP * 0.5, VP);
        assert!(r.origin.distance(c.eye()) < 1e-3);
        let to_target = (c.target - r.origin).normalize();
        assert!(
            r.dir.dot(to_target) > 0.9999,
            "{:?} vs {:?}",
            r.dir,
            to_target
        );
        assert!((r.dir.length() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn ray_right_of_centre_points_right() {
        let c = cam();
        let mid = c.ray(VP * 0.5, VP);
        let right = c.ray(Vec2::new(799.0, 300.0), VP);
        let screen_right = mid.dir.cross(Vec3::Z).normalize();
        assert!(right.dir.dot(screen_right) > 0.0);
    }
}
