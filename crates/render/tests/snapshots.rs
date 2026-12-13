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
            for (slot, sash, part) in leaf.slots {
                let m = floorlight_house::sash_model(&leaf.pivot, 1.0, sash);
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

/// P8.9.1 (ADR 0044): one wall of a corner lowered, its neighbour high. The high wall's
/// end cap closes the cut, so the corner is not see-through.
#[test]
fn corner_low_high() {
    use floorlight_render::slots::SlotState;
    use floorlight_render::views::wall_infos;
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
    // every other wall low: each lowered wall meets a high one at its corners
    let states: Vec<(u32, SlotState)> = walls
        .iter()
        .enumerate()
        .map(|(i, w)| {
            (
                w.slot,
                SlotState {
                    cap_z: if i % 2 == 0 { 0.12 } else { 1.0 },
                    ..SlotState::NORMAL
                },
            )
        })
        .collect();
    r.set_slot_states(&gpu, &states);
    let (min, max) = bounds(&geo);
    let mut cam = OrbitCamera::framing(Aabb { min, max });
    cam.pitch_deg = 35.0;
    cam.yaw_deg = 225.0;
    let img = render_offscreen(&gpu, &mut r, &cam.uniform(SIZE), SIZE);
    sanity(&img);
    check("corner_low_high", &gpu, &img);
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

/// P4.1.4, P8.9.5 (owner's choice A1 after the halftone): the minimal house split into
/// two rooms at 17 °C (west) and 27 °C (east). The floors get faint diagonal hairlines in
/// the ramp colour, denser the warmer; nothing else.
#[test]
fn heat_hatch_two_rooms() {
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
    // cold blue and warm red lines both appear (by the colour change, as the plain floor
    // is bluish already); the warm room's lines are denser, so more of it is tinted
    let (mut blue, mut red, mut strongest) = (0, 0, 0);
    for (a, b) in plain.pixels().zip(img.pixels()) {
        let [ar, ag, ab, _] = a.0.map(i32::from);
        let [br, bg, bb, _] = b.0.map(i32::from);
        let (dr, db) = (br - ar, bb - ab);
        blue += u32::from(db > dr + 12);
        red += u32::from(dr > db + 12);
        strongest = strongest.max(dr.abs().max(db.abs()).max((bg - ag).abs()));
    }
    assert!(blue > 100 && red > 100, "blue {blue}, red {red}");
    assert!(
        red as f32 > 1.3 * blue as f32,
        "warm lines are denser: blue {blue}, red {red}"
    );
    // subtle: no pixel changes by much (the halftone dots changed some by ~170)
    assert!(
        strongest < 90,
        "too strong: a channel changed by {strongest}"
    );
    check("heat_hatch_two_rooms", &gpu, &img);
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
            floorlight_render::slots::SlotState {
                z_offset: f.z_offset,
                dim: f.dim,
                ..floorlight_render::slots::SlotState::NORMAL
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
            floorlight_render::slots::SlotState {
                z_offset: fl.last().unwrap().z_offset,
                visible: 0.0,
                ..floorlight_render::slots::SlotState::NORMAL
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

/// Two rooms (west 0–4 m, east 4–8 m, 5 m deep) with one south window in the east room and
/// one west window in the west room (P5.2.2).
const SUN_HOUSE: &str = r#"House(
    schema: 1,
    name: "Sun",
    north_deg: 0.0,
    units: Metric,
    floors: [
        Floor(
            id: "eg",
            name: "Ground floor",
            elevation: 0.0,
            height: 2.6,
            nodes: {
                "n1": (0.0, 0.0), "n2": (4.0, 0.0), "n3": (8.0, 0.0),
                "n4": (8.0, 5.0), "n5": (4.0, 5.0), "n6": (0.0, 5.0),
            },
            walls: [
                Wall(id: "s1", from: "n1", to: "n2", thickness: 0.24, openings: []),
                Wall(id: "s2", from: "n2", to: "n3", thickness: 0.24, openings: [
                    Opening(id: "south", kind: Window, offset: 1.4, width: 1.2, sill: 0.9, height: 1.2, hinge: Left, swing: Inward),
                ]),
                Wall(id: "e", from: "n3", to: "n4", thickness: 0.24, openings: []),
                Wall(id: "n_e", from: "n4", to: "n5", thickness: 0.24, openings: []),
                Wall(id: "n_w", from: "n5", to: "n6", thickness: 0.24, openings: []),
                Wall(id: "w", from: "n6", to: "n1", thickness: 0.24, openings: [
                    Opening(id: "west", kind: Window, offset: 1.5, width: 1.2, sill: 0.9, height: 1.2, hinge: Left, swing: Inward),
                ]),
                Wall(id: "mid", from: "n2", to: "n5", thickness: 0.12, openings: []),
            ],
            rooms: [
                Room(id: "west", name: "West", boundary: ["n1", "n2", "n5", "n6"]),
                Room(id: "east", name: "East", boundary: ["n2", "n3", "n4", "n5"]),
            ],
            objects: [],
        ),
    ],
)"#;

/// Where light through a window point `w` lands on the floor (z 0) for sun direction `d`.
fn floor_hit(w: Vec3, d: Vec3) -> Vec3 {
    w - d * (w.z / d.z)
}

/// The mean brightness (r + g + b) of the 5 × 5 pixels around world point `p`.
fn brightness_at(img: &RgbaImage, cam: &CameraUniform, p: Vec3) -> u32 {
    let ndc = glam::Mat4::from_cols_array_2d(&cam.view_proj).project_point3(p);
    let x = ((ndc.x * 0.5 + 0.5) * img.width() as f32) as i64;
    let y = ((0.5 - ndc.y * 0.5) * img.height() as f32) as i64;
    let mut sum = 0;
    for dy in -2..=2 {
        for dx in -2..=2 {
            let px = img.get_pixel((x + dx) as u32, (y + dy) as u32).0;
            sum += u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2]);
        }
    }
    sum / 25
}

/// P5.2.2: the sun at four times of day. The patch behind the lit window is asserted in
/// code, so a regenerated snapshot cannot hide a regression.
#[test]
fn sun_times_of_day() {
    let house = from_ron_str(SUN_HOUSE).unwrap();
    let geo = build_geometry(&house).unwrap();
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, SIZE, palette);
    r.set_house(&gpu, &geo, &object_instances(&house, &palette));
    // from the north and above: the south half of both floors is in view
    let eye = Vec3::new(4.0, 11.0, 13.0);
    let cam = CameraUniform::new(
        look_at_view_proj(
            eye,
            Vec3::new(4.0, 2.0, 0.0),
            45f32.to_radians(),
            800.0 / 600.0,
            0.1,
            100.0,
        ),
        eye,
        SIZE,
    );
    let south = Vec3::new(6.0, 0.0, 1.2);
    let west = Vec3::new(0.0, 2.9, 1.2);
    let (east_dark, west_dark) = (Vec3::new(7.3, 3.0, 0.0), Vec3::new(1.0, 1.0, 0.0));
    let sun = |az: f32, el: f32| floorlight_protocol::SunState {
        azimuth_deg: az,
        elevation_deg: el,
        day: el > 0.0,
    };
    for (name, s, window, dark) in [
        ("sun_morning", sun(120.0, 35.0), Some(south), east_dark),
        ("sun_noon", sun(180.0, 60.0), Some(south), east_dark),
        ("sun_evening", sun(270.0, 20.0), Some(west), west_dark),
        ("sun_night", sun(300.0, -10.0), None, west_dark),
    ] {
        let dir = sun_direction(&s, house.north_deg);
        r.set_sun(&gpu, Some(dir), s.day);
        let img = render_offscreen(&gpu, &mut r, &cam, SIZE);
        sanity(&img);
        let base = brightness_at(&img, &cam, dark);
        match window {
            Some(w) => {
                let hit = floor_hit(w, dir);
                let lit = brightness_at(&img, &cam, hit);
                assert!(
                    lit > base + 40,
                    "{name}: patch at {hit} {lit} vs shadow {base}"
                );
                // the other window's room stays dark
                let other = if w == south { west_dark } else { east_dark };
                let o = brightness_at(&img, &cam, other);
                assert!(o + 40 < lit, "{name}: {other} is lit too ({o})");
            }
            None => {
                let o = brightness_at(
                    &img,
                    &cam,
                    floor_hit(south, sun_direction(&sun(180.0, 60.0), 0.0)),
                );
                assert!(
                    o.abs_diff(base) < 15,
                    "{name}: flat night ambient ({o} vs {base})"
                );
            }
        }
        check(name, &gpu, &img);
    }
    assert_eq!(r.shadow_renders(), 3, "no shadow pass at night");
}

/// A built-in theme file's render colours (`key = "#rrggbb"` lines, sRGB → linear).
fn theme_palette(toml: &str) -> Palette {
    let lin = |c: u8| {
        let c = f32::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let get = |key: &str| {
        let line = toml
            .lines()
            .find(|l| l.split('=').next().map(str::trim) == Some(key))
            .unwrap();
        let hex = line.split('"').nth(1).unwrap().trim_start_matches('#');
        let b = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
        [lin(b(0)), lin(b(2)), lin(b(4)), 1.0]
    };
    Palette {
        background: get("background"),
        wall: get("wall"),
        floor: get("floor"),
        block: get("block"),
        edge: get("edge"),
        emissive_off: [0.0; 4],
        glow: get("glow"),
        outdoor_floor: get("outdoor_floor"),
        edge_glow: toml
            .lines()
            .find_map(|l| l.trim().strip_prefix("edge_glow"))
            .and_then(|v| v.trim().strip_prefix('=')?.trim().parse().ok())
            .unwrap_or(0.0),
    }
}

/// P5.3.1: the devices house in both built-in themes, lamps on and an afternoon sun.
#[test]
fn themes_dark_and_light() {
    let house = from_ron_str(include_str!("../../../examples/houses/devices.ron")).unwrap();
    let geo = build_geometry(&house).unwrap();
    let gpu = common::gpu();
    for (name, palette) in [
        (
            "theme_dark_house",
            theme_palette(include_str!("../../app/themes/obsidian.toml")),
        ),
        (
            "theme_light_house",
            theme_palette(include_str!("../../app/themes/papier.toml")),
        ),
    ] {
        let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, SIZE, palette);
        let mut objects = object_instances(&house, &palette);
        light_lamps(&house, &mut objects, |_| WARM_WHITE);
        r.set_house(&gpu, &geo, &objects);
        let sun = floorlight_protocol::SunState {
            azimuth_deg: 200.0,
            elevation_deg: 35.0,
            day: true,
        };
        r.set_sun(&gpu, Some(sun_direction(&sun, house.north_deg)), true);
        let (min, max) = bounds(&geo);
        let img = render_offscreen(&gpu, &mut r, &iso_camera(min, max, SIZE), SIZE);
        sanity(&img);
        let bg = img.get_pixel(0, 0).0;
        let bright = u32::from(bg[0]) + u32::from(bg[1]) + u32::from(bg[2]);
        if name.contains("light") {
            assert!(bright > 600, "white paper: {bg:?}");
        } else {
            assert!(bright < 150, "dark blue: {bg:?}");
        }
        check(name, &gpu, &img);
    }
}

/// P7.6.1: the minimal house under a gable roof; with the roof slot hidden (cutaway, walls
/// low, exploded) the picture is the roof-less house again.
#[test]
fn gable_roof() {
    let mut house = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    house.floors[0].roof = Some(floorlight_house::Roof {
        kind: floorlight_house::RoofKind::Gable {
            ridge_deg: 0.0,
            pitch_deg: 35.0,
        },
        overhang: 0.4,
    });
    let geo = build_geometry(&house).unwrap();
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, SIZE, palette);
    r.set_house(&gpu, &geo, &object_instances(&house, &palette));
    let (min, max) = geo
        .floors
        .iter()
        .flat_map(|f| {
            f.walls
                .mesh
                .positions
                .iter()
                .chain(&f.meshes.roof.positions)
        })
        .fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(lo, hi), p| (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p))),
        );
    let camera = iso_camera(min, max, SIZE);
    let roofed = render_offscreen(&gpu, &mut r, &camera, SIZE);
    sanity(&roofed);
    check("gable_roof", &gpu, &roofed);
    let roof = r.slot_layout().roof_slot(0);
    r.set_slot_states(
        &gpu,
        &[(
            roof,
            floorlight_render::slots::SlotState {
                visible: 0.0,
                ..floorlight_render::slots::SlotState::NORMAL
            },
        )],
    );
    let open = render_offscreen(&gpu, &mut r, &camera, SIZE);
    // the roof hides the room: hiding it changes a good share of the picture
    let changed = roofed
        .pixels()
        .zip(open.pixels())
        .filter(|(a, b)| a != b)
        .count();
    let share = changed as f64 / f64::from(SIZE.0 * SIZE.1);
    assert!(share > 0.02, "hiding the roof changed {share}");
    // and the result matches the same house without a roof
    house.floors[0].roof = None;
    let plain_geo = build_geometry(&house).unwrap();
    r.set_house(&gpu, &plain_geo, &object_instances(&house, &palette));
    let plain = render_offscreen(&gpu, &mut r, &camera, SIZE);
    let c = compare(&plain, &open);
    assert!(c.passes(), "{} of {} pixels differ", c.differing, c.total);
}

