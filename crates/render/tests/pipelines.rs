//! Renders real houses headless and checks draw calls and a few pixels.

mod common;

use floorlight_house::{build_geometry, from_ron_str};
use floorlight_render::*;
use glam::Vec3;

fn house(name: &str) -> floorlight_house::House {
    let path = format!(
        "{}/../../examples/houses/{name}.ron",
        env!("CARGO_MANIFEST_DIR")
    );
    from_ron_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn camera(eye: Vec3, target: Vec3, size: (u32, u32)) -> CameraUniform {
    let aspect = size.0 as f32 / size.1 as f32;
    let view_proj = look_at_view_proj(eye, target, 45f32.to_radians(), aspect, 0.1, 200.0);
    CameraUniform::new(view_proj, eye, size)
}

fn target(gpu: &GpuContext, size: (u32, u32)) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test target"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: OFFSCREEN_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// P1.x: at most 8 draw calls, plus the one extra draw of the x-ray pass at Medium and
/// above (owner decision E4 A, ADR 0064).
#[test]
fn bench_house_draw_calls_at_most_8_plus_xray() {
    let gpu = common::gpu();
    let h = house("bench");
    let geo = build_geometry(&h).unwrap();
    let palette = Palette::blueprint_dark_placeholder();
    let size = (800, 600);
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, size, palette);
    let objects = object_instances(&h, &palette);
    assert_eq!(objects.len(), 300);
    r.set_house(&gpu, &geo, &objects);
    let tex = target(&gpu, size);
    let view = tex.create_view(&Default::default());
    let cam = camera(
        Vec3::new(-10.0, -10.0, 30.0),
        Vec3::new(14.0, 12.0, 0.0),
        size,
    );
    let cmd = r.render(&gpu, &cam);
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    r.present(&mut enc, &view);
    gpu.queue.submit([cmd, enc.finish()]);
    let calls = r.draw_calls_last_frame();
    eprintln!("draw calls: {calls}, gpu bytes: {}", gpu.mem.total());
    assert!((3..=9).contains(&calls), "{calls}");
    assert!(gpu.mem.total() > 0, "buffers are tracked");
    // without the x-ray pass (Low) the old limit holds
    r.set_quality(&gpu, QualitySettings::of(Quality::Low));
    let cmd = r.render(&gpu, &cam);
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    r.present(&mut enc, &view);
    gpu.queue.submit([cmd, enc.finish()]);
    assert!(
        r.draw_calls_last_frame() <= 8,
        "{}",
        r.draw_calls_last_frame()
    );
}

#[test]
fn u16_index_chunks_respect_the_vertex_limit() {
    let h = house("bench");
    let geo = build_geometry(&h).unwrap();
    let mesh = scene_mesh(&geo);
    let chunks = index_chunks(&mesh, false);
    assert!(!chunks.is_empty());
    let tris: usize = chunks.iter().map(|c| c.indices.len() / 3).sum();
    assert_eq!(tris, mesh.indices.len() / 3, "every triangle is kept");
    for c in &chunks {
        assert!(c.vertices.len() <= 65_536);
        assert!(c.indices.iter().all(|&i| (i as usize) < c.vertices.len()));
    }
    assert_eq!(
        index_chunks(&mesh, true).len(),
        1,
        "u32 indices need one chunk"
    );
}

#[test]
fn resize_to_zero_is_a_no_op() {
    let gpu = common::gpu();
    let mut r = Renderer::new(
        &gpu,
        OFFSCREEN_FORMAT,
        (64, 64),
        Palette::blueprint_dark_placeholder(),
    );
    r.resize(&gpu, (0, 0));
    assert_eq!(r.size(), (64, 64));
    r.resize(&gpu, (128, 32));
    assert_eq!(r.size(), (128, 32));
}

#[test]
fn update_instances_changes_emissive() {
    let gpu = common::gpu();
    let h = house("minimal");
    let geo = build_geometry(&h).unwrap();
    let palette = Palette::blueprint_dark_placeholder();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, (64, 64), palette);
    let objects = object_instances(&h, &palette);
    r.set_house(&gpu, &geo, &objects);
    let lamp = objects
        .slots_of(&floorlight_house::ObjectId::from("lamp1"))
        .unwrap()[0]
        .0;
    let mut inst = objects.instances[lamp as usize];
    inst.emissive = [1.0, 0.8, 0.5, 1.0];
    r.update_instances(&gpu, &[(lamp, inst)]);
    assert_eq!(r.instance(lamp).emissive, [1.0, 0.8, 0.5, 1.0]);
}

