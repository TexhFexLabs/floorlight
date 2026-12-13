//! `--bench <scenario>`: scripted, headless runs that write a [`BenchReport`].
//!
//! Benchmarks render offscreen at a fixed size, so they run the same way in CI (lavapipe),
//! on the ZimaBoard and on the Mac, without a display. A "present" here is the moment the
//! GPU has finished the frame (`submit` + `poll(wait)`); there is no vsync, so frame
//! times are what the CPU and GPU need, not the display rate.
//!
//! - `startup`: exit after the first frame.
//! - `idle`: no input for [`IDLE_SECS`] while the mock HA sends noise on unbound
//!   entities; reports frames drawn (must be 0) and CPU use.
//! - `idle-live`: `idle` with the house's overlays and one live sensor on a visible
//!   climate badge (P4.1.2); reports frames per second (≤ 1) and CPU use.
//! - `orbit`: [`ORBIT_SECS`] of continuous orbit at 1 px/ms.
//! - `orbit-lit`: `orbit` with every lamp on (the runner's mock turns the lights on), so
//!   every lamp glow is drawn (P5.1.1).
//! - `toggle`: [`TAPS`] taps on the first lamp, [`TAP_INTERVAL_MS`] apart.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use floorlight_core::{BenchReport, ClientEnd, FrameStats, LatencyProbe, Waker};
use floorlight_house::{House, HouseGeometry};
use floorlight_protocol::ConnectionState;
use floorlight_render::{
    GpuContext, GpuOptions, OFFSCREEN_FORMAT, Palette, Renderer, object_instances,
};
use floorlight_ui::Gesture;
use floorlight_ui::overlay::{OVERLAY_MAX_DIST_M, OverlaySet, OverlayView};
use glam::Vec2;

use crate::args::BenchScenario;
use crate::mem::{cpu_time_ms, rss_bytes};
use floorlight_ui::app::AppState;

pub const IDLE_SECS: u64 = 60;
/// `idle-live` looks at the first overlay from this far away.
pub const IDLE_LIVE_DISTANCE_M: f32 = 8.0;
pub const ORBIT_SECS: u64 = 10;
pub const TAPS: u32 = 100;
pub const TAP_INTERVAL_MS: u64 = 300;
/// How long a benchmark waits for the first Home Assistant snapshot.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// The client-side waker of a benchmark: a condition variable instead of winit.
#[derive(Default)]
pub struct BenchWaker {
    woken: Mutex<bool>,
    cv: Condvar,
}

impl BenchWaker {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Sleeps until woken or until `timeout` passed.
    pub fn wait(&self, timeout: Duration) {
        let guard = self.woken.lock().unwrap_or_else(|e| e.into_inner());
        let (mut guard, _) = self
            .cv
            .wait_timeout_while(guard, timeout, |w| !*w)
            .unwrap_or_else(|e| e.into_inner());
        *guard = false;
    }
}

impl Waker for BenchWaker {
    fn wake(&self) {
        *self.woken.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.cv.notify_one();
    }
}

/// The fixed sun of the orbit scenarios (azimuth°, elevation°, P5.2.2).
pub const ORBIT_SUN: (f32, f32) = (200.0, 35.0);
/// The orbit scenarios re-render the shadow map every this many frames.
pub const SHADOW_EVERY: u64 = 60;

/// Scenario durations; tests shorten them.
#[derive(Clone, Copy, Debug)]
pub struct BenchTiming {
    /// The quality preset (P5.3.2); Auto is resolved for the adapter.
    pub quality: floorlight_render::Quality,
    pub idle: Duration,
    pub orbit: Duration,
    pub taps: u32,
    pub tap_interval: Duration,
}

impl Default for BenchTiming {
    fn default() -> Self {
        Self {
            quality: floorlight_render::Quality::Auto,
            idle: Duration::from_secs(IDLE_SECS),
            orbit: Duration::from_secs(ORBIT_SECS),
            taps: TAPS,
            tap_interval: Duration::from_millis(TAP_INTERVAL_MS),
        }
    }
}