fn readback_tex(gpu: &GpuContext, tex: &wgpu::Texture, size: (u32, u32)) -> RgbaImage {
    let row = size.0 * 4;
    let padded =
        row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("blur readback"),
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
    let mut pixels = Vec::with_capacity((row * size.1) as usize);
    for y in 0..size.1 as usize {
        let start = y * padded as usize;
        pixels.extend_from_slice(&data[start..start + row as usize]);
    }
    drop(data);
    buf.unmap();
    RgbaImage::from_raw(size.0, size.1, pixels).unwrap()
}

/// P8.2.2: bench house with a blurred glass panel composited over its left third using the
/// dual-Kawase ¼-size backdrop texture.
#[test]
fn glass_blur_bench_house() {
    let house = from_ron_str(include_str!("../../../examples/houses/bench.ron")).unwrap();
    let geo = build_geometry(&house).unwrap();
    let gpu = common::gpu();
    let palette = theme_palette(include_str!("../../app/themes/obsidian.toml"));
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, SIZE, palette);
    r.set_quality(&gpu, QualitySettings::of(Quality::High));
    let mut objects = object_instances(&house, &palette);
    light_lamps(&house, &mut objects, |_| WARM_WHITE);
    r.set_house(&gpu, &geo, &objects);
    let (min, max) = bounds(&geo);
    let sharp = render_offscreen(&gpu, &mut r, &iso_camera(min, max, SIZE), SIZE);
    // the glass panel's region (window px) asks for the blur under it (preview 5)
    let (px0, py0, px1, py1) = (180u32, 80u32, 460u32, 520u32);
    let mut regions = BlurRegions::default();
    regions.push([px0 as f32, py0 as f32, px1 as f32, py1 as f32]);
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    assert!(r.blur_backdrop(&mut enc, &regions));
    gpu.queue.submit([enc.finish()]);
    assert_eq!(r.blur_runs(), 1);
    let blur_size = r.backdrop_size().expect("backdrop enabled at High");
    let blurred = readback_tex(&gpu, r.backdrop_texture().unwrap(), blur_size);

    // Composite a simulated glass panel over the centre-left of the sharp bench house
    // (mirroring `ds::surfaces::glass::paint_glass`: blurred backdrop + 55 % dark glass tint).
    let mut img = sharp.clone();
    let tint = [17.0f32, 17.0, 19.0];
    let alpha = 0.55f32;
    let mut sharp_grad = 0u64;
    let mut blur_grad = 0u64;
    for y in py0..py1 {
        for x in px0..px1 {
            let u = (x as f32 + 0.5) / SIZE.0 as f32 * blur_size.0 as f32 - 0.5;
            let v = (y as f32 + 0.5) / SIZE.1 as f32 * blur_size.1 as f32 - 0.5;
            let x0 = (u.floor().max(0.0) as u32).min(blur_size.0 - 1);
            let y0 = (v.floor().max(0.0) as u32).min(blur_size.1 - 1);
            let x1 = (x0 + 1).min(blur_size.0 - 1);
            let y1 = (y0 + 1).min(blur_size.1 - 1);
            let fx = (u - u.floor()).clamp(0.0, 1.0);
            let fy = (v - v.floor()).clamp(0.0, 1.0);
            let p00 = blurred.get_pixel(x0, y0).0;
            let p10 = blurred.get_pixel(x1, y0).0;
            let p01 = blurred.get_pixel(x0, y1).0;
            let p11 = blurred.get_pixel(x1, y1).0;
            let mut out = [0u8; 4];
            for c in 0..3 {
                let top = f32::from(p00[c]) * (1.0 - fx) + f32::from(p10[c]) * fx;
                let bot = f32::from(p01[c]) * (1.0 - fx) + f32::from(p11[c]) * fx;
                let b = top * (1.0 - fy) + bot * fy;
                out[c] = (b * (1.0 - alpha) + tint[c] * alpha).round() as u8;
            }
            out[3] = 255;
            if x == px0 || x + 1 == px1 || y == py0 || y + 1 == py1 {
                out = [55, 55, 62, 255];
            }
            img.put_pixel(x, y, image::Rgba(out));
            if x > px0 + 1 && x + 2 < px1 {
                let s0 = sharp.get_pixel(x, y).0;
                let s1 = sharp.get_pixel(x - 1, y).0;
                let b0 = img.get_pixel(x, y).0;
                let b1 = img.get_pixel(x - 1, y).0;
                for c in 0..3 {
                    sharp_grad += u64::from(s0[c].abs_diff(s1[c]));
                    blur_grad += u64::from(b0[c].abs_diff(b1[c]));
                }
            }
        }
    }
    assert!(
        blur_grad * 3 < sharp_grad,
        "glass panel must visibly blur edges ({blur_grad} vs {sharp_grad})"
    );
    check("glass_blur_bench_house", &gpu, &img);
}