/// Phase 2 review M14: staging fills the CPU mirror and waits for the flush.
#[test]
fn staged_uploads_wait_for_the_flush() {
    let gpu = common::gpu();
    let h = house("minimal");
    let geo = build_geometry(&h).unwrap();
    let palette = Palette::blueprint_dark_placeholder();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, (64, 64), palette);
    let objects = object_instances(&h, &palette);
    r.set_house(&gpu, &geo, &objects);
    assert!(!r.has_pending_uploads());
    let mut inst = objects.instances[0];
    inst.emissive = [0.5, 0.5, 0.5, 1.0];
    r.stage_instances(&[(0, inst)]);
    assert_eq!(r.instance(0).emissive, [0.5, 0.5, 0.5, 1.0]);
    assert!(r.has_pending_uploads());
    r.flush_uploads(&gpu);
    assert!(!r.has_pending_uploads());
    // an index past the end is ignored, nothing is staged
    r.stage_instances(&[(u32::MAX, inst)]);
    assert!(!r.has_pending_uploads());
}

#[test]
fn large_mesh_splits_into_u16_chunks() {
    // 30 000 separate triangles = 90 000 vertices: needs at least two u16 chunks.
    let mut mesh = SceneMesh {
        vertices: Vec::new(),
        indices: Vec::new(),
    };
    for t in 0..30_000u32 {
        for k in 0..3 {
            mesh.vertices.push(MeshVertex {
                pos: [t as f32, k as f32, 0.0],
                normal: [0.0, 0.0, 1.0],
                material: 0,
                slot: 0,
                room: 0,
            });
            mesh.indices.push(t * 3 + k);
        }
    }
    let chunks = index_chunks(&mesh, false);
    assert_eq!(chunks.len(), 2);
    assert_eq!(
        chunks.iter().map(|c| c.indices.len()).sum::<usize>(),
        90_000
    );
    for c in &chunks {
        assert!(c.vertices.len() <= 65_536);
        assert!(c.indices.iter().all(|&i| i <= u32::from(u16::MAX)));
    }
    // triangle order and positions survive
    assert_eq!(
        chunks[1].vertices[chunks[1].indices[0] as usize].pos[0],
        (65_536 / 3) as f32
    );
}

/// P2.1.6: while disconnected the scene is greyed out, including lit lamps.
#[test]
fn desaturation_greys_out_lit_lamps() {
    use floorlight_render::offscreen::{iso_camera, render_offscreen};
    let gpu = common::gpu();
    let h = house("minimal");
    let geo = build_geometry(&h).unwrap();
    let palette = Palette::blueprint_dark_placeholder();
    let size = (200, 150);
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, size, palette);
    let mut objects = object_instances(&h, &palette);
    for i in &mut objects.instances {
        i.emissive = [1.0, 0.0, 0.0, 1.0];
    }
    r.set_house(&gpu, &geo, &objects);
    let cam = iso_camera(Vec3::new(0.0, 0.0, 0.0), Vec3::new(5.0, 4.0, 2.6), size);
    let reddish = |img: &image::RgbaImage| {
        img.pixels()
            .filter(|p| i32::from(p.0[0]) > i32::from(p.0[1]) + 40)
            .count()
    };
    let normal = render_offscreen(&gpu, &mut r, &cam, size);
    assert!(reddish(&normal) > 20, "lit lamps are red");
    r.set_desaturation(&gpu, 1.0);
    let grey = render_offscreen(&gpu, &mut r, &cam, size);
    assert_eq!(reddish(&grey), 0, "everything is grey");
    r.set_desaturation(&gpu, 0.0);
    assert!(
        reddish(&render_offscreen(&gpu, &mut r, &cam, size)) > 20,
        "and back"
    );
}

/// P2.3.1: slot states press walls down to a plinth and hide floors, without a rebuild.
#[test]
fn slot_states_lower_walls_and_hide_floors() {
    use floorlight_render::offscreen::{iso_camera, render_offscreen};
    use floorlight_render::slots::SlotState;
    let gpu = common::gpu();
    let h = house("minimal");
    let geo = build_geometry(&h).unwrap();
    let palette = Palette::blueprint_dark_placeholder();
    let size = (200, 150);
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, size, palette);
    r.set_house(&gpu, &geo, &object_instances(&h, &palette));
    let layout = r.slot_layout().clone();
    assert_eq!(
        layout.len(),
        4 + 1 + 1,
        "walls, the floor and its roof (P7.6.1)"
    );
    let cam = iso_camera(Vec3::ZERO, Vec3::new(5.0, 4.0, 2.6), size);
    let bg = |img: &image::RgbaImage| {
        let b = img.get_pixel(0, 0).0;
        img.pixels().filter(|p| p.0 == b).count()
    };
    let normal = render_offscreen(&gpu, &mut r, &cam, size);
    let low: Vec<_> = (0..4)
        .map(|w| {
            (
                layout.wall_slot(0, w),
                SlotState {
                    cap_z: 0.3,
                    ..SlotState::NORMAL
                },
            )
        })
        .collect();
    r.set_slot_states(&gpu, &low);
    let lowered = render_offscreen(&gpu, &mut r, &cam, size);
    assert!(
        bg(&lowered) > bg(&normal) + 500,
        "lower walls cover less: {} vs {}",
        bg(&lowered),
        bg(&normal)
    );
    r.set_slot_states(
        &gpu,
        &[(
            layout.floor_slot(0),
            SlotState {
                visible: 0.0,
                ..SlotState::NORMAL
            },
        )],
    );
    let no_floor = render_offscreen(&gpu, &mut r, &cam, size);
    assert!(bg(&no_floor) > bg(&lowered) + 500, "the floor is hidden");
}

