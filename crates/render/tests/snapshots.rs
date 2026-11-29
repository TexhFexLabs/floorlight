//! Headless render snapshots of the example houses (P1.6.4).

mod common;

use std::sync::MutexGuard;

use floorlight_house::{HouseGeometry, build_geometry, from_ron_str};
use floorlight_render::offscreen::*;
use floorlight_render::*;
use glam::Vec3;
use image::RgbaImage;

const SIZE: (u32, u32) = (800, 600);

fn render(name: &str) -> (MutexGuard<'static, GpuContext>, RgbaImage) {
    render_with(name, |_, _| {})
}

/// Renders an example house after `edit` changed the uploaded instances.
fn render_with(
    name: &str,
    edit: impl FnOnce(&floorlight_house::House, &mut SceneObjects),
) -> (MutexGuard<'static, GpuContext>, RgbaImage) {
    let path = format!(
        "{}/../../examples/houses/{name}.ron",
        env!("CARGO_MANIFEST_DIR")
    );
    let house = from_ron_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let geo = build_geometry(&house).unwrap();
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, SIZE, palette);
    let mut objects = object_instances(&house, &palette);
    edit(&house, &mut objects);
    r.set_house(&gpu, &geo, &objects);
    let (min, max) = bounds(&geo);
    let img = render_offscreen(&gpu, &mut r, &iso_camera(min, max, SIZE), SIZE);
    (gpu, img)
}

fn bounds(geo: &HouseGeometry) -> (Vec3, Vec3) {
    geo.floors
        .iter()
        .flat_map(|f| &f.walls.mesh.positions)
        .fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(lo, hi), p| (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p))),
        )
}

fn check(name: &str, gpu: &GpuContext, img: &RgbaImage) {
    match check_snapshot(name, adapter_key(gpu), img) {
        SnapshotOutcome::Matches { fraction } => {
            eprintln!("{name}: {:.3} % of pixels differ", fraction * 100.0)
        }
        SnapshotOutcome::Updated => eprintln!("{name}: reference updated"),
        SnapshotOutcome::NoReference { path } => {
            eprintln!(
                "{name}: no reference for this adapter ({}); run with UPDATE_SNAPSHOTS=1",
                path.display()
            )
        }
        SnapshotOutcome::Differs {
            fraction,
            actual,
            diff,
        } => panic!(
            "{name}: {:.2} % of pixels differ (limit {:.0} %); see {} and {}",
            fraction * 100.0,
            MAX_DIFF_FRACTION * 100.0,
            actual.display(),
            diff.display()
        ),
    }
}

/// The scene must not be blank: some pixels are lit walls, most are background.
fn sanity(img: &RgbaImage) {
    let bg = img.get_pixel(0, 0).0;
    let lit = img
        .pixels()
        .filter(|p| p.0.iter().zip(bg.iter()).any(|(a, b)| a.abs_diff(*b) > 30))
        .count();
    let share = lit as f64 / (img.width() * img.height()) as f64;
    assert!(share > 0.03 && share < 0.9, "drawn share {share}");
}

#[test]
fn minimal_iso_800x600() {
    let (gpu, img) = render("minimal");
    sanity(&img);
    check("minimal_iso_800x600", &gpu, &img);
}

#[test]
fn bench_iso_800x600() {
    let (gpu, img) = render("bench");
    sanity(&img);
    check("bench_iso_800x600", &gpu, &img);
}

#[test]
fn compare_counts_pixels_beyond_the_channel_tolerance() {
    let a = RgbaImage::from_pixel(10, 10, image::Rgba([100, 100, 100, 255]));
    let mut b = a.clone();
    b.put_pixel(0, 0, image::Rgba([100 + CHANNEL_TOLERANCE, 100, 100, 255]));
    assert_eq!(compare(&a, &b).differing, 0);
    b.put_pixel(
        1,
        0,
        image::Rgba([100, 100 + CHANNEL_TOLERANCE + 1, 100, 255]),
    );
    b.put_pixel(2, 0, image::Rgba([0, 0, 0, 255]));
    let c = compare(&a, &b);
    assert_eq!(c.differing, 2);
    assert!(c.passes(), "2 % of 100 pixels is the limit");
    b.put_pixel(3, 0, image::Rgba([0, 0, 0, 255]));
    assert!(!compare(&a, &b).passes());
}