/// ADR 0045 (P8.9.6): Ultra on the demo house: supersampled, ambient occlusion, soft
/// shadows and smooth edges. The AO darkens the scene against Ultra without it; the
/// reference is
/// Metal only (lavapipe renders it too, but slowly).
#[test]
fn ultra_demo() {
    // the furnished ground floor, open from above
    let mut house = from_ron_str(include_str!("../../app/assets/demo.house.ron")).unwrap();
    house.floors.truncate(1);
    let geo = build_geometry(&house).unwrap();
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, SIZE, palette);
    r.set_house(&gpu, &geo, &object_instances(&house, &palette));
    let roof = r.slot_layout().roof_slot(0);
    r.set_slot_states(
        &gpu,
        &[(
            roof,
            floorlight_render::slots::SlotState {
                visible: 0.0,
                ..floorlight_render::slots::SlotState::NORMAL
            },
        )],
    );
    let (min, max) = bounds(&geo);
    let camera = iso_camera(min, max, SIZE);
    // Ultra without its AO, to see what the AO alone does
    let mut no_ao = QualitySettings::of(Quality::Ultra);
    no_ao.ssao = false;
    r.set_quality(&gpu, no_ao);
    assert_eq!(r.ssao_runs(), None, "no SSAO");
    let without = render_offscreen(&gpu, &mut r, &camera, SIZE);
    r.set_quality(&gpu, QualitySettings::of(Quality::Ultra));
    let ultra = render_offscreen(&gpu, &mut r, &camera, SIZE);
    assert_eq!(r.ssao_runs(), Some(1));
    assert_eq!(r.render_size(), (1200, 900), "supersampled 1.5×");
    assert_eq!((ultra.width(), ultra.height()), SIZE);
    let luma = |img: &RgbaImage| -> f64 {
        img.pixels()
            .map(|p| f64::from(p.0[0]) + f64::from(p.0[1]) + f64::from(p.0[2]))
            .sum::<f64>()
            / img.pixels().len() as f64
    };
    assert!(
        luma(&ultra) < luma(&without) - 0.5,
        "AO darkens: without {:.2}, with {:.2}",
        luma(&without),
        luma(&ultra)
    );
    check("ultra_demo", &gpu, &ultra);
}

