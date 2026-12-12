//! 10-minute soak: continuous orbit, a lamp toggle every 2 s, egui on (banner + HUD).
//! The live heap must not grow by more than 1 MiB (SPEC §8.3, P1.7.2).
//!
//! `#[ignore]`d; nightly runs it with `cargo test -p floorlight-app --test soak -- --ignored`.
//! `FLOORLIGHT_SOAK_SECS` shortens it for a local check.

use std::sync::Arc;
use std::time::{Duration, Instant};

use floorlight_app::bench::{first_lamp_centre, project};
use floorlight_core::{IN_PROC_CAPACITY, Waker, in_proc_pair};
use floorlight_house::{build_geometry, from_ron_str};
use floorlight_protocol::dash::{Dashboards, Metric, ServerDash, Tile};
use floorlight_protocol::{
    ClientMsg, Command, CommandOutcome, ConnectionState, EntityDiff, EntityRef, EntityState,
    SeriesHistory, ServerMsg, SourceId,
};
use floorlight_render::{
    BlockInstance, GpuContext, GpuOptions, OFFSCREEN_FORMAT, OrbitCamera, Palette, Renderer,
    object_instances,
};
use floorlight_ui::app::state::{AppState, house_bounds};
use floorlight_ui::dashboard::{DashboardPage, Page};
use floorlight_ui::{DebugHud, Gesture, I18n, connection_banner};
use glam::Vec2;

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) {}
}

const SIZE: (u32, u32) = (800, 600);
const MAX_GROWTH: u64 = 1 << 20;