/// P2.3.2: objects follow their floor's slot (hidden, offset) like walls do.
#[test]
fn objects_follow_their_floor_slot() {
    use floorlight_render::offscreen::{iso_camera, render_offscreen};
    use floorlight_render::slots::SlotState;
    let gpu = common::gpu();
    let h = house("minimal");
    let geo = build_geometry(&h).unwrap();
    let palette = Palette::blueprint_dark_placeholder();
    let size = (200, 150);
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, size, palette);
    let objects = object_instances(&h, &palette);
    let floor = r_floor_slot(&geo);
    assert!(
        objects.instances.iter().all(|i| i.slot[0] == floor),
        "objects carry their floor slot"
    );
    r.set_house(&gpu, &geo, &objects);
    let cam = iso_camera(Vec3::ZERO, Vec3::new(5.0, 4.0, 2.6), size);
    let bg = |img: &image::RgbaImage| {
        let b = img.get_pixel(0, 0).0;
        img.pixels().filter(|p| p.0 == b).count()
    };
    let normal = render_offscreen(&gpu, &mut r, &cam, size);
    r.set_slot_states(
        &gpu,
        &[(
            floor,
            SlotState {
                visible: 0.0,
                ..SlotState::NORMAL
            },
        )],
    );
    let hidden = render_offscreen(&gpu, &mut r, &cam, size);
    assert!(bg(&hidden) > bg(&normal), "floor and its objects vanish");
}

fn r_floor_slot(geo: &floorlight_house::HouseGeometry) -> u32 {
    floorlight_render::slots::SlotLayout::of(geo).floor_slot(0)
}

/// Renders one frame of `h` and returns the draw-call count.
fn draw_calls(gpu: &GpuContext, r: &mut Renderer, size: (u32, u32)) -> u32 {
    let tex = target(gpu, size);
    let view = tex.create_view(&Default::default());
    let cam = camera(Vec3::new(-6.0, -6.0, 10.0), Vec3::new(3.0, 2.0, 0.0), size);
    let cmd = r.render(gpu, &cam);
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    r.present(&mut enc, &view);
    gpu.queue.submit([cmd, enc.finish()]);
    r.draw_calls_last_frame()
}

/// Review focus 3 (P5.1.1): 40 lamps flip on in one staged batch; their glows follow the
/// emissive in the same flush (the allocation side is checked in `alloc_orbit`).
#[test]
fn glow_follows_staged_emissive() {
    let gpu = common::gpu();
    let h = house("bench");
    let geo = build_geometry(&h).unwrap();
    let palette = Palette::blueprint_dark_placeholder();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, (64, 64), palette);
    let objects = object_instances(&h, &palette);
    assert_eq!(objects.glows.len(), 40, "the bench house has 40 lamps");
    r.set_house(&gpu, &geo, &objects);
    assert_eq!(r.glow_count(), 40);
    let on = [1.0, 0.82, 0.48, 0.5];
    let changes: Vec<_> = objects
        .glows
        .iter()
        .map(|g| {
            let mut inst = objects.instances[g.slot as usize];
            inst.emissive = on;
            (g.slot, inst)
        })
        .collect();
    r.stage_instances(&changes);
    assert!(r.has_pending_uploads());
    r.flush_uploads(&gpu);
    assert!(!r.has_pending_uploads());
    let k = on[3] * GLOW_GAIN;
    for g in r.glow_instances() {
        assert_eq!(g.color, [on[0] * k, on[1] * k, on[2] * k, on[3]]);
    }
}

/// L2 (ADR 0052): the lamp lights follow the staged emissive, are uploaded with the other
/// staged changes, and the quality caps them (32 at High, 8 at Low and Medium).
#[test]
fn lamp_lights_follow_state_and_quality() {
    let gpu = common::gpu();
    let h = house("bench");
    let geo = build_geometry(&h).unwrap();
    let palette = Palette::blueprint_dark_placeholder();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, (64, 64), palette);
    let objects = object_instances(&h, &palette);
    r.set_house(&gpu, &geo, &objects);
    assert_eq!(r.lamp_lights_active(), 0, "every lamp off");
    assert!(!r.has_pending_uploads());
    let changes: Vec<_> = objects
        .glows
        .iter()
        .map(|g| {
            let mut inst = objects.instances[g.slot as usize];
            inst.emissive = [1.0, 0.82, 0.48, 0.8];
            (g.slot, inst)
        })
        .collect();
    r.stage_instances(&changes);
    assert!(r.has_pending_uploads(), "a light changed");
    r.flush_uploads(&gpu);
    assert!(!r.has_pending_uploads());
    assert_eq!(r.lamp_lights_active(), 32, "40 lamps, capped at High");
    r.set_quality(&gpu, QualitySettings::of(Quality::Medium));
    r.flush_uploads(&gpu);
    assert_eq!(r.lamp_lights_active(), 8);
    r.set_quality(&gpu, QualitySettings::of(Quality::Low));
    r.flush_uploads(&gpu);
    assert_eq!(r.lamp_lights_active(), 8);
}

