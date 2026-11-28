//! Zero heap allocations per frame in a steady orbit (SPEC §8.3, CLAUDE.md, P1.7.2).
//!
//! Two scopes are measured over 300 frames after 60 warm-up frames:
//! - **ours**: input → `AppState` (camera, replica tick, instance changes) → camera
//!   uniform → instance upload. This must be exactly zero.
//! - **frame**: ours plus recording and submitting the wgpu frame. wgpu's own encoder and
//!   pass bookkeeping is measured and printed; see the assertion below.

use std::time::Instant;

use floorlight_app::state::{AppState, house_bounds};
use floorlight_core::{ClientEnd, IN_PROC_CAPACITY, Waker, in_proc_pair};
use floorlight_house::{build_geometry, from_ron_str};
use floorlight_render::{
    BlockInstance, GpuContext, GpuOptions, OFFSCREEN_FORMAT, OrbitCamera, Palette, Renderer,
    object_instances,
};
use floorlight_ui::Gesture;
use glam::Vec2;

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

const SIZE: (u32, u32) = (800, 600);

fn blocks() -> u64 {
    dhat::HeapStats::get().total_blocks
}

#[test]
fn steady_orbit_render_path_zero_alloc() {
    let _profiler = dhat::Profiler::builder().testing().build();

    let house = from_ron_str(include_str!("../../../examples/houses/bench.ron")).unwrap();
    let geo = build_geometry(&house).unwrap();
    let gpu = pollster::block_on(GpuContext::headless(GpuOptions::default())).unwrap();
    let mut renderer = Renderer::new(
        &gpu,
        OFFSCREEN_FORMAT,
        SIZE,
        Palette::blueprint_dark_placeholder(),
    );
    let objects = object_instances(&house, renderer.palette());
    renderer.set_house(&gpu, &geo, &objects);
    let mut app = AppState::new(OrbitCamera::framing(house_bounds(&house).unwrap()));
    app.set_scene(&house, &objects);
    let (_server, client): (_, ClientEnd) = in_proc_pair(
        std::sync::Arc::new(NoWake),
        std::sync::Arc::new(NoWake),
        IN_PROC_CAPACITY,
    );
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: SIZE.0,
            height: SIZE.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: OFFSCREEN_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let viewport = Vec2::new(SIZE.0 as f32, SIZE.1 as f32);
    let mut changes: Vec<(u32, BlockInstance)> = Vec::with_capacity(64);
    let start = Instant::now();

    let mut ours = 0u64;
    let mut frame_total = 0u64;
    for i in 0..360u64 {
        let measure = i >= 60;
        let b0 = blocks();
        // --- ours
        let now_ms = start.elapsed().as_millis() as u64;
        app.on_server_msgs(&client, now_ms);
        app.on_gesture(
            Gesture::Orbit(Vec2::new(4.0, 0.5)),
            viewport,
            &client,
            now_ms,
        );
        changes.clear();
        app.frame(now_ms, 16.0, &mut changes);
        renderer.update_instances(&gpu, &changes);
        let camera = app.camera.uniform(SIZE);
        let b1 = blocks();
        // --- wgpu
        let cmd = renderer.render(&gpu, &view, &camera);
        gpu.queue.submit([cmd]);
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let b2 = blocks();
        if measure {
            ours += b1 - b0;
            frame_total += b2 - b0;
        }
    }
    eprintln!(
        "300 frames: {ours} allocations in floorlight code, {frame_total} including wgpu ({:.1} per frame)",
        frame_total as f64 / 300.0
    );
    assert_eq!(
        ours, 0,
        "floorlight's render path, core and replica must not allocate"
    );
}