pub use floorlight_ui::app::state::{first_lamp_centre, project};

struct Offscreen {
    gpu: GpuContext,
    renderer: Renderer,
    view: wgpu::TextureView,
    size: (u32, u32),
    changes: Vec<(u32, floorlight_render::BlockInstance)>,
    slot_changes: Vec<(u32, floorlight_render::slots::SlotState)>,
    /// The orbit scenarios fix the sun; the others follow the core's (P5.2.2).
    fixed_sun: bool,
    north_deg: f32,
    /// The 3D view's glass (bottom bar, tool column, callouts): the blur runs under it
    /// on every scene frame, as in the app (preview 5).
    glass: floorlight_render::BlurRegions,
}

/// The glass of the 3D view at `size` (window px), laid out like the desktop shell: the
/// floating bar at the bottom, the tool column on the right and five callouts.
pub fn chrome_glass(size: (u32, u32)) -> floorlight_render::BlurRegions {
    let (w, h) = (size.0 as f32, size.1 as f32);
    let mut g = floorlight_render::BlurRegions::default();
    // floating bar (floor, heatmap, walls), centred, 20 px above the bottom
    g.push([w / 2.0 - 410.0, h - 66.0, w / 2.0 + 410.0, h - 20.0]);
    // tool column: six 36 px buttons with 8 px gaps
    g.push([w - 56.0, 120.0, w - 20.0, 120.0 + 6.0 * 44.0]);
    // five callouts across the stage
    for (fx, fy) in [
        (0.30, 0.30),
        (0.55, 0.22),
        (0.70, 0.45),
        (0.40, 0.55),
        (0.60, 0.70),
    ] {
        let (x, y) = (w * fx, h * fy);
        g.push([x, y, x + 190.0, y + 34.0]);
    }
    g
}

impl Offscreen {
    /// Draws one frame and waits for the GPU. Returns the frame time in ms.
    fn draw(&mut self, state: &mut AppState, now_ms: u64, dt_ms: f32) -> (f32, bool) {
        let t0 = Instant::now();
        self.changes.clear();
        let needs = state.frame(now_ms, dt_ms, &mut self.changes);
        // as the shell does (P5.2.2)
        if let Some(sun) = state.take_sun()
            && !self.fixed_sun
        {
            let dir = sun.map(|s| floorlight_render::sun_direction(&s, self.north_deg));
            self.renderer
                .set_sun(&self.gpu, dir, sun.is_some_and(|s| s.day));
        }
        if needs.leaves_moved {
            self.renderer.invalidate_shadow();
        }
        self.slot_changes.clear();
        let walls = state.views(now_ms, &mut self.slot_changes);
        self.renderer.update_instances(&self.gpu, &self.changes);
        self.renderer.set_slot_states(&self.gpu, &self.slot_changes);
        let camera = state.camera.uniform(self.size);
        let cmd = self.renderer.render(&self.gpu, &camera);
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        self.renderer.blur_backdrop(&mut enc, &self.glass);
        self.renderer.present(&mut enc, &self.view);
        self.gpu.queue.submit([cmd, enc.finish()]);
        let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        (
            t0.elapsed().as_secs_f32() * 1000.0,
            needs.keep_animating || walls,
        )
    }
}