/// Preview 4: the editor's plan view draws no lamp glow.
#[test]
fn glow_can_be_switched_off() {
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let size = (64, 64);
    let h = house("devices");
    let geo = build_geometry(&h).unwrap();
    let objects = object_instances(&h, &palette);
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, size, palette);
    r.set_house(&gpu, &geo, &objects);
    let with = draw_calls(&gpu, &mut r, size);
    r.set_glow(false);
    assert_eq!(
        draw_calls(&gpu, &mut r, size),
        with - 2,
        "no quads, no cones"
    );
    r.set_glow(true);
    assert_eq!(draw_calls(&gpu, &mut r, size), with);
}

#[test]
fn glow_adds_one_draw_per_kind_group() {
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let size = (64, 64);
    // devices: quads and one spot cone → + 2, lamps on or off
    let h = house("devices");
    let geo = build_geometry(&h).unwrap();
    let mut objects = object_instances(&h, &palette);
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, size, palette);
    r.set_house(&gpu, &geo, &objects);
    let with = draw_calls(&gpu, &mut r, size);
    objects.glows.clear();
    let mut bare = Renderer::new(&gpu, OFFSCREEN_FORMAT, size, palette);
    bare.set_house(&gpu, &geo, &objects);
    let without = draw_calls(&gpu, &mut bare, size);
    assert_eq!(with, without + 2);
    // bench: no spots → quads only
    let h = house("bench");
    let geo = build_geometry(&h).unwrap();
    let mut objects = object_instances(&h, &palette);
    r.set_house(&gpu, &geo, &objects);
    let with = draw_calls(&gpu, &mut r, size);
    objects.glows.clear();
    r.set_house(&gpu, &geo, &objects);
    assert_eq!(with, draw_calls(&gpu, &mut r, size) + 1);
    // minimal without lamps → + 0
    let mut h = house("minimal");
    h.floors[0]
        .objects
        .retain(|o| !matches!(o.kind, floorlight_house::ObjectKind::Lamp(_)));
    let geo = build_geometry(&h).unwrap();
    let objects = object_instances(&h, &palette);
    assert!(objects.glows.is_empty());
    r.set_house(&gpu, &geo, &objects);
    assert_eq!(r.glow_count(), 0);
}

#[test]
fn cones_off_drops_the_cone_draw() {
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let size = (64, 64);
    let h = house("devices");
    let geo = build_geometry(&h).unwrap();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, size, palette);
    r.set_house(&gpu, &geo, &object_instances(&h, &palette));
    let with = draw_calls(&gpu, &mut r, size);
    r.set_cones(false);
    assert_eq!(draw_calls(&gpu, &mut r, size), with - 1);
    r.set_cones(true);
    assert_eq!(draw_calls(&gpu, &mut r, size), with);
}

fn sun_dir(az: f32, el: f32) -> Vec3 {
    sun_direction(
        &floorlight_protocol::SunState {
            azimuth_deg: az,
            elevation_deg: el,
            day: el > 0.0,
        },
        0.0,
    )
}

fn frame(gpu: &GpuContext, r: &mut Renderer, size: (u32, u32)) {
    draw_calls(gpu, r, size);
}

