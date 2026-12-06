//! Zero heap allocations per frame in a steady orbit (SPEC §8.3, CLAUDE.md, P1.7.2).
//!
//! The frames carry entity work too (phase 1 review M6): every frame a bound light
//! changes, and every 60 frames a door contact flips, which runs the swing animation. The
//! orbit turns walls in and out of the cutaway (P2.3.1). Every lamp is on, so the lamp
//! glows (P5.1.1) are staged and drawn in every frame.
//!
//! Three scopes are measured over 300 frames after 60 warm-up frames:
//! - **ours**: input → `AppState` (camera, replica tick, instance changes, door swing) →
//!   camera uniform. This must be exactly zero.
//! - **frame**: ours plus the queue writes of the uploads (`queue.write_buffer` /
//!   `write_texture` allocate a staging chunk inside wgpu) and recording and submitting the
//!   wgpu frame. wgpu's own allocations are measured and printed (ADR 0036); the soak test
//!   bounds them. Staging the uploads into the CPU mirrors is floorlight code and counts as
//!   "ours".
//! - **overlays** (P4.1.1): `OverlaySet::update` with one overlay per object of the bench
//!   house (selection, projection, fade and collision layout). This must be exactly zero.
//! - **blur** (review M5): `Renderer::blur_backdrop` under the 3D view's glass after every
//!   scene frame (quality High). It records four wgpu passes; their allocations are
//!   wgpu's (one blit pass costs the same kind), printed, and must not grow.
//! - **UI-only** (review M5): after every scene frame one frame from the scene cache, as
//!   `ui-anim` draws it: `blur_backdrop` (skipped: nothing changed) and `present`, no
//!   `render`. The skip must not allocate, the scene is not rendered again, and wgpu's
//!   count per frame must not grow.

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
use floorlight_ui::overlay::{
    Importance, MarkerDensity, OVERLAY_MAX_DIST_M, OverlayCtx, OverlaySet, OverlayView,
    OverlayWidget,
};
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
    // phase 7 per-frame paths (review M10): a spinning fan, a moving blind and a radar
    let template = house.floors[0].objects[0].clone();
    for (id, kind, entity) in [
        (
            "bench_fan",
            floorlight_house::ObjectKind::Preset("fan".into()),
            "fan.bench",
        ),
        (
            "bench_blind",
            floorlight_house::ObjectKind::Preset("blind".into()),
            "cover.bench",
        ),
    ] {
        let mut o = template.clone();
        o.id = id.into();
        o.kind = kind;
        o.entity = Some(floorlight_house::Entity(entity.into()));
        house.floors[0].objects.push(o);
    }
    let mut radar = template.clone();
    radar.id = "bench_radar".into();
    radar.kind = floorlight_house::ObjectKind::Sensor(floorlight_house::SensorKind::Presence);
    radar.entity = None;
    radar.targets = vec![(
        floorlight_house::Entity("sensor.bench_t1_x".into()),
        floorlight_house::Entity("sensor.bench_t1_y".into()),
    )];
    house.floors[0].objects.push(radar);
    let geo = build_geometry(&house).unwrap();
    let gpu = pollster::block_on(GpuContext::headless(GpuOptions::default())).unwrap();
    let mut renderer = Renderer::new(
        &gpu,
        OFFSCREEN_FORMAT,
        SIZE,
        // Neon's edge glow (P10.4.3) is part of every frame (forced on below)
        Palette {
            edge_glow: 0.8,
            ..Palette::blueprint_dark_placeholder()
        },
    );
    // the glow is drawn at Ultra only (ADR 0056 addendum 2): force it on at High
    renderer.set_quality(
        &gpu,
        floorlight_render::QualitySettings {
            edge_glow: true,
            ..floorlight_render::QualitySettings::of(floorlight_render::Quality::High)
        },
    );
    let objects = object_instances(&house, renderer.palette());
    renderer.set_house(&gpu, &geo, &objects);
    // the heatmap is on (P4.1.4): the frames must stay allocation-free with it
    let mut heat = floorlight_render::heat::HeatField::for_house(&house);
    for (fi, f) in house.floors.iter().enumerate() {
        for (i, r) in f.rooms.iter().enumerate() {
            heat.set_room(fi, r, &f.nodes, Some(16.0 + i as f32), (16.0, 28.0));
        }
    }
    renderer.set_heat_field(&gpu, Some(&mut heat));
    // a fixed afternoon sun; the shadow map re-renders every 60 frames (P5.2.2, review M2)
    let sun = floorlight_protocol::SunState {
        azimuth_deg: 200.0,
        elevation_deg: 35.0,
        day: true,
    };
    renderer.set_sun(
        &gpu,
        Some(floorlight_render::sun_direction(&sun, house.north_deg)),
        true,
    );
    let mut shadow_frames = 0u32;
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
            // every lamp is on (P5.1.1: their glows are staged with them); bench_0 toggles
            entities: (0..40)
                .map(|i| entity(&format!("light.bench_{i}"), "on"))
                .chain([
                    entity("binary_sensor.bench_door", "off"),
                    entity("fan.bench", "on"),
                    entity("cover.bench", "closed"),
                    entity("sensor.bench_t1_x", "100"),
                    entity("sensor.bench_t1_y", "1500"),
                ])
                .collect(),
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
    let mut overlays = OverlaySet::with_widgets(&house, bench_overlays(&house));
    assert!(overlays.len() > 8, "the bench house has objects");
    let mut presence = floorlight_ui::presence::Presence::from_house(&house);
    app.bind_presence(&presence);
    let mut spins = 0u32;
    let mut markers = 0usize;
    let mut overlay_allocs = 0u64;
    let mut overlay_shown = 0usize;
    // the 3D view's glass, as the bench lays it out (preview 5)
    let glass = floorlight_app::bench::chrome_glass(SIZE);
    let mut blur_runs = 0u32;
    let mut blur_allocs = 0u64;
    let mut ui_only_frames = 0u32;
    let mut ui_only_skip_allocs = 0u64;
    let mut ui_only_total = 0u64;
    let mut present_allocs = 0u64;
    // wgpu's share per blur run and per UI-only frame: (min, max) over the measured frames
    let mut blur_range = (u64::MAX, 0u64);
    let mut ui_range = (u64::MAX, 0u64);
    let start = Instant::now();

    // the kiosk's idle machine runs on every input (phase 6 review I7): part of "ours"
    let mut idle = floorlight_ui::kiosk::IdleMachine::new(
        floorlight_ui::app::settings::KioskSettings::default(),
        0,
        12 * 3_600_000,
    );
    let mut idle_fx = Vec::with_capacity(4);
    let mut ours = 0u64;
    let mut frame_total = 0u64;
    let mut swings = 0;
    for i in 0..360u64 {
        let measure = i >= 60;
        // the server side (message construction) is not floorlight's frame path
        let lamp = if i % 2 == 0 { "on" } else { "off" };
        server.send(change("light.bench_0", lamp)).unwrap();
        if i % 60 == 15 {
            let blind = if (i / 60) % 2 == 0 { "open" } else { "closed" };
            server.send(change("cover.bench", blind)).unwrap();
        }
        if i % 3 == 0 {
            let y = if i % 2 == 0 { "1500" } else { "1600" };
            server.send(change("sensor.bench_t1_y", y)).unwrap();
        }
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
        // `Shell::wake` and `Shell::redraw` sync the dashboard page every time (review I2)
        app.dashboards_shown(false, 0);
        app.on_gesture(
            Gesture::Orbit(Vec2::new(4.0, 0.5)),
            viewport,
            &client,
            now_ms,
        );
        idle.on_input(now_ms, 12 * 3_600_000 + now_ms, &mut idle_fx);
        idle.tick(now_ms, 12 * 3_600_000 + now_ms, &mut idle_fx);
        idle_fx.clear();
        changes.clear();
        let needs = app.frame(now_ms, 16.0, &mut changes);
        swings += u32::from(needs.keep_animating && changes.len() > 1);
        spins += u32::from(needs.spinning);
        markers += presence.markers(&app.replica).len();
        slot_changes.clear();
        cutaway_frames += u32::from(app.views(now_ms, &mut slot_changes));
        // floorlight's half of the uploads: copy into the CPU mirrors (review M14)
        renderer.stage_instances(&changes);
        renderer.stage_slot_states(&slot_changes);
        let camera = app.camera.uniform(SIZE);
        let b1 = blocks();
        // --- overlays
        let o0 = blocks();
        overlay_shown += overlays
            .update(
                &app.camera,
                viewport,
                OverlayView {
                    replica: &app.replica,
                    density: MarkerDensity::All,
                    active_floor: app.active_floor(),
                    exploded: app.exploded(),
                    // the framing camera sees the whole bench house from farther than
                    // the default 30 m: measure with every overlay in range
                    max_dist: OVERLAY_MAX_DIST_M.max(3.0 * app.camera.pose().distance),
                    label_dist: 12.0,
                },
            )
            .len();
        let o1 = blocks();
        // --- wgpu: the queue writes themselves
        if i % 60 == 0 {
            renderer.invalidate_shadow();
        }
        renderer.flush_uploads(&gpu);
        let cmd = renderer.render(&gpu, &camera);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let l0 = blocks();
        let blurred = renderer.blur_backdrop(&mut enc, &glass);
        let l1 = blocks();
        renderer.present(&mut enc, &view);
        shadow_frames += u32::from(measure && renderer.last_frame_rendered_shadow());
        gpu.queue.submit([cmd, enc.finish()]);
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let b2 = blocks();
        // --- a UI-only frame from the scene cache (the `ui-anim` path)
        let renders = renderer.scene_renders();
        let u0 = blocks();
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let s0 = blocks();
        let skipped = !renderer.blur_backdrop(&mut enc, &glass);
        let s1 = blocks();
        renderer.present(&mut enc, &view);
        let s2 = blocks();
        gpu.queue.submit([enc.finish()]);
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let u1 = blocks();
        assert!(skipped, "an unchanged scene is not blurred again");
        assert_eq!(
            renderer.scene_renders(),
            renders,
            "UI-only: no scene render"
        );
        if measure {
            ours += b1 - b0;
            frame_total += b2 - b0 - (o1 - o0);
            overlay_allocs += o1 - o0;
            blur_runs += u32::from(blurred);
            blur_allocs += l1 - l0;
            ui_only_frames += 1;
            ui_only_skip_allocs += s1 - s0;
            present_allocs += s2 - s1;
            ui_only_total += u1 - u0;
            blur_range = (blur_range.0.min(l1 - l0), blur_range.1.max(l1 - l0));
            ui_range = (ui_range.0.min(u1 - u0), ui_range.1.max(u1 - u0));
        }
    }
    eprintln!(
        "300 frames: {ours} allocations in floorlight code, {frame_total} including wgpu ({:.1} per frame)",
        frame_total as f64 / 300.0
    );
    eprintln!(
        "blur: {blur_runs} runs, {blur_allocs} allocations; UI-only: {ui_only_frames} frames, \
         {ui_only_skip_allocs} in the skipped blur, {ui_only_total} including wgpu ({:.1} per frame); \
         one blit pass: {present_allocs}",
        ui_only_total as f64 / f64::from(ui_only_frames.max(1))
    );
    assert_eq!(
        blur_runs, 300,
        "the backdrop was blurred after every scene frame"
    );
    // the blur records four wgpu passes and nothing of its own: the count is wgpu's pass
    // recording (ADR 0036: measured, must not grow). Equal on every run on Metal; a
    // driver's occasional pool growth may add a few, so the bound is 2x the smallest.
    assert!(
        blur_range.1 <= 2 * blur_range.0.max(1),
        "blur allocations grow: {blur_range:?}"
    );
    assert!(
        ui_range.1 <= 2 * ui_range.0.max(1),
        "UI-only allocations grow: {ui_range:?}"
    );
    assert_eq!(ui_only_frames, 300);
    assert_eq!(
        ui_only_skip_allocs, 0,
        "a UI-only frame's blur check must not allocate"
    );
    assert!(renderer.edge_glow_drawn(), "the frames drew the edge glow");
    assert!(swings > 0, "the door swing ran");
    assert!(spins > 200, "the fan spun: {spins}");
    assert!(markers > 0, "radar markers were computed");
    assert!(
        shadow_frames >= 5,
        "shadow frames measured: {shadow_frames}"
    );
    let lit = renderer
        .glow_instances()
        .iter()
        .filter(|g| g.color[3] > 0.0)
        .count();
    assert!(lit >= 39, "the lamp glows were staged: {lit} lit");
    assert!(cutaway_frames > 0, "the cutaway animated while orbiting");
    assert_eq!(
        ours, 0,
        "floorlight's render path, core and replica must not allocate"
    );
    assert!(overlay_shown > 0, "overlays were placed during the orbit");
    assert_eq!(
        overlay_allocs, 0,
        "the overlay layout must not allocate in a steady orbit"
    );
}