/// Runs one scenario and returns its report (`venue` is left empty for the runner).
#[allow(clippy::too_many_arguments)]
pub fn run_bench(
    scenario: BenchScenario,
    size: (u32, u32),
    house: &House,
    geometry: &HouseGeometry,
    state: &mut AppState,
    client: &ClientEnd,
    waker: &BenchWaker,
    start: Instant,
    timing: BenchTiming,
) -> Result<BenchReport, String> {
    let now_ms = || u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    let now_us = || u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);

    // ADR 0045: Ultra's budget is for a 1440 × 900 logical window on a 2× (Retina) screen
    let size = if scenario == BenchScenario::OrbitUltra {
        ULTRA_SIZE
    } else {
        size
    };
    let gpu = pollster_block_on(GpuContext::headless(GpuOptions::default()))
        .map_err(|e| e.to_string())?;
    let backend = format!("{:?} {}", gpu.info.backend, gpu.info.name);
    let low_power_igpu = floorlight_render::low_power_igpu(&gpu.info.name);
    let mut renderer = Renderer::new(
        &gpu,
        OFFSCREEN_FORMAT,
        size,
        Palette::blueprint_dark_placeholder(),
    );
    let level = match timing.quality {
        _ if scenario == BenchScenario::OrbitUltra => floorlight_render::Quality::Ultra,
        floorlight_render::Quality::Auto => {
            floorlight_render::auto_level(gpu.info.backend, &gpu.info.name, false)
        }
        q => q,
    };
    // as the app: Auto tunes its level to the adapter (ADR 0049)
    let mut settings = if timing.quality == floorlight_render::Quality::Auto
        && scenario != BenchScenario::OrbitUltra
    {
        floorlight_render::QualitySettings::auto(level, &gpu.info.name)
    } else {
        floorlight_render::QualitySettings::of(level)
    };
    if scenario == BenchScenario::OrbitUltra {
        settings = settings.for_display(2.0);
    }
    // a bench-only experiment knob to split the cost of a level (preview 5 performance):
    // `shadow1024`, `noblur`, `nomsaa`, and for `ui-anim` `noblit`, `noegui`, `nopanel`
    // (P8.14.2), `edgeglow` (Neon's edge glow at 0.5 at any level, P10.4.3), `halo` (a
    // glowing theme at 0.5 at the level as it is: the edge halo and the neon bodies, ADR
    // 0077), `nohalo` (no edge halo), comma-separated
    let tweak = std::env::var("FLOORLIGHT_BENCH_TWEAK").unwrap_or_default();
    let tweaked = |k: &str| tweak.split(',').any(|t| t.trim() == k);
    if !tweak.is_empty() {
        let t = &tweak;
        for k in t.split(',') {
            match k.trim() {
                "shadow1024" => settings.shadow = 1024,
                "noblur" => settings.backdrop_blur = false,
                "nomsaa" => settings.msaa = 1,
                // the glow is an Ultra feature (ADR 0056 addendum 2); measure it anywhere
                "edgeglow" => settings.edge_glow = true,
                // the halo is on at every level (ADR 0077); measure the level without it
                "nohalo" => settings.edge_halo = false,
                _ => {}
            }
        }
        tracing::info!(tweak = %t, ?settings, "bench tweak");
    }
    renderer.set_quality(&gpu, settings);
    if tweaked("edgeglow") || tweaked("halo") {
        let palette = Palette {
            edge_glow: 0.5,
            ..*renderer.palette()
        };
        renderer.set_palette(&gpu, palette);
    }
    let objects = object_instances(house, renderer.palette());
    renderer.set_house(&gpu, geometry, &objects);
    state.set_scene(house, &objects);
    state.set_walls(floorlight_render::views::wall_infos(
        house,
        renderer.slot_layout(),
    ));
    state.set_floors(house);
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bench target"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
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
    let mut off = Offscreen {
        gpu,
        renderer,
        view,
        size,
        changes: Vec::with_capacity(64),
        slot_changes: Vec::with_capacity(256),
        fixed_sun: false,
        north_deg: house.north_deg,
        glass: chrome_glass(size),
    };
    let viewport = Vec2::new(size.0 as f32, size.1 as f32);

    let mut frames = FrameStats::new();
    let mut probe = LatencyProbe::new();
    let mut frame_count: u64 = 0;
    let (ms, _) = off.draw(state, now_ms(), 16.0);
    frames.record_ms(ms);
    frame_count += 1;
    let startup_ms = Some(start.elapsed().as_secs_f32() * 1000.0);

    let mut report = BenchReport {
        scenario: scenario_name(scenario).into(),
        backend,
        resolution: size,
        startup_ms,
        quality: Some(level.as_str().into()),
        // the ADR 0049 class picks the ui-anim limit (ADR 0050)
        low_power_igpu: Some(low_power_igpu),
        ..BenchReport::default()
    };

    if scenario != BenchScenario::Startup {
        // wait for the first snapshot, drawing whatever becomes visible
        let deadline = Instant::now() + CONNECT_TIMEOUT;
        while state.replica.connection() != ConnectionState::Connected {
            if Instant::now() > deadline {
                return Err("no Home Assistant connection within 10 s".into());
            }
            waker.wait(Duration::from_millis(100));
            if state.on_server_msgs(client, now_ms()) {
                off.draw(state, now_ms(), 16.0);
            }
        }
        // settle: the snapshot and anything right after it
        let settle = Instant::now() + Duration::from_millis(500);
        while Instant::now() < settle {
            waker.wait(Duration::from_millis(50));
            if state.on_server_msgs(client, now_ms()) {
                off.draw(state, now_ms(), 16.0);
            }
        }
    }

    match scenario {
        BenchScenario::Startup => {}
        BenchScenario::Idle => {
            let cpu0 = cpu_time_ms();
            let t0 = Instant::now();
            let mut idle_frames = 0;
            while t0.elapsed() < timing.idle {
                waker.wait(timing.idle.saturating_sub(t0.elapsed()));
                if state.on_server_msgs(client, now_ms()) {
                    let (ms, _) = off.draw(state, now_ms(), 16.0);
                    frames.record_ms(ms);
                    idle_frames += 1;
                }
            }
            let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
            report.idle_frames = Some(idle_frames);
            report.cpu_percent = cpu0
                .zip(cpu_time_ms())
                .map(|(a, b)| ((b.saturating_sub(a)) as f64 / wall_ms * 100.0) as f32);
            frame_count += idle_frames;
        }
        BenchScenario::IdleLive => {
            let mut overlays = OverlaySet::from_house(house, &state.registry);
            state.bind_overlays(&overlays);
            // look at the first overlay from close by, so it is on screen and in range
            if let Some((_, w)) = overlays.iter().find(|(_, w)| !w.entities().is_empty()) {
                let pose = state.camera.pose();
                state.camera.set_pose(floorlight_render::CameraPose {
                    target: w.anchor(),
                    distance: IDLE_LIVE_DISTANCE_M,
                    ..pose
                });
                // a room tag stands in the back corner as seen from there (B6)
                let at = w.anchor_at(state.camera.eye());
                state.camera.set_pose(floorlight_render::CameraPose {
                    target: at,
                    ..state.camera.pose()
                });
            }
            let prefs = floorlight_ui::app::DevicePrefs::default();
            let mut layout = |state: &mut AppState| {
                overlays.update(
                    &state.camera,
                    viewport,
                    OverlayView {
                        replica: &state.replica,
                        density: prefs.marker_density,
                        active_floor: state.active_floor(),
                        exploded: state.exploded(),
                        max_dist: OVERLAY_MAX_DIST_M,
                        label_dist: prefs.room_label_dist_m,
                    },
                );
                state.overlays_shown(&overlays);
            };
            off.draw(state, now_ms(), 16.0);
            layout(state);
            let cpu0 = cpu_time_ms();
            let t0 = Instant::now();
            let mut idle_frames = 0;
            while t0.elapsed() < timing.idle {
                let mut wait = timing.idle.saturating_sub(t0.elapsed());
                if let Some(due) = state.next_wake_ms() {
                    wait = wait.min(Duration::from_millis(due.saturating_sub(now_ms())));
                }
                waker.wait(wait);
                let mut draw = state.on_server_msgs(client, now_ms());
                draw |= state.policy.take_due(now_ms());
                if draw {
                    let (ms, _) = off.draw(state, now_ms(), 16.0);
                    layout(state);
                    frames.record_ms(ms);
                    idle_frames += 1;
                }
            }
            let wall_s = t0.elapsed().as_secs_f64();
            report.idle_frames = Some(idle_frames);
            report.frames_per_s = Some((idle_frames as f64 / wall_s) as f32);
            report.cpu_percent = cpu0
                .zip(cpu_time_ms())
                .map(|(a, b)| ((b.saturating_sub(a)) as f64 / (wall_s * 1000.0) * 100.0) as f32);
            frame_count += idle_frames;
        }
        BenchScenario::Orbit | BenchScenario::OrbitLit | BenchScenario::OrbitUltra => {
            if scenario == BenchScenario::OrbitLit
                && !off
                    .renderer
                    .glow_instances()
                    .iter()
                    .any(|g| g.color[3] > 0.0)
            {
                return Err("orbit-lit: no lamp is on (the mock must turn the lights on)".into());
            }
            frames.reset();
            // a fixed afternoon sun; the map is re-rendered every 60 frames so the
            // shadow frames have samples (P5.2.2)
            off.fixed_sun = true;
            let sun = floorlight_protocol::SunState {
                azimuth_deg: ORBIT_SUN.0,
                elevation_deg: ORBIT_SUN.1,
                day: true,
            };
            off.renderer.set_sun(
                &off.gpu,
                Some(floorlight_render::sun_direction(&sun, house.north_deg)),
                true,
            );
            let mut shadow_frames = FrameStats::new();
            let t0 = Instant::now();
            let mut last = Instant::now();
            let mut n = 0u64;
            while t0.elapsed() < timing.orbit {
                if n.is_multiple_of(SHADOW_EVERY) {
                    off.renderer.invalidate_shadow();
                }
                n += 1;
                let dt = last.elapsed().as_secs_f32() * 1000.0;
                last = Instant::now();
                state.on_server_msgs(client, now_ms());
                state.on_gesture(
                    Gesture::Orbit(Vec2::new(dt, 0.0)),
                    viewport,
                    client,
                    now_ms(),
                );
                let (ms, _) = off.draw(state, now_ms(), dt);
                if off.renderer.last_frame_rendered_shadow() {
                    shadow_frames.record_ms(ms);
                } else {
                    frames.record_ms(ms);
                }
                frame_count += 1;
            }
            report.shadow_renders = Some(off.renderer.shadow_renders());
            report.shadow_frame_p95_ms = (shadow_frames.count() > 0).then(|| shadow_frames.p95());
        }
        BenchScenario::Toggle => {
            let lamp = first_lamp_centre(house).ok_or("the house has no lamp to tap")?;
            let mut confirm: Option<(floorlight_protocol::EntityRef, std::sync::Arc<str>)> = None;
            for n in 0..timing.taps {
                let due = Instant::now() + timing.tap_interval;
                let tap = project(state.camera.view_proj(viewport), lamp, viewport)
                    .ok_or("the lamp is behind the camera")?;
                let tapped_us = now_us();
                probe.mark_input(tapped_us);
                // the previous tap was never confirmed before this one
                probe.discard_confirm();
                if state
                    .on_gesture(Gesture::Tap(tap), viewport, client, now_ms())
                    .redraw
                {
                    let (ms, _) = off.draw(state, now_ms(), 16.0);
                    frames.record_ms(ms);
                    frame_count += 1;
                    probe.on_present(now_us());
                    // what the tap commanded: the optimistic state
                    confirm = state.entity_at(tap, viewport).cloned().and_then(|e| {
                        let s = state.replica.view(&e)?.state.clone();
                        Some((e, s))
                    });
                    if confirm.is_some() {
                        // from the tap, like input → present
                        probe.mark_confirm(tapped_us);
                    }
                } else {
                    if n == 0 {
                        let hit = state.entity_at(tap, viewport).cloned();
                        let view = hit
                            .as_ref()
                            .and_then(|e| state.replica.view(e))
                            .map(|v| v.state.clone());
                        return Err(format!(
                            "the first tap at {tap} did nothing: entity {hit:?}, state {view:?}"
                        ));
                    }
                    // nothing drawn: drop the mark so it does not attach to a later frame
                    probe.discard_input();
                }
                while Instant::now() < due {
                    waker.wait(due.saturating_duration_since(Instant::now()));
                    let at = now_us();
                    if state.on_server_msgs(client, now_ms()) {
                        probe.mark_ws(at);
                        let (ms, _) = off.draw(state, now_ms(), 16.0);
                        frames.record_ms(ms);
                        frame_count += 1;
                        probe.on_present(now_us());
                    }
                    check_confirm(state, &mut probe, confirm.as_ref(), now_us());
                }
            }
            let p95 = |s: &FrameStats| (s.count() > 0).then(|| s.p95());
            report.input_to_present_p95_ms = p95(&probe.input_to_present);
            report.ws_to_present_p95_ms = p95(&probe.ws_to_present);
            report.tap_to_confirmed_p95_ms = probe.confirmed_p95();
        }
        BenchScenario::UiAnim => {
            // P8.2.1 (D24): static scene rendered once; pointer sweeps the tool column at
            // 60 Hz and the detail panel opens/closes every 1 s; every frame is blit + egui.
            let egui_ctx = egui::Context::default();
            floorlight_ui::ds::apply(
                &egui_ctx,
                &floorlight_ui::ds::Tokens::fallback(),
                egui::Visuals::dark(),
            );
            let mut egui_renderer = egui_wgpu::Renderer::new(
                &off.gpu.device,
                OFFSCREEN_FORMAT,
                egui_wgpu::RendererOptions::default(),
            );
            // the glass samples the blurred backdrop at High, as in the app (preview 5)
            if let Some(view) = off.renderer.backdrop_view() {
                let id = egui_renderer.register_native_texture(
                    &off.gpu.device,
                    view,
                    wgpu::FilterMode::Linear,
                );
                floorlight_ui::ds::surfaces::set_backdrop(
                    &egui_ctx,
                    floorlight_ui::ds::surfaces::BackdropTex(Some(id)),
                );
            }
            let mut glass = Vec::new();
            let mut regions = floorlight_render::BlurRegions::default();
            let i18n = floorlight_ui::I18n::new("en");
            let first_obj = house
                .floors
                .iter()
                .flat_map(|f| f.objects.iter())
                .find(|o| o.entity.is_some());
            let mut panel = first_obj.map(|o| floorlight_ui::DetailPanel::new(o.id.clone()));
            // the media pill is painted every frame too (P8.11.1): while a player plays, the
            // app adds one such UI-only frame per second (ADR 0047)
            let mut media = floorlight_ui::media_bar::MediaBar::default();
            let camera = state.camera.uniform(size);

            let scene_before = off.renderer.scene_renders();
            let cmd = off.renderer.render(&off.gpu, &camera);
            off.gpu.queue.submit([cmd]);
            let _ = off.gpu.device.poll(wgpu::PollType::wait_indefinitely());

            frames.reset();
            let mut cpu = FrameStats::new();
            let t0 = Instant::now();
            while t0.elapsed() < timing.orbit {
                let elapsed = t0.elapsed();
                let t_s = elapsed.as_secs_f32();
                let phase = (t_s * std::f32::consts::TAU * 1.0).sin() * 0.5 + 0.5;
                let px = (size.0 as f32 - 36.0).max(8.0);
                let py = 72.0 + phase * 240.0;
                let show_panel =
                    !tweaked("nopanel") && (elapsed.as_millis() / 1_000).is_multiple_of(2);

                let frame_t0 = Instant::now();
                let raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(size.0 as f32, size.1 as f32),
                    )),
                    time: Some(elapsed.as_secs_f64()),
                    events: vec![egui::Event::PointerMoved(egui::pos2(px, py))],
                    ..Default::default()
                };
                let mut full = egui_ctx.run_ui(raw, |ui| {
                    use floorlight_ui::ds::icon::Icon;
                    egui::Area::new(egui::Id::unique("bench-tools"))
                        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-16.0, 64.0))
                        .show(ui.ctx(), |ui| {
                            ui.vertical(|ui| {
                                for icon in [
                                    Icon::Plus,
                                    Icon::Minus,
                                    Icon::Compass,
                                    Icon::House,
                                    Icon::PanelsTopLeft,
                                    Icon::Layers,
                                ] {
                                    let _ = floorlight_ui::ds::widgets::IconButton::new(icon)
                                        .glass()
                                        .show(ui);
                                }
                            });
                        });
                    let _ = floorlight_ui::media_bar::show(
                        ui.ctx(),
                        &mut media,
                        floorlight_ui::media_bar::PillCtx {
                            replica: &state.replica,
                            house,
                            i18n: &i18n,
                            free: egui::Rect::from_min_size(
                                egui::pos2(64.0, 56.0),
                                egui::vec2(size.0 as f32 - 64.0, size.1 as f32 - 56.0),
                            ),
                            artwork: None,
                            now_s: std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map_or(0.0, |d| d.as_secs_f64()),
                            now_ms: now_ms(),
                            dimmed: false,
                            beside: 0.0,
                            commands: true,
                        },
                    );
                    if show_panel && let Some(p) = panel.as_mut() {
                        let target = state.panel_target(&p.object).map(|(id, st, kind)| {
                            floorlight_ui::PanelTarget {
                                id,
                                state: st,
                                kind,
                                artwork: None,
                                replica: Some(&state.replica),
                                object_remote: None,
                                camera: None,
                            }
                        });
                        let _ = p.show(
                            ui,
                            floorlight_ui::PanelLayout::Side,
                            target,
                            &Default::default(),
                            &i18n,
                            now_ms(),
                            true,
                        );
                    }
                });
                let prims = egui_ctx.tessellate(full.shapes, full.pixels_per_point);
                let screen = egui_wgpu::ScreenDescriptor {
                    size_in_pixels: [size.0, size.1],
                    pixels_per_point: full.pixels_per_point,
                };
                for (id, deltas) in &full.textures_delta.set {
                    for d in deltas {
                        egui_renderer.update_texture(&off.gpu.device, &off.gpu.queue, *id, d);
                    }
                }
                let mut enc = off.gpu.device.create_command_encoder(&Default::default());
                let mut cmds = egui_renderer.update_buffers(
                    &off.gpu.device,
                    &off.gpu.queue,
                    &mut enc,
                    &prims,
                    &screen,
                );
                floorlight_ui::ds::surfaces::glass_rects(&egui_ctx, &mut glass);
                regions.clear();
                for r in &glass {
                    regions.push([r.min.x, r.min.y, r.max.x, r.max.y]);
                }
                off.renderer.blur_backdrop(&mut enc, &regions);
                if !tweaked("noblit") {
                    off.renderer.present(&mut enc, &off.view);
                }
                if !tweaked("noegui") {
                    let mut pass = enc
                        .begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("ui-anim egui"),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: &off.view,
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
                full.textures_delta.clear();
                cmds.push(enc.finish());
                cpu.record_ms(frame_t0.elapsed().as_secs_f32() * 1000.0);
                off.gpu.queue.submit(cmds);
                let _ = off.gpu.device.poll(wgpu::PollType::wait_indefinitely());
                frames.record_ms(frame_t0.elapsed().as_secs_f32() * 1000.0);
                frame_count += 1;
            }
            let rendered = off.renderer.scene_renders() - scene_before;
            if rendered != 1 {
                return Err(format!(
                    "ui-anim rendered the 3D scene {rendered} times, expected 1"
                ));
            }
            report.scene_renders = Some(rendered);
            report.ui_cpu_p95_ms = Some(cpu.p95());
        }
    }

    report.frames = frame_count;
    report.frame_p50_ms = frames.p50();
    report.frame_p95_ms = frames.p95();
    report.frame_p99_ms = frames.p99();
    report.rss_mb = rss_bytes().map_or(0.0, |b| b as f32 / (1024.0 * 1024.0));
    report.gpu_mb = off.gpu.mem.total() as f32 / (1024.0 * 1024.0);
    Ok(report)
}