/// Review focus 2 (P5.2.2): the shadow map is rendered only when it is dirty.
#[test]
fn shadow_renders_only_when_dirty() {
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let size = (64, 64);
    let h = house("minimal");
    let geo = build_geometry(&h).unwrap();
    let objects = object_instances(&h, &palette);
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, size, palette);
    r.set_sun(&gpu, Some(sun_dir(200.0, 35.0)), true);
    r.set_house(&gpu, &geo, &objects);
    frame(&gpu, &mut r, size);
    assert_eq!(r.shadow_renders(), 1);
    assert!(r.last_frame_rendered_shadow());
    for _ in 0..10 {
        frame(&gpu, &mut r, size);
    }
    assert_eq!(r.shadow_renders(), 1, "nothing moved");
    assert!(!r.last_frame_rendered_shadow());
    // the core applies the 1° rule; the renderer re-renders on any change
    r.set_sun(&gpu, Some(sun_dir(200.5, 35.0)), true);
    frame(&gpu, &mut r, size);
    assert_eq!(r.shadow_renders(), 2);
    r.set_sun(&gpu, Some(sun_dir(200.5, 35.0)), true);
    frame(&gpu, &mut r, size);
    assert_eq!(r.shadow_renders(), 2, "the same sun again");
    r.invalidate_shadow();
    frame(&gpu, &mut r, size);
    assert_eq!(r.shadow_renders(), 3);
    r.set_sun(&gpu, None, false);
    frame(&gpu, &mut r, size);
    assert_eq!(r.shadow_renders(), 3);
    assert!(!r.last_frame_rendered_shadow());
    // below the horizon: night ambient, no pass
    r.set_sun(&gpu, Some(sun_dir(300.0, -10.0)), false);
    r.invalidate_shadow();
    frame(&gpu, &mut r, size);
    assert_eq!(r.shadow_renders(), 3);
    // a new house re-renders it
    r.set_sun(&gpu, Some(sun_dir(200.0, 35.0)), true);
    frame(&gpu, &mut r, size);
    r.set_house(&gpu, &geo, &objects);
    frame(&gpu, &mut r, size);
    assert_eq!(r.shadow_renders(), 5);
}

/// Review N1: "day" starts at −0.833° apparent elevation, but the direction is still below
/// the horizon there: no shadow pass from below.
#[test]
fn no_shadow_pass_from_below_the_horizon() {
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let size = (64, 64);
    let h = house("minimal");
    let geo = build_geometry(&h).unwrap();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, size, palette);
    r.set_house(&gpu, &geo, &object_instances(&h, &palette));
    r.set_sun(&gpu, Some(sun_dir(300.0, -0.5)), true);
    frame(&gpu, &mut r, size);
    assert_eq!(r.shadow_renders(), 0);
}

/// The ceiling slab is never drawn, but it casts: with the sun straight above, the room's
/// floor is in shadow, seen from above through the (missing) ceiling.
#[test]
fn shadow_only_ceiling_casts_but_is_not_drawn() {
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let size = (128, 128);
    let mut h = house("minimal");
    h.floors[0].objects.clear();
    let geo = build_geometry(&h).unwrap();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, size, palette);
    r.set_house(&gpu, &geo, &object_instances(&h, &palette));
    let (min, max) = geo
        .floors
        .iter()
        .flat_map(|f| &f.walls.mesh.positions)
        .fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(lo, hi), p| (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p))),
        );
    let c = (min + max) / 2.0;
    let cam = CameraUniform::new(
        look_at_view_proj(
            Vec3::new(c.x, c.y - 0.01, 20.0),
            Vec3::new(c.x, c.y, 0.0),
            30f32.to_radians(),
            1.0,
            0.1,
            100.0,
        ),
        Vec3::new(c.x, c.y - 0.01, 20.0),
        size,
    );
    let centre = |r: &mut Renderer| {
        let img = offscreen::render_offscreen(&gpu, r, &cam, size);
        let p = img.get_pixel(size.0 / 2, size.1 / 2).0;
        u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])
    };
    let plain = centre(&mut r);
    r.set_sun(&gpu, Some(sun_dir(180.0, 89.0)), true);
    let shaded = centre(&mut r);
    assert_eq!(r.shadow_renders(), 1);
    assert!(
        shaded < plain,
        "the slab shadows the floor: {plain} → {shaded}"
    );
    // the floor is still what is seen (the slab is not drawn): far from the background
    let bg = palette.background;
    assert!(shaded > ((bg[0] + bg[1] + bg[2]) * 255.0) as u32 + 15);
}

/// P5.3.1: a new palette changes the clear colour and the wall colour in the next frame.
#[test]
fn set_palette_recolours_the_next_frame() {
    let gpu = common::gpu();
    let size = (64, 64);
    let h = house("minimal");
    let geo = build_geometry(&h).unwrap();
    let dark = Palette::blueprint_dark_placeholder();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, size, dark);
    r.set_house(&gpu, &geo, &object_instances(&h, &dark));
    let cam = camera(Vec3::new(-6.0, -6.0, 10.0), Vec3::new(2.5, 2.0, 0.0), size);
    let before = offscreen::render_offscreen(&gpu, &mut r, &cam, size);
    let light = Palette::from(&floorlight_protocol::theme::ThemePalette {
        name: "Paper".into(),
        dark: false,
        background: [0.9, 0.92, 0.95, 1.0],
        wall: [0.55, 0.65, 0.78, 1.0],
        floor: [0.78, 0.83, 0.9, 1.0],
        block: [0.35, 0.45, 0.6, 1.0],
        edge: [0.02, 0.05, 0.13, 1.0],
        accent: [0.0; 4],
        text: [0.0; 4],
        panel: [1.0; 4],
        warn: [0.0; 4],
        ..Default::default()
    });
    assert_eq!(light.background, [0.9, 0.92, 0.95, 1.0]);
    assert_eq!(light.emissive_off, [0.0; 4]);
    r.set_palette(&gpu, light);
    assert_eq!(r.palette(), &light);
    let after = offscreen::render_offscreen(&gpu, &mut r, &cam, size);
    let corner = |img: &image::RgbaImage| img.get_pixel(0, 0).0;
    assert!(
        corner(&after)[0] > corner(&before)[0] + 100,
        "light background"
    );
    let changed = before
        .pixels()
        .zip(after.pixels())
        .filter(|(a, b)| a != b)
        .count();
    assert!(changed > (size.0 * size.1) as usize / 2);
}