/// L3 (ADR 0052): contact shadows at High: the half-resolution SSAO darkens the wall feet
/// and the floor under the furniture against High without it; Medium has none.
#[test]
fn contact_shadows_at_high() {
    let mut house = from_ron_str(include_str!("../../app/assets/demo.house.ron")).unwrap();
    house.floors.truncate(1);
    let geo = build_geometry(&house).unwrap();
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, SIZE, palette);
    r.set_house(&gpu, &geo, &object_instances(&house, &palette));
    let roof = r.slot_layout().roof_slot(0);
    r.set_slot_states(
        &gpu,
        &[(
            roof,
            floorlight_render::slots::SlotState {
                visible: 0.0,
                ..floorlight_render::slots::SlotState::NORMAL
            },
        )],
    );
    let (min, max) = bounds(&geo);
    let camera = iso_camera(min, max, SIZE);
    r.set_quality(&gpu, QualitySettings::of(Quality::Medium));
    assert_eq!(r.ssao_runs(), None, "no contact shadows at Medium");
    let mut no_ao = QualitySettings::of(Quality::High);
    no_ao.ssao = false;
    r.set_quality(&gpu, no_ao);
    let without = render_offscreen(&gpu, &mut r, &camera, SIZE);
    r.set_quality(&gpu, QualitySettings::of(Quality::High));
    let high = render_offscreen(&gpu, &mut r, &camera, SIZE);
    assert_eq!(r.ssao_runs(), Some(1));
    assert_eq!(r.render_size(), SIZE, "no supersampling at High");
    let darker = without
        .pixels()
        .zip(high.pixels())
        .filter(|(a, b)| {
            let sum = |p: &image::Rgba<u8>| p.0[..3].iter().map(|&c| u32::from(c)).sum::<u32>();
            sum(b) + 6 < sum(a)
        })
        .count();
    let brighter = brighter(&without, &high);
    assert!(darker > 2000, "AO darkens the contacts: {darker} px");
    assert_eq!(brighter, 0, "AO never brightens");
    check("contact_shadows_high", &gpu, &high);
}

