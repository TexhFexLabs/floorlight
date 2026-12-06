//! Quality Q-RENDER-1: GPU errors are counted instead of panicking, and a lost device
//! is reported. Its own binary: the test destroys its device, and the other GPU test
//! binaries share one context per process.

use floorlight_render::{GpuContext, GpuOptions};

#[test]
fn uncaptured_errors_are_counted_and_device_loss_is_reported() {
    let gpu =
        pollster::block_on(GpuContext::headless(GpuOptions::default())).expect("a GPU adapter");
    assert_eq!(gpu.health.errors(), 0);
    assert!(!gpu.health.is_lost());

    // MAP_READ together with MAP_WRITE is a validation error; wgpu's default handler panics
    let _bad = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("invalid on purpose"),
        size: 16,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::MAP_WRITE,
        mapped_at_creation: false,
    });
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    assert_eq!(gpu.health.errors(), 1);

    gpu.device.destroy();
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    assert!(gpu.health.is_lost());
}