/// Review focus 5 (P5.3.2): switching presets recreates targets and pipelines once,
/// resizes the shadow map, and does not leak GPU memory.
#[test]
fn set_quality_recreates_targets_once() {
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let size = (200, 100);
    let h = house("devices");
    let geo = build_geometry(&h).unwrap();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, size, palette);
    r.set_house(&gpu, &geo, &object_instances(&h, &palette));
    r.set_sun(&gpu, Some(sun_dir(200.0, 35.0)), true);
    let high = QualitySettings::of(Quality::High);
    r.set_quality(&gpu, high);
    let calls_high = draw_calls(&gpu, &mut r, size);
    assert_eq!(r.shadow_size(), 2048);
    let renders = r.shadow_renders();
    r.set_quality(&gpu, QualitySettings::of(Quality::Low));
    assert_eq!(r.msaa(), 1);
    assert_eq!(r.render_size(), (150, 75));
    assert_eq!(r.shadow_size(), 1024);
    let calls_low = draw_calls(&gpu, &mut r, size);
    assert_eq!(r.shadow_renders(), renders + 1, "the resized map is dirty");
    assert_eq!(calls_low, calls_high - 2, "no cones and no x-ray at Low");
    // memory settles: High → Low → High → Low ends where the first Low was
    let low_mem = gpu.mem.total();
    for q in [Quality::High, Quality::Low, Quality::High, Quality::Low] {
        r.set_quality(&gpu, QualitySettings::of(q));
        draw_calls(&gpu, &mut r, size);
    }
    assert_eq!(gpu.mem.total(), low_mem);
    // the same preset again changes nothing
    let n = r.shadow_renders();
    r.set_quality(&gpu, QualitySettings::of(Quality::Low));
    draw_calls(&gpu, &mut r, size);
    assert_eq!(r.shadow_renders(), n);
}

#[test]
fn msaa_falls_back_when_unsupported() {
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, (64, 64), palette);
    r.set_quality(&gpu, QualitySettings::of(Quality::High));
    assert_eq!(
        r.msaa(),
        floorlight_render::gpu::supported_msaa(&gpu.adapter, OFFSCREEN_FORMAT, 4)
    );
    assert_eq!(r.render_size(), (64, 64));
}

fn readback_rgba(gpu: &GpuContext, tex: &wgpu::Texture, size: (u32, u32)) -> Vec<u8> {
    let row = size.0 * 4;
    let padded =
        row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: u64::from(padded) * u64::from(size.1),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(size.1),
            },
        },
        wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([enc.finish()]);
    let slice = buf.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.unwrap());
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    let data = slice.get_mapped_range().unwrap();
    let mut out = Vec::with_capacity((row * size.1) as usize);
    for y in 0..size.1 as usize {
        let start = y * padded as usize;
        out.extend_from_slice(&data[start..start + row as usize]);
    }
    drop(data);
    buf.unmap();
    out
}

/// P8.2.1: blitting the cached scene texture onto the target matches the scene texture
/// directly within 1 LSB per channel, and increments `scene_renders` only on `render`.
#[test]
fn present_matches_direct_render() {
    let gpu = common::gpu();
    let h = house("minimal");
    let geo = build_geometry(&h).unwrap();
    let palette = Palette::blueprint_dark_placeholder();
    let size = (160, 120);
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, size, palette);
    r.set_house(&gpu, &geo, &object_instances(&h, &palette));
    let cam = camera(Vec3::new(-6.0, -6.0, 10.0), Vec3::new(3.0, 2.0, 0.0), size);
    assert_eq!(r.scene_renders(), 0);
    let cmd = r.render(&gpu, &cam);
    assert_eq!(r.scene_renders(), 1);
    let tex = target(&gpu, size);
    let view = tex.create_view(&Default::default());
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    r.present(&mut enc, &view);
    gpu.queue.submit([cmd, enc.finish()]);
    assert_eq!(r.scene_renders(), 1, "present does not re-render the scene");

    let direct = readback_rgba(&gpu, r.scene_texture(), size);
    let blitted = readback_rgba(&gpu, &tex, size);
    assert_eq!(direct.len(), blitted.len());
    let max_diff = direct
        .iter()
        .zip(&blitted)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap_or(0);
    assert!(
        max_diff <= 1,
        "present differed from direct render by {max_diff}"
    );
}