/// P8.10.2, P8.10.4: the catalogue objects of each group in a row, drawn through the mesh
/// atlas (no walls, so nothing hides them).
#[test]
fn catalogue_objects_per_group() {
    use floorlight_house::presets::{Group, catalogue};
    let path = format!(
        "{}/../../examples/houses/minimal.ron",
        env!("CARGO_MANIFEST_DIR")
    );
    let base = from_ron_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let template = base.floors[0].objects[1].clone();
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    for group in Group::CATALOGUE {
        let mut house = base.clone();
        let f = &mut house.floors[0];
        f.walls.clear();
        f.objects.clear();
        // rows of at most six objects, front to back
        let (mut x, mut y, mut depth) = (0.0, 0.0, 0.0f32);
        for (i, p) in catalogue().filter(|p| p.group == *group).enumerate() {
            if i > 0 && i % 6 == 0 {
                (x, y) = (0.0, y + depth + 0.4);
                depth = 0.0;
            }
            let (w, d, h) = p.default_size;
            let mut o = template.clone();
            o.id = p.id.into();
            o.kind = floorlight_house::ObjectKind::Preset(p.id.into());
            o.pos = (x + w / 2.0, y + d / 2.0, 0.0);
            o.size = (w, d, h);
            x += w + (w * 0.4).clamp(0.05, 0.4);
            depth = depth.max(d);
            f.objects.push(o);
        }
        let geo = build_geometry(&house).unwrap();
        let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, SIZE, palette);
        r.set_house(&gpu, &geo, &object_instances(&house, &palette));
        let (min, max) = house.floors[0].objects.iter().fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(lo, hi), o| {
                let (c, s) = (Vec3::from(o.pos), Vec3::from(o.size));
                (
                    lo.min(c - Vec3::new(s.x / 2.0, s.y / 2.0, 0.0)),
                    hi.max(c + Vec3::new(s.x / 2.0, s.y / 2.0, s.z)),
                )
            },
        );
        let mut cam = OrbitCamera::framing(Aabb { min, max });
        cam.pitch_deg = 30.0;
        cam.yaw_deg = 70.0;
        cam.distance *= 0.75;
        let img = render_offscreen(&gpu, &mut r, &cam.uniform(SIZE), SIZE);
        let bg = img.get_pixel(0, 0).0;
        let drawn = img
            .pixels()
            .filter(|p| p.0.iter().zip(bg.iter()).any(|(a, b)| a.abs_diff(*b) > 30))
            .count();
        assert!(drawn > 2000, "{group:?}: {drawn} pixels drawn");
        check(&format!("objects_{}", group.key()), &gpu, &img);
    }
}