/// Records the tap → confirmed time once HA's state for the tapped entity is no longer
/// pending: the commanded state counts, anything else (the outside flip thread took over)
/// is discarded.
fn check_confirm(
    state: &AppState,
    probe: &mut LatencyProbe,
    tapped: Option<&(floorlight_protocol::EntityRef, std::sync::Arc<str>)>,
    now_us: u64,
) {
    let Some((id, want)) = tapped else { return };
    if !probe.awaits_confirm() {
        return;
    }
    let Some(key) = state.replica.key_of(id) else {
        return;
    };
    if state.replica.is_pending(key) {
        return;
    }
    match state.replica.view(id) {
        Some(v) if v.state == *want => probe.on_confirmed(now_us),
        _ => probe.discard_confirm(),
    }
}

/// `orbit-ultra`'s render size: 1440 × 900 logical at 2× (ADR 0045).
pub const ULTRA_SIZE: (u32, u32) = (2880, 1800);

pub fn scenario_name(s: BenchScenario) -> &'static str {
    match s {
        BenchScenario::Idle => "idle",
        BenchScenario::IdleLive => "idle-live",
        BenchScenario::Orbit => "orbit",
        BenchScenario::OrbitLit => "orbit-lit",
        BenchScenario::Toggle => "toggle",
        BenchScenario::Startup => "startup",
        BenchScenario::UiAnim => "ui-anim",
        BenchScenario::OrbitUltra => "orbit-ultra",
    }
}