/// P8.2.2, preview 5: the blur runs only where glass is (`blur_backdrop` with the glass
/// regions), only when the scene or the regions changed, and never below High.
#[test]
fn blur_runs_only_where_and_when_glass_needs_it() {
    let gpu = common::gpu();
    let h = house("minimal");
    let geo = build_geometry(&h).unwrap();
    let palette = Palette::blueprint_dark_placeholder();
    let size = (200, 120);
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, size, palette);
    r.set_house(&gpu, &geo, &object_instances(&h, &palette));
    r.set_quality(&gpu, QualitySettings::of(Quality::High));
    assert!(r.backdrop_view().is_some());
    assert_eq!(r.blur_runs(), 0);

    let cam = camera(Vec3::new(-6.0, -6.0, 10.0), Vec3::new(3.0, 2.0, 0.0), size);
    let tex = target(&gpu, size);
    let view = tex.create_view(&Default::default());
    let frame = |r: &mut Renderer, scene: bool, regions: &BlurRegions| {
        let cmd = scene.then(|| r.render(&gpu, &cam));
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let ran = r.blur_backdrop(&mut enc, regions);
        r.present(&mut enc, &view);
        gpu.queue.submit(cmd.into_iter().chain([enc.finish()]));
        ran
    };
    let none = BlurRegions::default();
    let mut panel = BlurRegions::default();
    panel.push([10.0, 10.0, 80.0, 100.0]);
    let mut moved = BlurRegions::default();
    moved.push([20.0, 10.0, 90.0, 100.0]);

    assert!(!frame(&mut r, true, &none), "no glass on screen: no blur");
    assert_eq!(r.blur_runs(), 0);
    assert!(frame(&mut r, false, &panel), "glass appears: blur once");
    assert!(
        !frame(&mut r, false, &panel),
        "same glass, same scene: reuse"
    );
    assert!(frame(&mut r, false, &moved), "the glass moved");
    assert!(frame(&mut r, true, &moved), "the scene changed");
    assert_eq!(r.blur_runs(), 3);

    // a new display scale (e.g. the window moved to a Retina screen) blurs again
    r.set_backdrop_scale(&gpu, 2.0);
    assert!(frame(&mut r, false, &moved), "the blur radius changed");
    r.set_backdrop_scale(&gpu, 2.0);
    assert!(!frame(&mut r, false, &moved), "same scale: reuse");
    assert_eq!(r.blur_runs(), 4);

    // Medium drops the blur chain.
    let rev_before = r.backdrop_revision();
    r.set_quality(&gpu, QualitySettings::of(Quality::Medium));
    assert!(r.backdrop_view().is_none());
    assert!(r.backdrop_revision() > rev_before);
    assert!(!frame(&mut r, true, &panel), "Medium quality does not blur");
    assert_eq!(r.blur_runs(), 4);
}

/// Review focus 5 (P8.2.2): blur with a window larger than 4096 px or render scale < 1
/// stays within ADR 0035 and matches the scaled scene dimensions.
#[test]
fn blur_chain_respects_texture_cap_and_scale() {
    let gpu = common::gpu();
    let max_dim = gpu.device.limits().max_texture_dimension_2d;
    assert!(max_dim <= MAX_SURFACE_DIMENSION);
    let palette = Palette::blueprint_dark_placeholder();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, (5120, 2880), palette);
    r.set_quality(&gpu, QualitySettings::of(Quality::High));
    let (rw, rh) = r.render_size();
    assert!(rw <= max_dim && rh <= max_dim, "render_size {rw}x{rh}");
    let levels = r.blur_level_sizes().expect("blur enabled at High");
    for (w, h) in levels {
        assert!(
            w >= 1 && h >= 1 && w <= max_dim && h <= max_dim,
            "level {w}x{h} exceeds {max_dim}"
        );
    }
    assert_eq!(levels[0], ((rw / 2).max(1), (rh / 2).max(1)));
    assert_eq!(
        levels[1],
        ((levels[0].0 / 2).max(1), (levels[0].1 / 2).max(1))
    );

    // Render scale < 1 with blur on: pyramid follows the scaled scene size.
    r.resize(&gpu, (800, 600));
    r.set_quality(
        &gpu,
        QualitySettings {
            scale: 0.75,
            backdrop_blur: true,
            ..QualitySettings::of(Quality::High)
        },
    );
    assert_eq!(r.render_size(), (600, 450));
    assert_eq!(
        r.blur_level_sizes(),
        Some([(300, 225), (150, 112), (75, 56)])
    );
}