/// P9.2 (ADR 0051): the minimal house with a terrace in front of its door, in Obsidian.
/// The terrace is an outdoor room without walls: its slab takes the theme's `outdoor_floor` (a greener
/// ground tone than the room's floor), and the heatmap covers it like a room.
#[test]
fn outdoor_terrace() {
    let mut house = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    let f = &mut house.floors[0];
    f.nodes.insert("t1".into(), (5.0, -2.5));
    f.nodes.insert("t2".into(), (0.0, -2.5));
    let mut terrace = f.rooms[0].clone();
    terrace.id = "terrace".into();
    terrace.name = "Terrace".into();
    terrace.boundary = ["t2", "t1", "n2", "n1"].map(Into::into).to_vec();
    f.rooms.push(terrace);
    let gpu = common::gpu();
    let palette = theme_palette(include_str!("../../app/themes/obsidian.toml"));
    let render = |house: &floorlight_house::House| {
        let geo = build_geometry(house).unwrap();
        let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, SIZE, palette);
        r.set_house(&gpu, &geo, &object_instances(house, &palette));
        let (lo, hi) = geo.floors[0]
            .walls
            .mesh
            .positions
            .iter()
            .chain(&geo.floors[0].meshes.floor.positions)
            .fold(
                (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
                |(lo, hi), p| (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p))),
            );
        let camera = iso_camera(lo, hi, SIZE);
        (render_offscreen(&gpu, &mut r, &camera, SIZE), r, camera)
    };
    let (indoor, _, _) = render(&house);
    house.floors[0].rooms[1].outdoor = true;
    let (img, mut r, camera) = render(&house);
    sanity(&img);
    // the terrace pixels turn greener; nothing gets redder
    let greener = indoor
        .pixels()
        .zip(img.pixels())
        .filter(|(a, b)| {
            let [ar, ag, ab, _] = a.0.map(i32::from);
            let [br, bg, bb, _] = b.0.map(i32::from);
            (bg - ag) - ((br - ar) + (bb - ab)) / 2 > 2
        })
        .count();
    assert!(greener > 2000, "greener pixels: {greener}");
    check("outdoor_terrace", &gpu, &img);
    // the heatmap tints the terrace too
    let mut field = heat::HeatField::for_house(&house);
    let scale = heat::HeatValue::Temperature.scale();
    let fl = &house.floors[0];
    field.set_room(0, &fl.rooms[1], &fl.nodes, Some(27.0), scale);
    r.set_heat_field(&gpu, Some(&mut field));
    let hot = render_offscreen(&gpu, &mut r, &camera, SIZE);
    assert!(
        compare(&hot, &img).differing > 100,
        "the terrace is hatched"
    );
}

