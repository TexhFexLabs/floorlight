//! Zero heap allocations per frame in a steady orbit (SPEC §8.3, CLAUDE.md, P1.7.2).
//!
//! The frames carry entity work too (phase 1 review M6): every frame a bound light
//! changes, and every 60 frames a door contact flips, which runs the swing animation. The
//! orbit turns walls in and out of the cutaway (P2.3.1).
//!
//! Two scopes are measured over 300 frames after 60 warm-up frames:
//! - **ours**: input → `AppState` (camera, replica tick, instance changes, door swing) →
//!   camera uniform. This must be exactly zero.
//! - **frame**: ours plus the queue writes of the uploads (`queue.write_buffer` /
//!   `write_texture` allocate a staging chunk inside wgpu) and recording and submitting the
//!   wgpu frame. wgpu's own allocations are measured and printed (ADR 0036); the soak test
//!   bounds them. Staging the uploads into the CPU mirrors is floorlight code and counts as
//!   "ours".

use std::time::Instant;

use floorlight_core::{ClientEnd, IN_PROC_CAPACITY, Waker, in_proc_pair};
use floorlight_house::{build_geometry, from_ron_str};
use floorlight_protocol::{
    ConnectionState, EntityDiff, EntityRef, EntityState, ServerMsg, SourceId,
};
use floorlight_render::{
    BlockInstance, GpuContext, GpuOptions, OFFSCREEN_FORMAT, OrbitCamera, Palette, Renderer,
    object_instances,
};
use floorlight_ui::Gesture;
use floorlight_ui::app::state::{AppState, house_bounds};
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

    let mut house = from_ron_str(include_str!("../../../examples/houses/bench.ron")).unwrap();
    let door = house.floors[0]
        .walls
        .iter_mut()
        .flat_map(|w| w.openings.iter_mut())
        .find(|o| o.kind == floorlight_house::OpeningKind::Door)
        .expect("the bench house has a door");
    door.contact = Some(floorlight_house::Entity("binary_sensor.bench_door".into()));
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
    app.set_walls(floorlight_render::views::wall_infos(
        &house,
        renderer.slot_layout(),
    ));
    app.set_floors(&house);
    let (server, client): (_, ClientEnd) = in_proc_pair(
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
    let mut slot_changes = Vec::with_capacity(256);
    let mut cutaway_frames = 0;
    let entity = |id: &str, state: &str| {
        (
            EntityRef::new(SourceId(0), id),
            EntityState {
                state: state.into(),
                attributes: vec![],
                last_changed: 0.0,
                last_updated: 0.0,
            },
        )
    };
    server
        .send(ServerMsg::ConnectionState(ConnectionState::Connected))
        .unwrap();
    server
        .send(ServerMsg::Snapshot {
            entities: vec![
                entity("light.bench_0", "off"),
                entity("binary_sensor.bench_door", "off"),
            ],
        })
        .unwrap();
    let change = |id: &str, state: &'static str| {
        ServerMsg::EntityDelta(vec![EntityDiff::Change {
            id: EntityRef::new(SourceId(0), id),
            state: Some(state.into()),
            set_attrs: vec![],
            remove_attrs: vec![],
            last_changed: None,
            last_updated: None,
        }])
    };
    let start = Instant::now();

    let mut ours = 0u64;
    let mut frame_total = 0u64;
    let mut swings = 0;
    for i in 0..360u64 {
        let measure = i >= 60;
        // the server side (message construction) is not floorlight's frame path
        let lamp = if i % 2 == 0 { "on" } else { "off" };
        server.send(change("light.bench_0", lamp)).unwrap();
        if i % 60 == 30 {
            let door = if (i / 60) % 2 == 0 { "on" } else { "off" };
            server
                .send(change("binary_sensor.bench_door", door))
                .unwrap();
        }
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
        let needs = app.frame(now_ms, 16.0, &mut changes);
        swings += u32::from(needs.keep_animating && changes.len() > 1);
        slot_changes.clear();
        cutaway_frames += u32::from(app.views(now_ms, &mut slot_changes));
        // floorlight's half of the uploads: copy into the CPU mirrors (review M14)
        renderer.stage_instances(&changes);
        renderer.stage_slot_states(&slot_changes);
        let camera = app.camera.uniform(SIZE);
        let b1 = blocks();
        // --- wgpu: the queue writes themselves
        renderer.flush_uploads(&gpu);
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
    assert!(swings > 0, "the door swing ran");
    assert!(cutaway_frames > 0, "the cutaway animated while orbiting");
    assert_eq!(
        ours, 0,
        "floorlight's render path, core and replica must not allocate"
    );
}
