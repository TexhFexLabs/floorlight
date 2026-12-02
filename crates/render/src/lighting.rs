//! Face lighting (L1, ADR 0052): a hemisphere light (sky above, ground below) plus the
//! sun's Lambert term per face normal. The strengths and colours follow the real sun
//! elevation from Home Assistant; at night a calm, slightly cool moonlight level keeps
//! everything readable. Computed on the CPU when the sun changes (never per frame) and
//! handed to the scene shaders in the light uniform.

use glam::Vec3;

/// The fixed key light without a known sun (towards the light, normalised in the shader).
pub const KEY_DIR: Vec3 = Vec3::new(0.4, 0.3, 0.86);

/// The face light of one sun state: `colour × (mix(ground, sky, n.z · ½ + ½) + sun ·
/// max(n · dir, 0) · shadow)`. Linear RGB factors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceLight {
    /// The hemisphere's upper colour (a face looking straight up).
    pub sky: [f32; 3],
    /// The hemisphere's lower colour (a face looking straight down).
    pub ground: [f32; 3],
    /// The directional light's colour × strength (zero at night).
    pub sun: [f32; 3],
}

/// No sun known: the old blueprint key light (0.55 + 0.45 · lambert) as hemisphere + key.
const NO_SUN: FaceLight = FaceLight {
    sky: [0.62, 0.62, 0.62],
    ground: [0.50, 0.50, 0.50],
    sun: [0.40, 0.40, 0.40],
};

/// Night: a calm, slightly cool moonlight (about the old flat 0.45), never darker.
const MOON_SKY: [f32; 3] = [0.47, 0.49, 0.54];
const MOON_GROUND: [f32; 3] = [0.41, 0.41, 0.43];

/// Day, sun low (warm) and high (near white).
const SUN_LOW: [f32; 3] = [1.0, 0.78, 0.58];
const SUN_HIGH: [f32; 3] = [1.0, 0.97, 0.92];
/// The sun's strength at full height (the old 0.8 · lambert).
const SUN_STRENGTH: f32 = 0.8;
const DAY_SKY_LOW: [f32; 3] = [0.40, 0.40, 0.42];
const DAY_SKY_HIGH: [f32; 3] = [0.46, 0.47, 0.50];
const DAY_GROUND: [f32; 3] = [0.36, 0.35, 0.34];

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The face light for the sun `dir` (towards the sun, `None` = unknown) and HA's `day`.
/// Twilight (sun from −6° to 3°) blends moonlight into daylight, so the change at sunset
/// is gradual; the sun's warmth and strength follow its elevation up to about 35°.
pub fn face_light(sun: Option<Vec3>, day: bool) -> FaceLight {
    let Some(dir) = sun else {
        return NO_SUN;
    };
    let z = dir.normalize_or(Vec3::Z).z;
    // sin(−6°) ≈ −0.105, sin(3°) ≈ 0.052; without HA's day flag it stays night
    let t = if day {
        smoothstep(-0.105, 0.052, z)
    } else {
        0.0
    };
    // height: 0 at the horizon, 1 from about 35° up
    let h = smoothstep(0.0, 0.57, z);
    let day_sky = mix3(DAY_SKY_LOW, DAY_SKY_HIGH, h);
    let sun_rgb = mix3(SUN_LOW, SUN_HIGH, h);
    let strength = SUN_STRENGTH * smoothstep(0.0, 0.26, z) * t;
    FaceLight {
        sky: mix3(MOON_SKY, day_sky, t),
        ground: mix3(MOON_GROUND, DAY_GROUND, t),
        sun: sun_rgb.map(|c| c * strength),
    }
}