/// F7: a double casement window with a contact: two sash frames and the centre mullion;
/// open, the sashes turn inward to the left and the right.
#[test]
fn double_window_open() {
    let mut house = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    let w = &mut house.floors[0].walls[1].openings[0];
    w.kind = floorlight_house::OpeningKind::DoubleWindow;
    w.width = 1.4;
    w.contact = Some(floorlight_house::Entity("binary_sensor.window".into()));
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let geo = build_geometry(&house).unwrap();
    let mut objects = object_instances(&house, &palette);
    let leaf = objects.leaves[0].clone();
    assert_eq!(
        leaf.slots.len(),
        9,
        "two frames of four bars and the mullion"
    );
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, SIZE, palette);
    r.set_house(&gpu, &geo, &objects);
    let (min, max) = bounds(&geo);
    let camera = iso_camera(min, max, SIZE);
    let closed = render_offscreen(&gpu, &mut r, &camera, SIZE);
    for (slot, sash, part) in leaf.slots {
        let m = floorlight_house::sash_model(&leaf.pivot, 1.0, sash);
        objects.instances[slot as usize].model = (m * part).to_cols_array_2d();
    }
    r.set_house(&gpu, &geo, &objects);
    let open = render_offscreen(&gpu, &mut r, &camera, SIZE);
    sanity(&open);
    assert!(compare(&open, &closed).differing > 200, "the sashes moved");
    check("double_window_open", &gpu, &open);
}

/// L2 (ADR 0052): a ceiling lamp lights its own room, by night and by day; the
/// neighbour room stays as it was, except for a small spill through the open door. The
/// light follows the lamp's state. Asserted in code, so a regenerated snapshot cannot hide
/// a light that leaks through a wall.
#[test]
fn lamp_light_stays_in_its_room() {
    let house = from_ron_str(include_str!("../../house/tests/fixtures/two_rooms.ron")).unwrap();
    let geo = build_geometry(&house).unwrap();
    let gpu = common::gpu();
    let palette = Palette::blueprint_dark_placeholder();
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, SIZE, palette);
    let objects = object_instances(&house, &palette);
    r.set_house(&gpu, &geo, &objects);
    let eye = Vec3::new(4.0, -5.0, 10.0);
    let cam = CameraUniform::new(
        look_at_view_proj(
            eye,
            Vec3::new(4.0, 2.5, 0.0),
            45f32.to_radians(),
            800.0 / 600.0,
            0.1,
            100.0,
        ),
        eye,
        SIZE,
    );
    let sun = |el: f32| floorlight_protocol::SunState {
        azimuth_deg: 200.0,
        elevation_deg: el,
        day: el > 0.0,
    };
    let lamp = objects.slots_of(&"ceiling".into()).unwrap().to_vec();
    let set_lamp = |r: &mut Renderer, emissive: [f32; 4]| {
        let changes: Vec<_> = lamp
            .iter()
            .filter(|(_, role)| *role == floorlight_house::PartRole::Emitter)
            .map(|&(slot, _)| {
                (
                    slot,
                    BlockInstance {
                        emissive,
                        ..r.instance(slot)
                    },
                )
            })
            .collect();
        r.update_instances(&gpu, &changes);
    };
    // west floor away from the glow decal, east floor near the door and far from it (all
    // in view over the south wall)
    let (west, near_door, far_east) = (
        Vec3::new(0.5, 4.4, 0.0),
        Vec3::new(4.45, 3.65, 0.0),
        Vec3::new(7.3, 2.6, 0.0),
    );
    for (name, el) in [("lamp_light_night", -20.0), ("lamp_light_day", 45.0)] {
        let s = sun(el);
        r.set_sun(&gpu, Some(sun_direction(&s, house.north_deg)), s.day);
        set_lamp(&mut r, [0.0; 4]);
        assert_eq!(r.lamp_lights_active(), 0);
        let off = render_offscreen(&gpu, &mut r, &cam, SIZE);
        set_lamp(&mut r, WARM_WHITE);
        assert_eq!(r.lamp_lights_active(), 2, "the lamp and its door spill");
        let on = render_offscreen(&gpu, &mut r, &cam, SIZE);
        sanity(&on);
        let at = |img: &RgbaImage, p| brightness_at(img, &cam, p);
        eprintln!(
            "{name}: west {} → {}, door {} → {}, east {} → {}",
            at(&off, west),
            at(&on, west),
            at(&off, near_door),
            at(&on, near_door),
            at(&off, far_east),
            at(&on, far_east)
        );
        assert!(
            at(&on, west) > at(&off, west) + 20,
            "{name}: the room is lit"
        );
        assert!(
            at(&on, near_door) > at(&off, near_door),
            "{name}: a spill through the door"
        );
        assert!(
            at(&on, far_east).abs_diff(at(&off, far_east)) <= 1,
            "{name}: the wall stops the light"
        );
        if el < 0.0 {
            check("lamp_light_off_night", &gpu, &off);
        }
        check(&format!("{name}_on"), &gpu, &on);
    }
}

