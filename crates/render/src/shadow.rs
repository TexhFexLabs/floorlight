//! The sun's shadow map (P5.2.2): one cached `Depth32Float` square texture, an orthographic
//! light matrix fitted to the house, and a 3×3 PCF lookup in the main pass. The map is
//! re-rendered only when it is dirty: the sun moved, the house changed or a door or window
//! leaf moves.

use bytemuck::{Pod, Zeroable};
use floorlight_protocol::SunState;
use glam::{Mat4, Vec3};

use crate::gpu::{DEPTH_FORMAT, GpuContext};
use crate::mem::TrackedTexture;

/// Shadow map size at High quality.
pub const SHADOW_SIZE_HIGH: u32 = 2048;
/// Shadow map size at Medium and Low quality.
pub const SHADOW_SIZE_LOW: u32 = 1024;
/// Depth bias of the shadow pass.
pub const SHADOW_BIAS_CONSTANT: i32 = 2;
pub const SHADOW_BIAS_SLOPE: f32 = 2.0;

/// The unit direction toward the sun in house coordinates (x east, y north, z up), with
/// the house's `north_deg` (how far the house's +y is turned from north, clockwise):
/// `a = azimuth + north_deg`, `dir = (sin a · cos e, cos a · cos e, sin e)`.
pub fn sun_direction(sun: &SunState, north_deg: f32) -> Vec3 {
    let a = (sun.azimuth_deg + north_deg).to_radians();
    let e = sun.elevation_deg.to_radians();
    Vec3::new(a.sin() * e.cos(), a.cos() * e.cos(), e.sin())
}

/// The light's view-projection for a sun `dir`: an orthographic box around the eight
/// corners of `min…max`, depth 0 at the sun's side.
pub fn light_view_proj(dir: Vec3, min: Vec3, max: Vec3) -> Mat4 {
    let dir = dir.normalize_or(Vec3::Z);
    let centre = (min + max) / 2.0;
    let radius = ((max - min).length() / 2.0).max(1.0);
    let up = if dir.z.abs() > 0.99 { Vec3::Y } else { Vec3::Z };
    let view = glam::camera::rh::view::look_at_mat4(centre + dir * radius * 2.0, centre, up);
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for i in 0..8 {
        let c = Vec3::new(
            if i & 1 == 0 { min.x } else { max.x },
            if i & 2 == 0 { min.y } else { max.y },
            if i & 4 == 0 { min.z } else { max.z },
        );
        let v = view.transform_point3(c);
        lo = lo.min(v);
        hi = hi.max(v);
    }
    // a small margin so nothing sits exactly on the edge
    let m = 0.05;
    glam::camera::rh::proj::directx::orthographic(
        lo.x - m,
        hi.x + m,
        lo.y - m,
        hi.y + m,
        -hi.z - m,
        -lo.z + m,
    ) * view
}

/// The light uniform (binding 7 of the main pass, binding 0 of the shadow pass).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct LightUniform {
    pub view_proj: [[f32; 4]; 4],
    /// Toward the sun.
    pub dir: [f32; 4],
    /// x: 1 = a sun is known, y: 1 = day, z: one shadow texel in uv, w: 1 = 16-tap PCF.
    pub params: [f32; 4],
    /// The face light (L1, ADR 0052): hemisphere sky and ground, and the sun's colour ×
    /// strength ([`crate::lighting::face_light`]). Only the main pass reads them.
    pub sky: [f32; 4],
    pub ground: [f32; 4],
    pub sun: [f32; 4],
}

impl LightUniform {
    /// No sun: the shaders keep today's fixed key light.
    pub const NONE: Self = Self {
        view_proj: [[0.0; 4]; 4],
        dir: [0.0; 4],
        params: [0.0; 4],
        sky: [0.0; 4],
        ground: [0.0; 4],
        sun: [0.0; 4],
    };
}

/// The depth texture of the shadow map.
pub struct ShadowMap {
    _texture: TrackedTexture,
    pub view: wgpu::TextureView,
    pub size: u32,
}

impl ShadowMap {
    /// A square `Depth32Float` map (`size` ≤ 2048, a content texture).
    pub fn new(gpu: &GpuContext, size: u32) -> Self {
        let size = size.clamp(1, crate::MAX_ASSET_TEXTURE);
        let texture = TrackedTexture::new(
            &gpu.device,
            &wgpu::TextureDescriptor {
                label: Some("shadow map"),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            &gpu.mem,
        );
        let view = texture.texture.create_view(&Default::default());
        Self {
            _texture: texture,
            view,
            size,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sun(az: f32, el: f32) -> SunState {
        SunState {
            azimuth_deg: az,
            elevation_deg: el,
            day: el > 0.0,
        }
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-5
    }

    #[test]
    fn sun_direction_respects_north() {
        let (c, s) = (30f32.to_radians().cos(), 30f32.to_radians().sin());
        assert!(near(
            sun_direction(&sun(180.0, 30.0), 0.0),
            Vec3::new(0.0, -c, s)
        ));
        assert!(near(
            sun_direction(&sun(180.0, 30.0), 90.0),
            Vec3::new(-c, 0.0, s)
        ));
        assert!(near(sun_direction(&sun(90.0, 0.0), 0.0), Vec3::X), "east");
    }

    #[test]
    fn light_matrix_contains_the_house() {
        let (min, max) = (Vec3::new(-1.0, 2.0, 0.0), Vec3::new(14.0, 9.0, 6.0));
        for dir in [
            sun_direction(&sun(90.0, 15.0), 0.0),
            sun_direction(&sun(180.0, 60.0), 30.0),
            sun_direction(&sun(270.0, 10.0), 0.0),
            Vec3::Z,
        ] {
            let m = light_view_proj(dir, min, max);
            for i in 0..8 {
                let c = Vec3::new(
                    if i & 1 == 0 { min.x } else { max.x },
                    if i & 2 == 0 { min.y } else { max.y },
                    if i & 4 == 0 { min.z } else { max.z },
                );
                let p = m.project_point3(c);
                assert!(p.x.abs() <= 1.0 && p.y.abs() <= 1.0, "{dir} {c}: {p}");
                assert!((0.0..=1.0).contains(&p.z), "{dir} {c}: {p}");
            }
            // the side facing the sun is nearer to the light
            let top = m.project_point3((min + max) / 2.0 + dir);
            let bottom = m.project_point3((min + max) / 2.0 - dir);
            assert!(top.z < bottom.z);
        }
    }
}