/// wgpu's native futures resolve without a reactor; a bare tokio runtime drives them.
fn pollster_block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a bare current-thread runtime always builds")
        .block_on(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn projection_of_the_target_is_the_viewport_centre() {
        let cam = floorlight_render::OrbitCamera::framing(floorlight_render::Aabb {
            min: Vec3::ZERO,
            max: Vec3::new(4.0, 4.0, 2.0),
        });
        let vp = Vec2::new(800.0, 600.0);
        // the framing camera looks at the floor centre of the bounds
        let centre = Vec3::new(2.0, 2.0, 0.0);
        let p = project(cam.view_proj(vp), centre, vp).unwrap();
        assert!((p - vp * 0.5).length() < 1.0, "{p}");
    }

    #[test]
    fn finds_the_lamp_of_the_minimal_house() {
        let house =
            floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
                .unwrap();
        // the floor lamp wears its slim look (P8.10.4): the lit tube covers 12–98 % of its
        // 1.6 m height
        let c = first_lamp_centre(&house).unwrap();
        assert!((c - Vec3::new(4.2, 3.2, 0.88)).length() < 1e-5, "{c}");
    }

    #[test]
    fn waker_wakes_and_times_out() {
        let w = BenchWaker::new();
        let t = Instant::now();
        w.wait(Duration::from_millis(20));
        assert!(t.elapsed() >= Duration::from_millis(15));
        w.wake();
        let t = Instant::now();
        w.wait(Duration::from_secs(5));
        assert!(
            t.elapsed() < Duration::from_secs(1),
            "a pending wake returns at once"
        );
    }
}

#[cfg(test)]
mod tap_tests {
    use super::*;

    #[test]
    fn projected_lamp_is_pickable_at_bench_size() {
        let house =
            floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
                .unwrap();
        let mut state = AppState::new(floorlight_render::OrbitCamera::framing(
            floorlight_ui::app::state::house_bounds(&house).unwrap(),
        ));
        let objects = object_instances(&house, &Palette::blueprint_dark_placeholder());
        state.set_scene(&house, &objects);
        let vp = Vec2::new(1920.0, 1080.0);
        let lamp = first_lamp_centre(&house).unwrap();
        let px = project(state.camera.view_proj(vp), lamp, vp).unwrap();
        assert!(state.entity_at(px, vp).is_some(), "{px}");
    }
}