/// Themes v3 (P10.4.3, ADR 0056): the devices house in Neon at Ultra, with the edge glow.
/// The reference is Metal only; elsewhere it reports.
#[test]
fn neon_glow_ultra() {
    let house = from_ron_str(include_str!("../../../examples/houses/devices.ron")).unwrap();
    let geo = build_geometry(&house).unwrap();
    let gpu = common::gpu();
    let palette = theme_palette(include_str!("../../app/themes/neon.toml"));
    assert!(palette.edge_glow > 0.0);
    let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, SIZE, palette);
    let mut objects = object_instances(&house, &palette);
    light_lamps(&house, &mut objects, |_| WARM_WHITE);
    r.set_house(&gpu, &geo, &objects);
    r.set_quality(&gpu, QualitySettings::of(Quality::Ultra));
    let (min, max) = bounds(&geo);
    let img = render_offscreen(&gpu, &mut r, &iso_camera(min, max, SIZE), SIZE);
    sanity(&img);
    assert!(r.edge_glow_drawn());
    check("neon_glow_ultra", &gpu, &img);
}

/// The neon plan look (ADR 0077): the devices house at night with lamps on, in Neon and in
/// Mono Dark at the phones' Mobile level, where the halo, the dark bodies and the bright
/// pools must show without the Ultra glow. The references are Metal only; elsewhere it
/// reports.
#[test]
fn neon_plan_mobile() {
    let house = from_ron_str(include_str!("../../../examples/houses/devices.ron")).unwrap();
    let geo = build_geometry(&house).unwrap();
    let gpu = common::gpu();
    for (name, toml) in [
        (
            "neon_plan_mobile",
            include_str!("../../app/themes/neon.toml"),
        ),
        (
            "mono_dark_plan_mobile",
            include_str!("../../app/themes/mono-dark.toml"),
        ),
    ] {
        let palette = theme_palette(toml);
        assert!(palette.edge_glow > 0.0, "{name}: a glowing theme");
        let mut r = Renderer::new(&gpu, OFFSCREEN_FORMAT, SIZE, palette);
        let mut objects = object_instances(&house, &palette);
        light_lamps(&house, &mut objects, |_| WARM_WHITE);
        r.set_house(&gpu, &geo, &objects);
        r.set_quality(&gpu, QualitySettings::of(Quality::Mobile));
        let (min, max) = bounds(&geo);
        let img = render_offscreen(&gpu, &mut r, &iso_camera(min, max, SIZE), SIZE);
        sanity(&img);
        assert!(r.edge_halo() > 0.0, "{name}: the halo is on");
        assert!(!r.edge_glow_drawn(), "{name}: no wide glow below Ultra");
        check(name, &gpu, &img);
    }
}
