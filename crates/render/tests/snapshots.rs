//! Headless render snapshots of the example houses (P1.6.4).

use floorlight_house::{HouseGeometry, build_geometry, from_ron_str};
use floorlight_render::offscreen::*;
use floorlight_render::*;
use glam::Vec3;
use image::RgbaImage;

const SIZE: (u32, u32) = (800, 600);

fn render(name: &str) -> (GpuContext, RgbaImage) {
    render_with(name, |_, _| {})
}

/// Renders an example house after `edit` changed the uploaded instances.
fn render_with(
    name: &str,
    edit: impl FnOnce(&floorlight_house::House, &mut SceneObjects),
) -> (GpuContext, RgbaImage) {
    let path = format!(
        "{}/../../examples/houses/{name}.ron",
        env!("CARGO_MANIFEST_DIR")
    );
    let house = from_ron_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let geo = build_geometry(&house).unwrap();
    let gpu = pollster::block_on(GpuContext::headless(GpuOptions::default())).unwrap();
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
    let gpu = pollster::block_on(GpuContext::headless(GpuOptions::default())).unwrap();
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
    let gpu = pollster::block_on(GpuContext::headless(GpuOptions::default())).unwrap();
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