/// Every lamp type lit in its own colour (P2.1.2).
#[test]
fn lamps_on() {
    const COLOURS: [[f32; 4]; 4] = [
        [1.0, 0.82, 0.48, 1.0],
        [1.0, 0.1, 0.1, 1.0],
        [0.1, 1.0, 0.3, 0.8],
        [0.2, 0.4, 1.0, 1.0],
    ];
    let (gpu, img) = render_with("devices", |house, objects| {
        let lamps = house.floors[0]
            .objects
            .iter()
            .filter(|o| matches!(o.kind, floorlight_house::ObjectKind::Lamp(_)));
        for (i, lamp) in lamps.enumerate() {
            let slots = objects.slots_of(&lamp.id).unwrap().to_vec();
            for (slot, role) in slots {
                if role == floorlight_house::PartRole::Emitter {
                    objects.instances[slot as usize].emissive = COLOURS[i % COLOURS.len()];
                }
            }
        }
    });
    sanity(&img);
    check("lamps_on", &gpu, &img);
}

#[test]
fn lamps_off() {
    let (gpu, img) = render("devices");
    sanity(&img);
    check("lamps_off", &gpu, &img);
}

/// Door leaves and window sashes closed (P2.1.3): left/inward door, right/outward door,
/// window.
#[test]
fn openings_closed() {
    let (gpu, img) = render("devices");
    sanity(&img);
    check("openings_closed", &gpu, &img);
}

#[test]
fn openings_open() {
    let (gpu, img) = render_with("devices", |_, objects| {
        let leaves = objects.leaves.clone();
        assert_eq!(leaves.len(), 3, "two doors and one window have contacts");
        for leaf in leaves {
            let m = floorlight_house::leaf_model(&leaf.pivot, 1.0);
            for (slot, part) in leaf.slots {
                objects.instances[slot as usize].model = (m * part).to_cols_array_2d();
            }
        }
    });
    sanity(&img);
    check("openings_open", &gpu, &img);
}

/// P2.3.1: the cutaway from four sides (minimal house, Auto mode, pitch 45°).
#[test]
fn cutaway_four_angles() {
    use floorlight_render::slots::SlotState;
    use floorlight_render::views::{WallMode, cutaway_targets, wall_infos};
    let path = format!(
        "{}/../../examples/houses/minimal.ron",
        env!("CARGO_MANIFEST_DIR")
    );
    let house = from_ron_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let geo = build_geometry(&house).unwrap();
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, SIZE, palette);
    r.set_house(&gpu, &geo, &object_instances(&house, &palette));
    let walls = wall_infos(&house, r.slot_layout());
    let (min, max) = bounds(&geo);
    let mut cam = OrbitCamera::framing(Aabb { min, max });
    cam.pitch_deg = 45.0;
    let mut caps = Vec::new();
    for (name, yaw) in [
        ("cutaway_n", 90.0),
        ("cutaway_e", 0.0),
        ("cutaway_s", 270.0),
        ("cutaway_w", 180.0),
    ] {
        cam.yaw_deg = yaw;
        cutaway_targets(&walls, cam.eye(), WallMode::Auto, &mut caps);
        let states: Vec<(u32, SlotState)> = walls
            .iter()
            .zip(&caps)
            .map(|(w, &c)| {
                (
                    w.slot,
                    SlotState {
                        cap_z: c,
                        ..SlotState::NORMAL
                    },
                )
            })
            .collect();
        assert!(
            caps.iter().any(|&c| c < 1.0),
            "{name}: a wall faces the camera"
        );
        r.set_slot_states(&gpu, &states);
        let img = render_offscreen(&gpu, &mut r, &cam.uniform(SIZE), SIZE);
        sanity(&img);
        check(name, &gpu, &img);
    }
}