#[test]
#[ignore = "10 minutes; run in nightly"]
fn soak_10min_heap_growth_below_1mb() {
    let _profiler = dhat::Profiler::builder().testing().build();
    let total = Duration::from_secs(
        std::env::var("FLOORLIGHT_SOAK_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(600),
    );
    let sample_every = (total / 20).max(Duration::from_secs(1));

    let house = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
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
    let (server, client) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), IN_PROC_CAPACITY);
    let lamp_ref = EntityRef::new(SourceId(0), "light.demo");
    let cpu_ref = EntityRef::new(SourceId(0), "sensor.zima_cpu");
    let ram_ref = EntityRef::new(SourceId(0), "sensor.zima_ram");
    let temp_ref = EntityRef::new(SourceId(0), "sensor.zima_temp");
    let dash_only = std::env::var("FLOORLIGHT_SOAK_DASHBOARD").as_deref() == Ok("1");
    server
        .send(ServerMsg::ConnectionState(ConnectionState::Connected))
        .unwrap();
    server
        .send(ServerMsg::Dashboards(Dashboards {
            servers: vec![ServerDash {
                id: "zima".into(),
                name: "ZimaBoard".into(),
                tiles: vec![
                    Tile::new(Metric::CpuPercent, vec![cpu_ref.clone()]),
                    Tile::new(Metric::RamPercent, vec![ram_ref.clone()]),
                    Tile::new(Metric::Temperature, vec![temp_ref.clone()]),
                ],
            }],
        }))
        .unwrap();
    server
        .send(ServerMsg::Snapshot {
            entities: vec![
                (
                    lamp_ref.clone(),
                    EntityState {
                        state: "off".into(),
                        attributes: vec![],
                        last_changed: 0.0,
                        last_updated: 0.0,
                    },
                ),
                (
                    cpu_ref.clone(),
                    EntityState {
                        state: "42".into(),
                        attributes: vec![],
                        last_changed: 0.0,
                        last_updated: 1_700_000_000.0,
                    },
                ),
                (
                    ram_ref.clone(),
                    EntityState {
                        state: "61".into(),
                        attributes: vec![],
                        last_changed: 0.0,
                        last_updated: 1_700_000_000.0,
                    },
                ),
                (
                    temp_ref.clone(),
                    EntityState {
                        state: "48.5".into(),
                        attributes: vec![],
                        last_changed: 0.0,
                        last_updated: 1_700_000_000.0,
                    },
                ),
            ],
        })
        .unwrap();
    let hist = [cpu_ref.clone(), ram_ref.clone(), temp_ref.clone()]
        .into_iter()
        .map(|id| SeriesHistory {
            id,
            end_minute: 28_333_333,
            buckets: (0..1_440)
                .map(|k| {
                    let v = 30.0 + (k % 40) as f32;
                    [v - 2.0, v, v + 2.0]
                })
                .collect(),
        })
        .collect();
    server.send(ServerMsg::History(hist)).unwrap();
    app.on_server_msgs(&client, 0);
    let mut dashboard = DashboardPage::new();
    if dash_only {
        dashboard.switch_page(Page::Dashboard);
    }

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
    let egui_ctx = egui::Context::default();
    let mut egui_renderer = egui_wgpu::Renderer::new(
        &gpu.device,
        OFFSCREEN_FORMAT,
        egui_wgpu::RendererOptions::default(),
    );
    let i18n = I18n::new("de");
    let mut chrome = floorlight_ui::chrome::Chrome::default();
    let hud = DebugHud {
        visible: true,
        backend: "",
        quality: "high",
        render_dpr: 1.0,
    };
    let mut stats = floorlight_core::FrameStats::new();
    let lamp = first_lamp_centre(&house).unwrap();
    let mut changes: Vec<(u32, BlockInstance)> = Vec::with_capacity(64);

    let start = Instant::now();
    let mut next_toggle = start;
    let mut next_sample = start + sample_every;
    let mut samples: Vec<u64> = Vec::with_capacity(32);
    let mut frames = 0u64;
    while start.elapsed() < total {
        let now_ms = start.elapsed().as_millis() as u64;
        // a fake core: confirm every command
        while let Some(msg) = server.try_recv() {
            if let ClientMsg::Command {
                id,
                cmd:
                    Command::CallService {
                        service, target, ..
                    },
            } = msg
            {
                let state = if &*service == "turn_on" { "on" } else { "off" };
                server
                    .send(ServerMsg::EntityDelta(vec![EntityDiff::Change {
                        id: target,
                        state: Some(state.into()),
                        set_attrs: vec![],
                        remove_attrs: vec![],
                        last_changed: Some(now_ms as f64),
                        last_updated: None,
                    }]))
                    .unwrap();
                server
                    .send(ServerMsg::CommandResult {
                        id,
                        outcome: CommandOutcome::Ok,
                    })
                    .unwrap();
            }
        }
        app.on_server_msgs(&client, now_ms);
        if Instant::now() >= next_toggle {
            next_toggle += Duration::from_secs(2);
            if dashboard.is_open() {
                let v = 35 + ((now_ms / 2_000) % 50);
                server
                    .send(ServerMsg::EntityDelta(vec![EntityDiff::Change {
                        id: cpu_ref.clone(),
                        state: Some(v.to_string().into()),
                        set_attrs: vec![],
                        remove_attrs: vec![],
                        last_changed: Some(1_700_000_000.0 + now_ms as f64 / 1000.0),
                        last_updated: Some(1_700_000_000.0 + now_ms as f64 / 1000.0),
                    }]))
                    .unwrap();
            } else {
                let px = project(app.camera.view_proj(viewport), lamp, viewport).unwrap();
                app.on_gesture(Gesture::Tap(px), viewport, &client, now_ms);
            }
        }
        if !dash_only && start.elapsed() >= total / 2 && !dashboard.is_open() {
            dashboard.switch_page(Page::Dashboard);
        }
        if !dashboard.is_open() {
            app.on_gesture(
                Gesture::Orbit(Vec2::new(3.0, 0.2)),
                viewport,
                &client,
                now_ms,
            );
        }
        changes.clear();
        let t0 = Instant::now();
        app.frame(now_ms, 16.0, &mut changes);
        renderer.update_instances(&gpu, &changes);
        let scene = renderer.render(&gpu, &app.camera.uniform(SIZE));

        // egui: banner + HUD (+ dashboard page in dashboard soak), tessellated and drawn
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(SIZE.0 as f32, SIZE.1 as f32),
            )),
            ..Default::default()
        };
        let full = egui_ctx.run_ui(raw, |ui| {
            connection_banner(ui, &i18n, app.replica.connection());
            chrome.begin(ui.available_rect_before_wrap());
            if dashboard.is_open() {
                dashboard.show_tab_bar(ui.ctx(), &i18n);
                dashboard.show_page(ui, &i18n, &app.replica, Some(1_700_000_000), false);
            }
            hud.show(
                ui.ctx(),
                &mut chrome,
                &i18n,
                &stats,
                Some(100 << 20),
                gpu.mem.total(),
            );
        });
        let prims = egui_ctx.tessellate(full.shapes, full.pixels_per_point);
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [SIZE.0, SIZE.1],
            pixels_per_point: full.pixels_per_point,
        };
        for (id, deltas) in &full.textures_delta.set {
            for d in deltas {
                egui_renderer.update_texture(&gpu.device, &gpu.queue, *id, d);
            }
        }
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let mut cmds =
            egui_renderer.update_buffers(&gpu.device, &gpu.queue, &mut enc, &prims, &screen);
        renderer.present(&mut enc, &view);
        {
            let mut pass = enc
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                })
                .forget_lifetime();
            egui_renderer.render(&mut pass, &prims, &screen);
        }
        for id in &full.textures_delta.free {
            egui_renderer.free_texture(id);
        }
        cmds.push(enc.finish());
        gpu.queue.submit(std::iter::once(scene).chain(cmds));
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        stats.record_ms(t0.elapsed().as_secs_f32() * 1000.0);
        frames += 1;

        if Instant::now() >= next_sample {
            next_sample += sample_every;
            samples.push(dhat::HeapStats::get().curr_bytes as u64);
        }
    }
    let first = samples[0];
    let last = *samples.last().unwrap();
    eprintln!(
        "{frames} frames in {:?}; live heap {first} → {last} bytes ({:+} bytes); samples {samples:?}",
        start.elapsed(),
        last as i64 - first as i64
    );
    assert!(
        last.saturating_sub(first) < MAX_GROWTH,
        "heap grew by {} bytes",
        last - first
    );
}
