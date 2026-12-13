//! wgpu renderer: instancing, edges, picking.

pub mod anim;
pub mod atlas;
pub mod blur;
pub mod camera;
pub mod glow;
pub mod gpu;
pub mod grid;
pub mod heat;
pub mod lamps;
pub mod lighting;
pub mod limits;
pub mod mem;
#[cfg(feature = "offscreen")]
pub mod offscreen;
pub mod pick;
pub mod plan_camera;
pub mod quality;
pub mod renderer;
pub mod scene;
pub mod shadow;
pub mod slots;
pub mod ssao;
pub mod symbols;
pub mod views;

pub use anim::{Tween, ease_out_cubic};
pub use blur::{BlurChain, BlurRegions};
pub use camera::{Aabb, CameraPose, FLY_MS, OrbitCamera, Ray};
pub use glow::{GLOW_GAIN, GlowInstance, GlowKind, GlowSource, cone_mesh, glow_sources};
pub use gpu::{DEPTH_FORMAT, GpuContext, GpuError, GpuHealth, GpuOptions, OFFSCREEN_FORMAT};
pub use lighting::{FaceLight, face_light};
pub use limits::{MAX_ASSET_TEXTURE, MAX_SURFACE_DIMENSION, cap_limits, fit_surface, pi_limits};
pub use mem::{GpuAllocation, GpuMemTracker, TrackedBuffer, TrackedTexture, texture_bytes};
pub use pick::PickSet;
pub use plan_camera::PlanCamera;
pub use quality::{Quality, QualitySettings, auto_level, low_power_igpu, touch_tier};
pub use renderer::Renderer;
pub use scene::*;
pub use shadow::{ShadowMap, light_view_proj, sun_direction};