/// P2.3.2: the bench house with the upper floor active (ground dimmed) and exploded.
#[test]
fn floor_views() {
    use floorlight_render::slots::SlotState;
    use floorlight_render::views::{FloorView, PLINTH_M, floor_states, wall_infos};
    let path = format!(
        "{}/../../examples/houses/bench.ron",
        env!("CARGO_MANIFEST_DIR")
    );
    let house = from_ron_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert!(house.floors.len() >= 2);
    let geo = build_geometry(&house).unwrap();
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, SIZE, palette);
    r.set_house(&gpu, &geo, &object_instances(&house, &palette));
    let layout = r.slot_layout().clone();
    let walls = wall_infos(&house, &layout);
    let levels: Vec<(f32, f32)> = house
        .floors
        .iter()
        .map(|f| (f.elevation, f.height))
        .collect();
    let (min, mut max) = bounds(&geo);
    for (name, view, low) in [
        (
            "floors_normal_upper",
            FloorView::Normal { active: Some(1) },
            false,
        ),
        ("floors_exploded", FloorView::Exploded, true),
    ] {
        let fl = floor_states(&levels, view);
        let mut states: Vec<(u32, SlotState)> = Vec::new();
        for w in &walls {
            let f = fl[w.floor];
            states.push((
                w.slot,
                SlotState {
                    cap_z: if low { w.base_z + PLINTH_M } else { w.top_z },
                    z_offset: f.z_offset,
                    dim: f.dim,
                    visible: if f.visible { 1.0 } else { 0.0 },
                },
            ));
        }
        for (i, f) in fl.iter().enumerate() {
            states.push((
                layout.floor_slot(i),
                SlotState {
                    z_offset: f.z_offset,
                    dim: f.dim,
                    visible: if f.visible { 1.0 } else { 0.0 },
                    ..SlotState::NORMAL
                },
            ));
        }
        r.set_slot_states(&gpu, &states);
        max.z += fl.last().map_or(0.0, |f| f.z_offset);
        let img = render_offscreen(&gpu, &mut r, &iso_camera(min, max, SIZE), SIZE);
        sanity(&img);
        check(name, &gpu, &img);
    }
}

/// P4.1.4: the minimal house split into two rooms at 17 °C (west) and 27 °C (east).
#[test]
fn heatmap_temperature() {
    let mut house = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    let f = &mut house.floors[0];
    f.nodes.insert("h1".into(), (2.5, 0.0));
    f.nodes.insert("h2".into(), (2.5, 4.0));
    let mut east = f.rooms[0].clone();
    f.rooms[0].boundary = ["n1", "h1", "h2", "n4"].map(Into::into).to_vec();
    east.id = "r2".into();
    east.boundary = ["h1", "n2", "n3", "h2"].map(Into::into).to_vec();
    f.rooms.push(east);
    let geo = build_geometry(&house).unwrap();
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, SIZE, palette);
    r.set_house(&gpu, &geo, &object_instances(&house, &palette));
    let (min, max) = bounds(&geo);
    let camera = iso_camera(min, max, SIZE);
    let plain = render_offscreen(&gpu, &mut r, &camera, SIZE);
    let mut field = heat::HeatField::for_house(&house);
    let scale = heat::HeatValue::Temperature.scale();
    let fl = &house.floors[0];
    field.set_room(0, &fl.rooms[0], &fl.nodes, Some(17.0), scale);
    field.set_room(0, &fl.rooms[1], &fl.nodes, Some(27.0), scale);
    r.set_heat_field(&gpu, Some(&mut field));
    let img = render_offscreen(&gpu, &mut r, &camera, SIZE);
    // the floors are tinted: cold blue and hot red both appear
    let (mut blue, mut red) = (0, 0);
    for (a, b) in plain.pixels().zip(img.pixels()) {
        if a != b {
            let [r, _, bl, _] = b.0.map(i32::from);
            blue += u32::from(bl > r + 40);
            red += u32::from(r > bl + 40);
        }
    }
    assert!(blue > 500 && red > 500, "blue {blue}, red {red}");
    check("heatmap_temperature", &gpu, &img);
    // off again: back to the plain look
    r.set_heat_field(&gpu, None);
    let off = render_offscreen(&gpu, &mut r, &camera, SIZE);
    assert_eq!(compare(&off, &plain).differing, 0);
}

/// Sets every lamp emitter of `objects` to `colour(i)` (i = lamp index in file order).
fn light_lamps(
    house: &floorlight_house::House,
    objects: &mut SceneObjects,
    colour: impl Fn(usize) -> [f32; 4],
) {
    let lamps = house
        .floors
        .iter()
        .flat_map(|f| &f.objects)
        .filter(|o| matches!(o.kind, floorlight_house::ObjectKind::Lamp(_)));
    for (i, lamp) in lamps.enumerate() {
        let slots = objects.slots_of(&lamp.id).unwrap().to_vec();
        for (slot, role) in slots {
            if role == floorlight_house::PartRole::Emitter {
                objects.instances[slot as usize].emissive = colour(i);
            }
        }
    }
}