impl FaceLight {
    /// The light factor a face with normal `n` gets from the hemisphere and a fully
    /// visible sun `dir` (the shader's formula; tests and the docs).
    pub fn factor(&self, n: Vec3, dir: Vec3) -> Vec3 {
        let n = n.normalize_or(Vec3::Z);
        let k = n.z * 0.5 + 0.5;
        let hemi = Vec3::from(self.ground).lerp(Vec3::from(self.sky), k);
        hemi + Vec3::from(self.sun) * n.dot(dir.normalize_or(Vec3::Z)).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luma(v: Vec3) -> f32 {
        v.dot(Vec3::new(0.2126, 0.7152, 0.0722))
    }

    fn sun_at(el_deg: f32) -> Vec3 {
        let e = el_deg.to_radians();
        Vec3::new(0.0, -e.cos(), e.sin())
    }

    /// L1: a face looking up gets more of the sky than a wall, a wall more than a face
    /// looking down, by day, by night and without a sun.
    #[test]
    fn hemisphere_lights_top_faces_most() {
        for (sun, day) in [
            (None, false),
            (Some(sun_at(40.0)), true),
            (Some(sun_at(-20.0)), false),
        ] {
            let l = face_light(sun, day);
            // a direction the faces below never face, so only the hemisphere counts
            let away = Vec3::NEG_X;
            let up = luma(l.factor(Vec3::Z, away));
            let side = luma(l.factor(Vec3::X, away));
            let down = luma(l.factor(Vec3::NEG_Z, away));
            assert!(up > side && side > down, "{sun:?}: {up} {side} {down}");
        }
    }

    /// L1: the sun's strength follows its elevation; noon is brighter than evening on a
    /// face that looks at the sun, and the low sun is warmer.
    #[test]
    fn sun_strength_and_warmth_follow_the_elevation() {
        let noon = face_light(Some(sun_at(60.0)), true);
        let evening = face_light(Some(sun_at(8.0)), true);
        assert!(luma(Vec3::from(noon.sun)) > luma(Vec3::from(evening.sun)) + 0.2);
        // warmth: red over blue
        let warm = |c: [f32; 3]| c[0] / c[2].max(1e-6);
        assert!(warm(evening.sun) > warm(noon.sun) + 0.1);
        // a high sun keeps the old full strength (0.8 · lambert)
        assert!((noon.sun[0] - 0.8).abs() < 0.01, "{:?}", noon.sun);
    }

    /// L1: at night the sun term is off and everything stays readable: no face drops
    /// below the old flat night level by more than a little, and the top faces are
    /// slightly brighter than the walls.
    #[test]
    fn night_is_calm_and_readable() {
        let night = face_light(Some(sun_at(-20.0)), false);
        assert_eq!(night.sun, [0.0; 3]);
        for n in [Vec3::Z, Vec3::X, Vec3::Y, Vec3::new(0.6, 0.0, 0.8)] {
            let f = luma(night.factor(n, sun_at(-20.0)));
            assert!((0.42..=0.55).contains(&f), "{n}: {f}");
        }
        // cool: blue over red
        assert!(night.sky[2] > night.sky[0]);
        // HA says night while the geometric sun is just above the horizon (refraction,
        // a stale value): night wins
        assert_eq!(face_light(Some(sun_at(1.0)), false).sun, [0.0; 3]);
    }

    /// L1: twilight blends; just below the horizon with `day` it is between night and day.
    #[test]
    fn twilight_blends_night_into_day() {
        let night = face_light(Some(sun_at(-20.0)), false);
        let dusk = face_light(Some(sun_at(-2.0)), true);
        let day = face_light(Some(sun_at(30.0)), true);
        let f = |l: &FaceLight| luma(l.factor(Vec3::X, Vec3::NEG_Z));
        assert!(dusk.sky != night.sky && dusk.sky != day.sky);
        assert!(f(&dusk).is_finite());
        // the sun at the horizon adds nothing yet
        assert!(luma(Vec3::from(dusk.sun)) < 1e-3);
    }

    /// Without a sun the look stays the blueprint key light: about 0.55 on a wall facing
    /// away from the key and about 0.95 on a top face.
    #[test]
    fn no_sun_keeps_the_blueprint_key_light() {
        let l = face_light(None, false);
        let key = KEY_DIR.normalize();
        let top = luma(l.factor(Vec3::Z, key));
        let away = luma(l.factor(Vec3::NEG_X, key));
        assert!((top - 0.95).abs() < 0.03, "{top}");
        assert!((away - 0.56).abs() < 0.03, "{away}");
    }
}
