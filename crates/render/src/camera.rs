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
    Coasting {
        elapsed_ms: f32,
    },
    /// Animating to a pose (saved view, room focus).
    Flying {
        from: CameraPose,
        to: CameraPose,
        elapsed_ms: f32,
    },
}

/// How long a camera flight takes by default (ease-in-out; design spec §4.4).
pub const FLY_MS: f32 = 450.0;

/// Where a camera looks from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraPose {
    pub target: Vec3,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    pub distance: f32,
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
    /// How long a flight takes; 0 cuts (motion Reduced).
    fly_ms: f32,
    /// Maps the view into the free stage after projection: `[x shift, y shift, scale]` in
    /// NDC (design §5.2: the stage beside a docked panel; preview 6: below a kiosk's title).
    stage: [f32; 3],
    stage_target: [f32; 3],
    /// The window's width / height (1.1.1): a narrow (portrait) window needs more distance
    /// to show the same house.
    aspect: f32,
    /// The distance a framing or home view asked for at [`Self::REF_ASPECT`], while the user
    /// has not zoomed since: the camera then follows the window's aspect.
    fit: Option<f32>,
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
    /// The window shape saved views and the framing are made for (a 16:10 desktop).
    pub const REF_ASPECT: f32 = 1.6;

    /// Half of the narrower field of view at `aspect`.
    fn half_fov(aspect: f32) -> f32 {
        let v = (Self::FOV_Y_DEG.to_radians() * 0.5).max(1e-3);
        let h = (v.tan() * aspect.max(0.05)).atan();
        v.min(h)
    }

    /// How much farther the camera must be at `aspect` than at [`Self::REF_ASPECT`] to show
    /// the same thing (1 for windows at least as wide as square).
    pub fn aspect_scale(aspect: f32) -> f32 {
        (Self::half_fov(Self::REF_ASPECT).sin() / Self::half_fov(aspect).sin()).max(1.0)
    }

    /// The window's aspect changed (resize, rotation). A framing or home view the user has
    /// not zoomed away from keeps the house in view.
    pub fn set_aspect(&mut self, aspect: f32) {
        if !(aspect.is_finite() && aspect > 0.0) {
            return;
        }
        self.aspect = aspect;
        if let Some(base) = self.fit
            && !matches!(self.motion, Motion::Dragging | Motion::Coasting { .. })
        {
            self.distance =
                (base * Self::aspect_scale(aspect)).clamp(self.min_distance(), self.max_distance());
            if let Motion::Flying { to, .. } = &mut self.motion {
                to.distance = self.distance;
            }
        }
    }

    /// Jumps to a home view framed for a desktop window, widened for this window's aspect and
    /// never closer than the distance that shows the whole house.
    pub fn set_home_pose(&mut self, p: CameraPose) {
        let base = p.distance.max(self.fit_distance_at(p.target));
        self.set_pose(CameraPose {
            distance: base * Self::aspect_scale(self.aspect),
            ..p
        });
        self.fit = Some(base);
    }

    /// Flies to a home view, widened for this window's aspect.
    pub fn animate_home(&mut self, p: CameraPose) {
        let base = p.distance.max(self.fit_distance_at(p.target));
        self.animate_to(CameraPose {
            distance: base * Self::aspect_scale(self.aspect),
            ..p
        });
        self.fit = Some(base);
    }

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
            fly_ms: FLY_MS,
            stage: Self::FULL_STAGE,
            stage_target: Self::FULL_STAGE,
            aspect: Self::REF_ASPECT,
            fit: None,
        };
        cam.distance = cam.fit_distance();
        cam.fit = Some(cam.distance);
        cam
    }

    /// Distance at which a sphere around the target that contains the bounds fits the view.
    fn fit_distance(&self) -> f32 {
        self.fit_distance_at(self.target)
    }

    /// [`Self::fit_distance`] for a camera looking at `target`.
    fn fit_distance_at(&self, target: Vec3) -> f32 {
        let (lo, hi) = (self.bounds.min, self.bounds.max);
        let reach = [lo.x, hi.x]
            .iter()
            .flat_map(|&x| [lo.y, hi.y].map(move |y| (x, y)))
            .flat_map(|(x, y)| [lo.z, hi.z].map(move |z| Vec3::new(x, y, z)))
            .map(|c| c.distance(target))
            .fold(0.0f32, f32::max);
        (reach / (Self::FOV_Y_DEG.to_radians() * 0.5).sin() * 1.05).max(self.min_distance())
    }

    pub fn bounds(&self) -> Aabb {
        self.bounds
    }

    /// Approximate world units per pixel per metre of depth (F11: 3D screen-space pick
    /// padding for thin objects such as LED strips).
    pub fn rad_per_px(&self, viewport: Vec2) -> f32 {
        let h = (viewport.y * self.stage[2].max(0.1)).max(1.0);
        2.0 * (Self::FOV_Y_DEG.to_radians() * 0.5).tan() / h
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

    /// The current pose.
    pub fn pose(&self) -> CameraPose {
        CameraPose {
            target: self.target,
            yaw_deg: self.yaw_deg,
            pitch_deg: self.pitch_deg,
            distance: self.distance,
        }
    }

    /// Jumps to a pose (clamped like any other move).
    pub fn set_pose(&mut self, p: CameraPose) {
        self.target = p.target;
        self.yaw_deg = p.yaw_deg;
        self.pitch_deg = p.pitch_deg.clamp(Self::PITCH_MIN_DEG, Self::PITCH_MAX_DEG);
        self.distance = p.distance.clamp(self.min_distance(), self.max_distance());
        self.motion = Motion::Idle;
        self.fit = None;
    }

    /// Sets the flight time in ms (the UI's motion mode); 0 makes [`Self::animate_to`] cut.
    pub fn set_fly_ms(&mut self, ms: f32) {
        self.fly_ms = ms.max(0.0);
    }

    /// Flies to a pose over the flight time (yaw along the shorter arc, ease-in-out); any
    /// gesture cancels. With a flight time of 0 the next update cuts to the pose.
    pub fn animate_to(&mut self, to: CameraPose) {
        self.fit = None;
        let to = CameraPose {
            pitch_deg: to.pitch_deg.clamp(Self::PITCH_MIN_DEG, Self::PITCH_MAX_DEG),
            distance: to.distance.clamp(self.min_distance(), self.max_distance()),
            ..to
        };
        self.velocity = (0.0, 0.0, Vec3::ZERO);
        self.motion = Motion::Flying {
            from: self.pose(),
            to,
            elapsed_ms: 0.0,
        };
    }

    /// The destination pose if flying, otherwise the current pose.
    fn target_pose(&self) -> CameraPose {
        match self.motion {
            Motion::Flying { to, .. } => to,
            _ => self.pose(),
        }
    }

    /// Animated zoom step for the 3D tool column (`dir > 0` zooms in by 0.8× distance,
    /// `dir < 0` zooms out by 1.25× distance; P8.3.2).
    pub fn zoom_step(&mut self, dir: i8) {
        if dir == 0 {
            return;
        }
        let factor = if dir > 0 { 0.8 } else { 1.25 };
        let mut to = self.target_pose();
        to.distance = (to.distance * factor).clamp(self.min_distance(), self.max_distance());
        self.animate_to(to);
    }

    /// Animates the camera's yaw back to 0° (north; P8.3.2).
    pub fn face_north(&mut self) {
        let mut to = self.target_pose();
        to.yaw_deg = 0.0;
        self.animate_to(to);
    }

    /// Turns the camera around the target by `dyaw_deg` while nothing else moves it (the
    /// demo site's idle turn and tour, ADR 0053). Keeps the framing. `false`: busy.
    pub fn spin(&mut self, dyaw_deg: f32) -> bool {
        if self.motion != Motion::Idle || !dyaw_deg.is_finite() {
            return false;
        }
        self.apply_orbit(dyaw_deg, 0.0);
        true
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
        if matches!(self.motion, Motion::Flying { .. }) {
            self.motion = Motion::Idle;
        }
        self.fit = None;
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

    /// Time constant of the stage easing (it settles in about 6 τ).
    const SHIFT_TAU_MS: f32 = 60.0;
    /// The whole screen: no shift, scale 1.
    pub const FULL_STAGE: [f32; 3] = [0.0, 0.0, 1.0];

    /// Shifts the projection horizontally by `ndc` (0 = centred; `p / width` centres the
    /// model in the stage right of a docked panel `p` px wide). Same as
    /// [`Self::set_stage_target`] with no vertical shift and scale 1.
    pub fn set_shift_target(&mut self, ndc: f32) -> bool {
        self.set_stage_target([ndc, 0.0, 1.0])
    }

    /// Maps the projected view into a stage: NDC' = scale · NDC + (x, y). It eases there in
    /// [`Self::update`], or cuts with reduced motion. Returns whether the target changed.
    pub fn set_stage_target(&mut self, stage: [f32; 3]) -> bool {
        let stage = [
            stage[0].clamp(-1.0, 1.0),
            stage[1].clamp(-1.0, 1.0),
            stage[2].clamp(0.25, 1.0),
        ];
        if stage
            .iter()
            .zip(&self.stage_target)
            .all(|(a, b)| (a - b).abs() < 1e-4)
        {
            return false;
        }
        self.stage_target = stage;
        true
    }

    /// Where the stage mapping eases to.
    pub fn stage_target(&self) -> [f32; 3] {
        self.stage_target
    }

    /// The current horizontal lens shift in NDC.
    pub fn shift(&self) -> f32 {
        self.stage[0]
    }

    fn update_shift(&mut self, dt: f32) -> bool {
        if self.stage == self.stage_target {
            return false;
        }
        let close = self
            .stage
            .iter()
            .zip(&self.stage_target)
            .all(|(a, b)| (a - b).abs() < 1e-3);
        if self.fly_ms <= 0.0 || close {
            self.stage = self.stage_target;
        } else {
            let k = 1.0 - (-dt / Self::SHIFT_TAU_MS).exp();
            for (v, t) in self.stage.iter_mut().zip(self.stage_target) {
                *v += (t - *v) * k;
            }
        }
        true
    }

    /// Advances inertia. Returns `true` while the camera still moves (keep redrawing).
    pub fn update(&mut self, dt_ms: f32) -> bool {
        let dt = dt_ms.max(1e-3);
        let shifted = self.update_shift(dt);
        self.update_motion(dt) | shifted
    }

    fn update_motion(&mut self, dt: f32) -> bool {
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
            Motion::Flying {
                from,
                to,
                elapsed_ms,
            } => {
                let elapsed = elapsed_ms + dt;
                let t = if self.fly_ms <= 0.0 {
                    1.0
                } else {
                    crate::anim::ease_in_out_cubic(elapsed / self.fly_ms)
                };
                let dyaw = (to.yaw_deg - from.yaw_deg + 180.0).rem_euclid(360.0) - 180.0;
                self.target = from.target.lerp(to.target, t);
                self.yaw_deg = (from.yaw_deg + dyaw * t).rem_euclid(360.0);
                self.pitch_deg = from.pitch_deg + (to.pitch_deg - from.pitch_deg) * t;
                self.distance = from.distance + (to.distance - from.distance) * t;
                if elapsed >= self.fly_ms {
                    self.motion = Motion::Idle;
                } else {
                    self.motion = Motion::Flying {
                        from,
                        to,
                        elapsed_ms: elapsed,
                    };
                }
                true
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
        self.motion != Motion::Idle || self.stage != self.stage_target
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
        let vp = look_at_view_proj(
            self.eye(),
            self.target,
            Self::FOV_Y_DEG.to_radians(),
            aspect,
            near,
            far,
        );
        if self.stage == Self::FULL_STAGE {
            vp
        } else {
            let [x, y, k] = self.stage;
            Mat4::from_translation(Vec3::new(x, y, 0.0))
                * Mat4::from_scale(Vec3::new(k, k, 1.0))
                * vp
        }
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

    /// Every corner of `b` lies inside the view (NDC within ±1).
    fn all_in_view(c: &OrbitCamera, b: Aabb, viewport: Vec2) -> bool {
        let vp = c.view_proj(viewport);
        [b.min.x, b.max.x].iter().all(|&x| {
            [b.min.y, b.max.y].iter().all(|&y| {
                [b.min.z, b.max.z].iter().all(|&z| {
                    let p = vp * glam::Vec4::new(x, y, z, 1.0);
                    let n = p / p.w;
                    n.x.abs() <= 1.0 && n.y.abs() <= 1.0
                })
            })
        })
    }

    /// 1.1.1: the framing fits the house on a portrait phone too (the horizontal field of
    /// view is the narrow one there), and follows the window until the user moves.
    #[test]
    fn spin_turns_only_an_idle_camera_and_keeps_the_fit() {
        let b = Aabb {
            min: Vec3::new(0.0, 0.0, 0.0),
            max: Vec3::new(10.0, 8.0, 3.0),
        };
        let mut c = OrbitCamera::framing(b);
        let (yaw, dist, pitch) = (c.yaw_deg, c.distance, c.pitch_deg);
        assert!(c.spin(10.0));
        assert!((c.yaw_deg - (yaw + 10.0)).rem_euclid(360.0) < 1e-3);
        assert_eq!((c.distance, c.pitch_deg), (dist, pitch));
        c.set_aspect(0.5);
        assert!(c.distance > dist, "the fit survives a spin");
        c.grab();
        assert!(!c.spin(10.0), "a drag owns the camera");
    }

    #[test]
    fn framing_fits_portrait_and_follows_the_aspect() {
        let b = Aabb {
            min: Vec3::ZERO,
            max: Vec3::new(12.0, 10.0, 2.6),
        };
        let phone = Vec2::new(390.0, 844.0);
        let mut c = OrbitCamera::framing(b);
        let desk = c.distance;
        c.set_aspect(phone.x / phone.y);
        assert!(c.distance > desk * 1.3, "{} vs {desk}", c.distance);
        assert!(all_in_view(&c, b, phone));
        // back to a wide window: the desktop distance again
        c.set_aspect(1.6);
        assert!((c.distance - desk).abs() < 1e-3);
        // a home view framed on a desktop is widened the same way on the phone
        let home = CameraPose {
            target: b.centre(),
            yaw_deg: 135.0,
            pitch_deg: 54.0,
            distance: desk,
        };
        c.set_aspect(phone.x / phone.y);
        c.set_home_pose(home);
        assert!(c.distance > desk * 1.3);
        // a home view saved too close still shows the whole house (the owner's flat: 15 m
        // where 18 m are needed)
        c.set_aspect(1.6);
        c.set_home_pose(CameraPose {
            distance: desk * 0.6,
            ..home
        });
        assert!(
            all_in_view(&c, b, Vec2::new(1440.0, 900.0)),
            "{}",
            c.distance
        );
        c.set_aspect(phone.x / phone.y);
        assert!(all_in_view(&c, b, phone), "{}", c.distance);
        // once the user zooms, the window size no longer moves the camera
        c.zoom_step(1);
        let user = c.distance;
        c.set_aspect(1.6);
        assert!((c.distance - user).abs() < 1e-3);
    }

    fn flying() -> OrbitCamera {
        OrbitCamera::framing(Aabb {
            min: Vec3::ZERO,
            max: Vec3::new(10.0, 8.0, 2.6),
        })
    }

    #[test]
    fn animate_to_reaches_pose_in_fly_ms() {
        let mut c = flying();
        let to = CameraPose {
            target: Vec3::new(2.0, 3.0, 0.0),
            yaw_deg: 120.0,
            pitch_deg: 60.0,
            distance: 6.0,
        };
        c.animate_to(to);
        assert!(c.is_moving());
        let mut frames = 0;
        while c.update(16.0) {
            frames += 1;
            assert!(frames < 40, "stops");
        }
        assert!(
            (frames as f32 * 16.0 - FLY_MS).abs() <= 32.0,
            "{frames} frames"
        );
        let p = c.pose();
        assert!(p.target.distance(to.target) < 1e-4);
        assert!((p.yaw_deg - 120.0).abs() < 1e-3 && (p.pitch_deg - 60.0).abs() < 1e-3);
        assert!((p.distance - 6.0).abs() < 1e-3);
    }

    #[test]
    fn fly_eases_in_and_out() {
        let mut c = flying();
        let from = c.pose();
        c.animate_to(CameraPose {
            distance: from.distance + 10.0,
            ..from
        });
        let mut d = vec![from.distance];
        while c.update(16.0) {
            d.push(c.distance);
        }
        let steps: Vec<f32> = d.windows(2).map(|w| w[1] - w[0]).collect();
        let mid = steps[steps.len() / 2];
        assert!(steps[0] < mid * 0.3, "slow start: {steps:?}");
        assert!(*steps.last().unwrap() < mid * 0.3, "slow end: {steps:?}");
    }

    #[test]
    fn zero_fly_time_cuts() {
        let mut c = flying();
        c.set_fly_ms(0.0);
        let to = CameraPose {
            yaw_deg: 120.0,
            ..c.pose()
        };
        c.animate_to(to);
        assert!(c.update(16.0), "one frame draws the cut");
        assert!((c.yaw_deg - 120.0).abs() < 1e-3);
        assert!(!c.update(16.0), "then idle");
    }

    #[test]
    fn shorter_arc() {
        let mut c = flying();
        c.yaw_deg = 350.0;
        c.animate_to(CameraPose {
            yaw_deg: 10.0,
            ..c.pose()
        });
        let mut max_dist_from_zero: f32 = 0.0;
        while c.update(16.0) {
            let y = c.yaw_deg.rem_euclid(360.0);
            max_dist_from_zero = max_dist_from_zero.max(y.min(360.0 - y));
        }
        assert!(
            max_dist_from_zero <= 10.0 + 1e-3,
            "through 0°, not 180°: {max_dist_from_zero}"
        );
    }

    #[test]
    fn gesture_cancels_animation() {
        let mut c = flying();
        let start = c.pose();
        c.animate_to(CameraPose {
            yaw_deg: start.yaw_deg + 90.0,
            ..start
        });
        c.update(16.0);
        c.orbit(5.0, 0.0);
        for _ in 0..40 {
            c.update(16.0);
        }
        assert!(
            (c.yaw_deg - (start.yaw_deg + 90.0)).abs() > 10.0,
            "the flight stopped"
        );
        let mut z = flying();
        z.animate_to(CameraPose {
            distance: 3.0,
            ..z.pose()
        });
        z.zoom(1.2, Vec2::new(400.0, 300.0), Vec2::new(800.0, 600.0));
        assert!(!z.update(16.0), "zooming ends the flight too");
    }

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

    /// Design §5.2: with the detail panel docked, the stage shifts so the model centres in
    /// the free area; the target lands right of the centre and rays still hit it.
    #[test]
    fn stage_shift_moves_the_target_right_and_eases() {
        let mut c = cam();
        assert!(!c.set_shift_target(0.0), "no change");
        assert!(c.set_shift_target(0.4));
        assert!(c.is_moving(), "the shift eases in");
        let mut frames = 0;
        while c.update(16.0) {
            frames += 1;
            assert!(frames < 60, "the shift settles");
        }
        assert!(frames > 3, "it animates, not cuts");
        let clip = c.view_proj(VP) * c.target.extend(1.0);
        assert!((clip.x / clip.w - 0.4).abs() < 1e-3, "{}", clip.x / clip.w);
        let px = Vec2::new(VP.x * 0.7, VP.y * 0.5);
        let r = c.ray(px, VP);
        let to_target = (c.target - r.origin).normalize();
        assert!(r.dir.dot(to_target) > 0.9999);

        // reduced motion cuts
        c.set_fly_ms(0.0);
        assert!(c.set_shift_target(0.0));
        c.update(16.0);
        assert!(!c.is_moving());
        let clip = c.view_proj(VP) * c.target.extend(1.0);
        assert!((clip.x / clip.w).abs() < 1e-3);

        // a smaller stage below the title: the target moves down and the view shrinks
        assert!(c.set_stage_target([0.1, -0.2, 0.7]));
        c.update(16.0);
        let clip = c.view_proj(VP) * c.target.extend(1.0);
        assert!((clip.x / clip.w - 0.1).abs() < 1e-3);
        assert!((clip.y / clip.w + 0.2).abs() < 1e-3);
        let px = Vec2::new(VP.x * 0.55, VP.y * 0.6);
        let r = c.ray(px, VP);
        assert!(r.dir.dot((c.target - r.origin).normalize()) > 0.9999);
    }

    #[test]
    fn zoom_step_animates_distance() {
        let mut c = cam();
        let d0 = c.distance;
        c.zoom_step(1);
        while c.update(16.0) {}
        assert!(
            (c.distance - d0 * 0.8).abs() < 1e-3,
            "{} vs {}",
            c.distance,
            d0 * 0.8
        );
        c.zoom_step(-1);
        while c.update(16.0) {}
        assert!((c.distance - d0).abs() < 1e-3, "{} vs {}", c.distance, d0);
    }

    #[test]
    fn face_north_animates_yaw_to_zero() {
        let mut c = cam();
        c.yaw_deg = 120.0;
        c.face_north();
        while c.update(16.0) {}
        assert!(
            c.yaw_deg.abs() < 1e-3 || (c.yaw_deg - 360.0).abs() < 1e-3,
            "yaw={}",
            c.yaw_deg
        );
    }
}
