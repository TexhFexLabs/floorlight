//! Needs a GPU adapter: lavapipe in CI (`WGPU_BACKEND=vulkan`), Metal on the Mac.

use floorlight_render::{GpuContext, GpuOptions, MAX_SURFACE_DIMENSION, cap_limits};

#[test]
fn headless_context() {
    let gpu =
        pollster::block_on(GpuContext::headless(GpuOptions::default())).expect("a GPU adapter");
    eprintln!(
        "adapter: {:?} ({:?}), msaa {}, u32 indices {}",
        gpu.info.name, gpu.info.backend, gpu.msaa, gpu.index_u32
    );
    let limits = gpu.device.limits();
    assert!(
        limits.max_texture_dimension_2d <= MAX_SURFACE_DIMENSION,
        "device limits are Pi-capped"
    );
    assert_eq!(limits, cap_limits(&gpu.adapter.limits()));
    assert!(gpu.msaa == 1 || gpu.msaa == 4);
    assert_eq!(
        gpu.index_u32,
        gpu.adapter
            .get_downlevel_capabilities()
            .flags
            .contains(wgpu::DownlevelFlags::FULL_DRAW_INDEX_UINT32)
    );
    // the tracker is wired up
    let buf = floorlight_render::TrackedBuffer::new(
        &gpu.device,
        &wgpu::BufferDescriptor {
            label: None,
            size: 256,
            usage: wgpu::BufferUsages::VERTEX,
            mapped_at_creation: false,
        },
        &gpu.mem,
    );
    assert_eq!(gpu.mem.total(), 256);
    drop(buf);
    assert_eq!(gpu.mem.total(), 0);
}

#[test]
fn msaa_can_be_disabled() {
    let gpu = pollster::block_on(GpuContext::headless(GpuOptions {
        msaa: 1,
        ..GpuOptions::default()
    }))
    .unwrap();
    assert_eq!(gpu.msaa, 1);
}