/// A 100 × 40 px overlay above every object of the house.
struct ObjectMarker {
    anchor: glam::Vec3,
    floor: usize,
    priority: u8,
}

impl OverlayWidget for ObjectMarker {
    fn anchor(&self) -> glam::Vec3 {
        self.anchor
    }
    fn priority(&self) -> u8 {
        self.priority
    }
    fn importance(&self, _: &floorlight_core::Replica) -> Importance {
        Importance::Normal
    }
    fn size_hint(&self) -> egui::Vec2 {
        egui::vec2(100.0, 40.0)
    }
    fn ui(&self, _: &mut egui::Ui, _: &mut OverlayCtx<'_>) {}
    fn floor(&self) -> usize {
        self.floor
    }
    fn entities(&self) -> &[EntityRef] {
        &[]
    }
}

fn bench_overlays(house: &floorlight_house::House) -> Vec<Box<dyn OverlayWidget>> {
    let mut v: Vec<Box<dyn OverlayWidget>> = Vec::new();
    for (fi, f) in house.floors.iter().enumerate() {
        for (i, o) in f.objects.iter().enumerate() {
            v.push(Box::new(ObjectMarker {
                anchor: glam::Vec3::new(o.pos.0, o.pos.1, f.elevation + o.pos.2 + o.size.2),
                floor: fi,
                priority: (i % 5) as u8,
            }));
        }
    }
    v
}