/// Themes v3 (P10.4.3; Ultra only since the P10.5.1 preview): a theme's edge glow is one
/// more draw at Ultra, makes the lines brighter, and is skipped below Ultra and for themes
/// without glow.
#[test]
fn edge_glow_draws_only_at_ultra_with_a_glowing_theme() {
    let gpu = common::gpu();
    let h = house("minimal");
    let geo = build_geometry(&h).unwrap();
    let plain = Palette::blueprint_dark_placeholder();
    let neon = Palette {
        edge_glow: 0.8,
        ..plain
    };
    let size = (200, 120);
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, size, plain);
    r.set_house(&gpu, &geo, &object_instances(&h, &plain));
    r.set_quality(&gpu, QualitySettings::of(Quality::Ultra));
    let base = draw_calls(&gpu, &mut r, size);
    assert!(!r.edge_glow_drawn(), "edge_glow_zero_skips_pass");
    let lum = |px: &[u8]| {
        px.chunks(4)
            .map(|c| u64::from(c[0]) + u64::from(c[1]) + u64::from(c[2]))
            .sum::<u64>()
    };
    let dark = lum(&readback_rgba(&gpu, r.scene_texture(), size));

    r.set_palette(&gpu, neon);
    assert_eq!(draw_calls(&gpu, &mut r, size), base + 1);
    assert!(r.edge_glow_drawn());
    let lit = lum(&readback_rgba(&gpu, r.scene_texture(), size));
    assert!(lit > dark, "the glow brightens the lines: {lit} vs {dark}");

    for q in [Quality::High, Quality::Medium, Quality::Low] {
        r.set_quality(&gpu, QualitySettings::of(q));
        draw_calls(&gpu, &mut r, size);
        assert!(!r.edge_glow_drawn(), "{q:?}: no glow below Ultra");
    }
}

/// ADR 0077: a glowing theme's halo is drawn inside the edge pass at every level, so it
/// costs no extra draw; it brightens the lines, follows the theme's strength and is off
/// for themes without glow or where the level turns it off.
#[test]
fn edge_halo_at_every_level_without_an_extra_draw() {
    let gpu = common::gpu();
    let h = house("minimal");
    let geo = build_geometry(&h).unwrap();
    let plain = Palette::blueprint_dark_placeholder();
    let neon = Palette {
        edge_glow: 0.6,
        ..plain
    };
    let size = (200, 120);
    let lum = |px: &[u8]| {
        px.chunks(4)
            .map(|c| u64::from(c[0]) + u64::from(c[1]) + u64::from(c[2]))
            .sum::<u64>()
    };
    for q in [
        Quality::Low,
        Quality::Mobile,
        Quality::Medium,
        Quality::High,
    ] {
        let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, size, plain);
        r.set_house(&gpu, &geo, &object_instances(&h, &plain));
        r.set_quality(&gpu, QualitySettings::of(q));
        let base = draw_calls(&gpu, &mut r, size);
        assert_eq!(r.edge_halo(), 0.0, "{q:?}: no halo without glow");
        let dark = lum(&readback_rgba(&gpu, r.scene_texture(), r.render_size()));

        r.set_palette(&gpu, neon);
        assert_eq!(draw_calls(&gpu, &mut r, size), base, "{q:?}: no extra draw");
        assert_eq!(r.edge_halo(), 0.6, "{q:?}");
        assert!(!r.edge_glow_drawn(), "{q:?}: the wide glow stays Ultra's");
        let lit = lum(&readback_rgba(&gpu, r.scene_texture(), r.render_size()));
        assert!(
            lit > dark,
            "{q:?}: the halo brightens the lines: {lit} vs {dark}"
        );

        r.set_quality(
            &gpu,
            QualitySettings {
                edge_halo: false,
                ..QualitySettings::of(q)
            },
        );
        assert_eq!(r.edge_halo(), 0.0, "{q:?}: the level can turn it off");
    }
}

/// ADR 0064: the edge core is one CSS pixel at the display scale and the render scale,
/// never below one scene pixel.
#[test]
fn edge_width_follows_dpr_and_scale() {
    let gpu = common::gpu();
    let mut r = Renderer::new(
        &gpu,
        OFFSCREEN_FORMAT,
        (800, 600),
        Palette::blueprint_dark_placeholder(),
    );
    r.set_quality(&gpu, QualitySettings::of(Quality::High));
    assert_eq!(r.edge_width_px(), 1.0);
    r.set_backdrop_scale(&gpu, 3.0);
    assert!((r.edge_width_px() - 3.0).abs() < 1e-3, "DPR 3");
    // Low draws the scene at 0.75: the line keeps its size on screen
    r.set_quality(&gpu, QualitySettings::of(Quality::Low));
    assert!(
        (r.edge_width_px() - 2.25).abs() < 1e-2,
        "{}",
        r.edge_width_px()
    );
    r.set_backdrop_scale(&gpu, 1.0);
    assert_eq!(r.edge_width_px(), 1.0, "at least one scene pixel");
}