const WARM_WHITE: [f32; 4] = [1.0, 0.82, 0.48, 1.0];

/// Counts pixels that got brighter than in `base` (the glow is additive).
fn brighter(base: &RgbaImage, img: &RgbaImage) -> usize {
    base.pixels()
        .zip(img.pixels())
        .filter(|(a, b)| {
            let sum = |p: &image::Rgba<u8>| p.0[..3].iter().map(|&c| u32::from(c)).sum::<u32>();
            sum(b) > sum(a) + 20
        })
        .count()
}

/// P5.1.1: one lamp of each type, warm white at full brightness: billboards, floor decals,
/// the spot cone and the LED line glow.
#[test]
fn glow_lamps_on() {
    let (gpu, img) = render_with("devices", |house, objects| {
        light_lamps(house, objects, |_| WARM_WHITE)
    });
    drop(gpu);
    let (gpu, flat) = render_with("devices", |house, objects| {
        light_lamps(house, objects, |_| WARM_WHITE);
        objects.glows.clear();
    });
    sanity(&img);
    let glow = brighter(&flat, &img);
    assert!(glow > 2_000, "the glow lights up {glow} pixels");
    check("glow_lamps_on", &gpu, &img);
}

/// P5.1.1: red, green and blue lamps at 30 % brightness keep their hue.
#[test]
fn glow_colours() {
    const RGB: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let (gpu, img) = render_with("devices", |house, objects| {
        light_lamps(house, objects, |i| {
            let [r, g, b] = RGB[i % 3];
            [r, g, b, 0.3]
        })
    });
    sanity(&img);
    check("glow_colours", &gpu, &img);
}

/// P5.1.1: glows follow their floor in the exploded view (bench house, every lamp on).
#[test]
fn glow_cutaway() {
    use floorlight_render::slots::SlotState;
    use floorlight_render::views::{FloorView, PLINTH_M, floor_states, wall_infos};
    let house = from_ron_str(include_str!("../../../examples/houses/bench.ron")).unwrap();
    let geo = build_geometry(&house).unwrap();
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, SIZE, palette);
    let mut objects = object_instances(&house, &palette);
    light_lamps(&house, &mut objects, |_| WARM_WHITE);
    r.set_house(&gpu, &geo, &objects);
    let layout = r.slot_layout().clone();
    let walls = wall_infos(&house, &layout);
    let levels: Vec<(f32, f32)> = house
        .floors
        .iter()
        .map(|f| (f.elevation, f.height))
        .collect();
    let fl = floor_states(&levels, FloorView::Exploded);
    let mut states: Vec<(u32, SlotState)> = walls
        .iter()
        .map(|w| {
            let f = fl[w.floor];
            (
                w.slot,
                SlotState {
                    cap_z: w.base_z + PLINTH_M,
                    z_offset: f.z_offset,
                    dim: f.dim,
                    visible: 1.0,
                },
            )
        })
        .collect();
    for (i, f) in fl.iter().enumerate() {
        states.push((
            layout.floor_slot(i),
            SlotState {
                z_offset: f.z_offset,
                dim: f.dim,
                ..SlotState::NORMAL
            },
        ));
    }
    r.set_slot_states(&gpu, &states);
    let (min, mut max) = bounds(&geo);
    max.z += fl.last().map_or(0.0, |f| f.z_offset);
    let camera = iso_camera(min, max, SIZE);
    let img = render_offscreen(&gpu, &mut r, &camera, SIZE);
    sanity(&img);
    // hiding the upper floor removes its glows too
    let upper = layout.floor_slot(house.floors.len() - 1);
    r.set_slot_states(
        &gpu,
        &[(
            upper,
            SlotState {
                z_offset: fl.last().unwrap().z_offset,
                visible: 0.0,
                ..SlotState::NORMAL
            },
        )],
    );
    let hidden = render_offscreen(&gpu, &mut r, &camera, SIZE);
    assert!(
        brighter(&hidden, &img) > 500,
        "the upper floor's glows are gone"
    );
    check("glow_cutaway", &gpu, &img);
}
