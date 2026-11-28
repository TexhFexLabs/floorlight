//! wgpu renderer: instancing, edges, picking.

pub mod gpu;
pub mod limits;
pub mod mem;

pub use gpu::{GpuContext, GpuError, GpuOptions};
pub use limits::{cap_limits, pi_limits};
pub use mem::{GpuAllocation, GpuMemTracker, TrackedBuffer, TrackedTexture, texture_bytes};
