//! Roofs (P7.6.1): model, validation, edit command and geometry.

use floorlight_house::edit::{EditCommand, EditStack};
use floorlight_house::*;
use glam::Vec3;

/// A 10 × 8 m box (outer faces) of 0.2 m walls on a 2.5 m floor at elevation 0.
fn house(roof: Option<Roof>) -> House {
    let text = r#"House(schema: 1, name: "Box", north_deg: 0.0, floors: [Floor(id: "eg", name: "eg", elevation: 0.0, height: 2.5,
        nodes: {"a": (0.1, 0.1), "b": (9.9, 0.1), "c": (9.9, 7.9), "d": (0.1, 7.9)},
        walls: [
          Wall(id: "ab", from: "a", to: "b", thickness: 0.2),
          Wall(id: "bc", from: "b", to: "c", thickness: 0.2),
          Wall(id: "cd", from: "c", to: "d", thickness: 0.2),
          Wall(id: "da", from: "d", to: "a", thickness: 0.2),
        ],
        rooms: [Room(id: "r1", name: "Room", boundary: ["a", "b", "c", "d"])])])"#;
    let mut h = from_ron_str(text).unwrap();
    h.floors[0].roof = roof;
    h
}

fn gable(ridge_deg: f32, pitch_deg: f32, overhang: f32) -> Roof {
    Roof {
        kind: RoofKind::Gable {
            ridge_deg,
            pitch_deg,
        },
        overhang,
    }
}

fn flat(thickness: f32, overhang: f32) -> Roof {
    Roof {
        kind: RoofKind::Flat { thickness },
        overhang,
    }
}

fn bounds(m: &Mesh) -> (Vec3, Vec3) {
    m.positions.iter().fold(
        (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
        |(lo, hi), p| (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p))),
    )
}

/// Area of the triangles facing up (normal z > 0.5).
fn top_area(m: &Mesh) -> f32 {
    m.indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|t| m.normals[t[0] as usize][2] > 0.5)
        .map(|t| {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(m.positions[i as usize]));
            (b - a).cross(c - a).length() / 2.0
        })
        .sum()
}

#[test]
fn gable_roof_ridge_height() {
    // ridge along x: the width across it is 8 m
    let h = house(Some(gable(0.0, 30.0, 0.0)));
    let geo = build_geometry(&h).unwrap();
    let roof = &geo.floors[0].meshes.roof;
    assert!(!roof.is_empty());
    let (lo, hi) = bounds(roof);
    let eaves = 2.5;
    assert!((hi.z - eaves - 2.309).abs() < 1e-3, "ridge at {}", hi.z);
    assert!((lo.z - eaves).abs() < 1e-3, "eaves at {}", lo.z);
    assert!((lo.x - 0.0).abs() < 1e-3 && (hi.x - 10.0).abs() < 1e-3);
    assert!((lo.y - 0.0).abs() < 1e-3 && (hi.y - 8.0).abs() < 1e-3);
    // rotated by 90°: the width across the ridge is 10 m
    let h = house(Some(gable(90.0, 30.0, 0.0)));
    let roof = &build_geometry(&h).unwrap().floors[0].meshes.roof;
    let (_, hi) = bounds(roof);
    assert!((hi.z - eaves - 5.0 * 30f32.to_radians().tan()).abs() < 1e-3);
    // every vertex is tagged as roof
    assert!(roof.wall_index.iter().all(|&t| t == ROOF_TAG));
}

#[test]
fn gable_overhang_extends_the_slopes() {
    let h = house(Some(gable(0.0, 30.0, 0.5)));
    let roof = &build_geometry(&h).unwrap().floors[0].meshes.roof;
    let (lo, hi) = bounds(roof);
    assert!((lo.x + 0.5).abs() < 1e-3 && (hi.x - 10.5).abs() < 1e-3);
    assert!((lo.y + 0.5).abs() < 1e-3 && (hi.y - 8.5).abs() < 1e-3);
    // the slope continues past the walls: the eaves edge drops by overhang × tan(pitch)
    assert!((lo.z - (2.5 - 0.5 * 30f32.to_radians().tan())).abs() < 1e-3);
    assert!((hi.z - 2.5 - 2.309).abs() < 1e-3, "the ridge does not move");
}

#[test]
fn flat_roof_covers_footprint() {
    let h = house(Some(flat(0.2, 0.5)));
    let roof = &build_geometry(&h).unwrap().floors[0].meshes.roof;
    let (lo, hi) = bounds(roof);
    assert!((lo.z - 2.5).abs() < 1e-4 && (hi.z - 2.7).abs() < 1e-4);
    assert!((lo.x + 0.5).abs() < 1e-3 && (hi.x - 10.5).abs() < 1e-3);
    assert!((lo.y + 0.5).abs() < 1e-3 && (hi.y - 8.5).abs() < 1e-3);
    assert!(
        (top_area(roof) - 11.0 * 9.0).abs() < 1e-2,
        "{}",
        top_area(roof)
    );
    // without overhang the slab is exactly the outer outline
    let h = house(Some(flat(0.2, 0.0)));
    let roof = &build_geometry(&h).unwrap().floors[0].meshes.roof;
    assert!((top_area(roof) - 80.0).abs() < 1e-2);
}

/// An L-shaped house: the flat slab follows the outline (no roof over the notch).
#[test]
fn flat_roof_follows_an_l_shape() {
    let text = r#"House(schema: 1, name: "L", north_deg: 0.0, floors: [Floor(id: "eg", name: "eg", elevation: 0.0, height: 2.5,
        nodes: {"a": (0.0, 0.0), "b": (6.0, 0.0), "c": (6.0, 2.0), "d": (2.0, 2.0), "e": (2.0, 6.0), "g": (0.0, 6.0)},
        walls: [
          Wall(id: "ab", from: "a", to: "b", thickness: 0.2),
          Wall(id: "bc", from: "b", to: "c", thickness: 0.2),
          Wall(id: "cd", from: "c", to: "d", thickness: 0.2),
          Wall(id: "de", from: "d", to: "e", thickness: 0.2),
          Wall(id: "eg", from: "e", to: "g", thickness: 0.2),
          Wall(id: "ga", from: "g", to: "a", thickness: 0.2),
        ],
        rooms: [Room(id: "r1", name: "L", boundary: ["a", "b", "c", "d", "e", "g"])])])"#;
    let mut h = from_ron_str(text).unwrap();
    h.floors[0].roof = Some(flat(0.2, 0.3));
    let roof = &build_geometry(&h).unwrap().floors[0].meshes.roof;
    // outer outline 6.2 × 6.2 minus the 4 × 4 notch; grown by 0.3 on every side, the
    // outline is 6.8 × 6.8 and the notch keeps its 4 × 4
    let grown = 6.8 * 6.8 - 4.0 * 4.0;
    assert!((top_area(roof) - grown).abs() < 1e-2, "{}", top_area(roof));
}

#[test]
fn a_house_without_roofs_has_no_roof_geometry() {
    let h = house(None);
    let geo = build_geometry(&h).unwrap();
    assert!(geo.floors[0].meshes.roof.is_empty());
    assert!(!geo.floors[0].edge_tags.contains(&ROOF_TAG));
    // a roof adds roof edges
    let h = house(Some(gable(0.0, 30.0, 0.3)));
    let geo = build_geometry(&h).unwrap();
    assert!(geo.floors[0].edge_tags.contains(&ROOF_TAG));
}

#[test]
fn roof_is_optional_in_the_file() {
    let h = house(None);
    let text = to_ron_string(&h);
    assert!(!text.contains("roof"), "no new key for roof-less floors");
    let h = house(Some(gable(15.0, 35.0, 0.4)));
    let back = from_ron_str(&to_ron_string(&h)).unwrap();
    assert_eq!(back, h);
    assert_eq!(back.schema, SCHEMA_VERSION);
}

#[test]
fn roof_values_are_validated() {
    for (roof, ok) in [
        (gable(0.0, 4.9, 0.0), false),
        (gable(0.0, 60.1, 0.0), false),
        (gable(0.0, 5.0, 0.0), true),
        (gable(0.0, 60.0, 1.5), true),
        (gable(f32::NAN, 30.0, 0.0), false),
        (gable(0.0, 30.0, -0.1), false),
        (gable(0.0, 30.0, 1.6), false),
        (flat(0.04, 0.0), false),
        (flat(0.51, 0.0), false),
        (flat(0.05, 0.0), true),
        (flat(0.5, 0.0), true),
    ] {
        let h = house(Some(roof));
        assert_eq!(validate(&h).is_ok(), ok, "{roof:?}");
    }
}

#[test]
fn set_roof_is_undoable() {
    let mut h = house(None);
    let mut stack = EditStack::new(50);
    let floor = FloorId::from("eg");
    let cmd = EditCommand::SetRoof {
        floor: floor.clone(),
        roof: Some(gable(0.0, 30.0, 0.3)),
    };
    assert_eq!(cmd.floors(), vec![floor.clone()]);
    stack.apply(&mut h, cmd).unwrap();
    assert_eq!(h.floors[0].roof, Some(gable(0.0, 30.0, 0.3)));
    stack.undo(&mut h).unwrap();
    assert_eq!(h.floors[0].roof, None);
    stack.redo(&mut h).unwrap();
    assert!(h.floors[0].roof.is_some());
    // invalid values are refused and leave the house as it was
    let bad = EditCommand::SetRoof {
        floor,
        roof: Some(gable(0.0, 80.0, 0.3)),
    };
    assert!(stack.apply(&mut h, bad).is_err());
    assert_eq!(h.floors[0].roof, Some(gable(0.0, 30.0, 0.3)));
}

/// The 10 × 8 m box with a 10 × 4 m terrace south of it (y 7.9 … 11.9), fenced by low
/// parapet walls: `outdoor` decides whether the terrace is roofed.
fn house_with_terrace(outdoor: bool) -> House {
    let text = r#"House(schema: 1, name: "Terrace", north_deg: 0.0, floors: [Floor(id: "eg", name: "eg", elevation: 0.0, height: 2.5,
        nodes: {"a": (0.1, 0.1), "b": (9.9, 0.1), "c": (9.9, 7.9), "d": (0.1, 7.9), "e": (9.9, 11.9), "f": (0.1, 11.9)},
        walls: [
          Wall(id: "ab", from: "a", to: "b", thickness: 0.2),
          Wall(id: "bc", from: "b", to: "c", thickness: 0.2),
          Wall(id: "cd", from: "c", to: "d", thickness: 0.2),
          Wall(id: "da", from: "d", to: "a", thickness: 0.2),
          Wall(id: "ce", from: "c", to: "e", thickness: 0.2, height: Some(1.0)),
          Wall(id: "ef", from: "e", to: "f", thickness: 0.2, height: Some(1.0)),
          Wall(id: "fd", from: "f", to: "d", thickness: 0.2, height: Some(1.0)),
        ],
        rooms: [
          Room(id: "r1", name: "Room", boundary: ["a", "b", "c", "d"]),
          Room(id: "t", name: "Terrace", boundary: ["d", "c", "e", "f"]),
        ])])"#;
    let mut h = from_ron_str(text).unwrap();
    h.floors[0].rooms[1].outdoor = outdoor;
    h.floors[0].roof = Some(flat(0.2, 0.0));
    h
}

/// P9.2 (ADR 0051): no roof and no ceiling over an outdoor room, even when walls fence
/// it in; the house wall to the terrace still carries the roof.
#[test]
fn outdoor_rooms_get_no_roof_and_no_ceiling() {
    let geo = build_geometry(&house_with_terrace(false)).unwrap();
    let m = &geo.floors[0].meshes;
    assert!(bounds(&m.roof).1.y > 11.9, "an indoor terrace is roofed");
    assert!(bounds(&m.ceiling_shadow_only).1.y > 11.9);

    let geo = build_geometry(&house_with_terrace(true)).unwrap();
    let m = &geo.floors[0].meshes;
    let (lo, hi) = bounds(&m.roof);
    assert!((hi.y - 8.0).abs() < 1e-3, "roof ends at the house: {hi}");
    assert!((lo.y - 0.0).abs() < 1e-3 && (hi.x - 10.0).abs() < 1e-3);
    assert!(
        (top_area(&m.roof) - 80.0).abs() < 1e-2,
        "{}",
        top_area(&m.roof)
    );
    let (_, hi) = bounds(&m.ceiling_shadow_only);
    assert!((hi.y - 8.0).abs() < 1e-3, "ceiling ends at the house: {hi}");
    // the parapet walls are still built
    assert!(bounds(&geo.floors[0].walls.mesh).1.y > 11.9);
}

/// P9.2: the floor slab of an outdoor room is tagged for the renderer's
/// `outdoor_floor` colour; indoor slabs keep `u32::MAX`.
#[test]
fn outdoor_floor_slab_is_tagged() {
    let geo = build_geometry(&house_with_terrace(true)).unwrap();
    let floor = &geo.floors[0].meshes.floor;
    let tagged = |tag: u32| {
        floor
            .positions
            .iter()
            .zip(&floor.wall_index)
            .filter(move |(_, t)| **t == tag)
            .map(|(p, _)| p[1])
    };
    assert!(tagged(OUTDOOR_TAG).count() > 0);
    assert!(tagged(OUTDOOR_TAG).all(|y| y > 7.8));
    assert!(tagged(u32::MAX).all(|y| y < 8.0));
    assert_eq!(
        tagged(OUTDOOR_TAG).count() + tagged(u32::MAX).count(),
        floor.positions.len()
    );
    let geo = build_geometry(&house_with_terrace(false)).unwrap();
    assert!(
        geo.floors[0]
            .meshes
            .floor
            .wall_index
            .iter()
            .all(|&t| t == u32::MAX)
    );
}

/// Review I1: no room behind the house wall (an unroomed space, a half-finished plan): the
/// closed wall face still counts as indoor, so the house keeps its whole roof and ceiling.
#[test]
fn unroomed_space_behind_the_house_wall_keeps_the_roof() {
    let mut h = house_with_terrace(true);
    h.floors[0].rooms.remove(0);
    let m = &build_geometry(&h).unwrap().floors[0].meshes;
    assert!(
        (top_area(&m.roof) - 80.0).abs() < 1e-2,
        "{}",
        top_area(&m.roof)
    );
    let (_, hi) = bounds(&m.roof);
    assert!((hi.y - 8.0).abs() < 1e-3, "{hi}");
    assert!((bounds(&m.ceiling_shadow_only).1.y - 8.0).abs() < 1e-3);
}

/// Review I2: a terrace drawn along the inner faces of its parapets (10 cm off their centre
/// lines) is still not roofed.
#[test]
fn terrace_on_the_parapets_inner_faces_gets_no_roof() {
    let mut h = house_with_terrace(true);
    let f = &mut h.floors[0];
    for (id, p) in [
        ("i1", (0.2, 8.0)),
        ("i2", (9.8, 8.0)),
        ("i3", (9.8, 11.8)),
        ("i4", (0.2, 11.8)),
    ] {
        f.nodes.insert(NodeId::from(id), p);
    }
    f.rooms[1].boundary = ["i1", "i2", "i3", "i4"].map(NodeId::from).to_vec();
    let m = &build_geometry(&h).unwrap().floors[0].meshes;
    let (_, hi) = bounds(&m.roof);
    assert!((hi.y - 8.0).abs() < 1e-3, "roof ends at the house: {hi}");
    assert!(
        (top_area(&m.roof) - 80.0).abs() < 1e-2,
        "{}",
        top_area(&m.roof)
    );
}

/// Review M7: a gable roof spans the house only, not the fenced terrace.
#[test]
fn gable_roof_leaves_out_the_terrace() {
    let mut h = house_with_terrace(true);
    h.floors[0].roof = Some(gable(0.0, 30.0, 0.0));
    let (lo, hi) = bounds(&build_geometry(&h).unwrap().floors[0].meshes.roof);
    assert!((hi.y - 8.0).abs() < 1e-3 && lo.y.abs() < 1e-3, "{lo} {hi}");
    // the ridge stays where an 8 m wide house puts it
    assert!((hi.z - 2.5 - 2.309).abs() < 1e-3, "{hi}");
    h.floors[0].rooms[1].outdoor = false;
    let (_, hi) = bounds(&build_geometry(&h).unwrap().floors[0].meshes.roof);
    assert!(hi.y > 11.9, "an indoor terrace is under the gable");
}

/// Review M7: a balcony on the upper floor, with the roof on that floor.
#[test]
fn upper_floor_balcony_gets_no_roof() {
    let ground = house_with_terrace(false);
    let mut h = house_with_terrace(true);
    let mut eg = ground.floors[0].clone();
    eg.rooms.truncate(1);
    eg.walls
        .retain(|w| !["ce", "ef", "fd"].contains(&w.id.as_str()));
    eg.nodes.retain(|n, _| !["e", "f"].contains(&n.as_str()));
    eg.roof = None;
    let og = &mut h.floors[0];
    og.id = FloorId::from("og");
    og.elevation = 2.5;
    h.floors.insert(0, eg);
    let geo = build_geometry(&h).unwrap();
    assert!(geo.floors[0].meshes.roof.is_empty());
    let roof = &geo.floors[1].meshes.roof;
    let (lo, hi) = bounds(roof);
    assert!((hi.y - 8.0).abs() < 1e-3, "{hi}");
    assert!((lo.z - 5.0).abs() < 1e-3, "on the upper floor: {lo}");
    assert!((top_area(roof) - 80.0).abs() < 1e-2, "{}", top_area(roof));
}

/// Review M1 (a documented limit, ADR 0051): an outdoor courtyard enclosed by indoor rooms
/// on every side is roofed with the house; its walls all have an indoor side.
#[test]
fn enclosed_courtyard_is_still_roofed() {
    let text = r#"House(schema: 1, name: "Atrium", north_deg: 0.0, floors: [Floor(id: "eg", name: "eg", elevation: 0.0, height: 2.5,
        nodes: {"a": (0.0, 0.0), "b": (9.0, 0.0), "c": (9.0, 9.0), "d": (0.0, 9.0),
                "p": (3.0, 3.0), "q": (6.0, 3.0), "r": (6.0, 6.0), "s": (3.0, 6.0)},
        walls: [
          Wall(id: "ab", from: "a", to: "b", thickness: 0.2),
          Wall(id: "bc", from: "b", to: "c", thickness: 0.2),
          Wall(id: "cd", from: "c", to: "d", thickness: 0.2),
          Wall(id: "da", from: "d", to: "a", thickness: 0.2),
          Wall(id: "pq", from: "p", to: "q", thickness: 0.2),
          Wall(id: "qr", from: "q", to: "r", thickness: 0.2),
          Wall(id: "rs", from: "r", to: "s", thickness: 0.2),
          Wall(id: "sp", from: "s", to: "p", thickness: 0.2),
        ],
        rooms: [
          Room(id: "c", name: "Court", boundary: ["p", "q", "r", "s"], outdoor: true),
        ])])"#;
    let mut h = from_ron_str(text).unwrap();
    h.floors[0].roof = Some(flat(0.2, 0.0));
    let roof = &build_geometry(&h).unwrap().floors[0].meshes.roof;
    assert!(top_area(roof) > 9.2 * 9.2 - 1e-2, "{}", top_area(roof));
}

/// 1.3: a hip roof over the 10 × 8 m box: four slopes, the ridge along the long side,
/// 8 m − 2 × 4 m … the ridge is the long side minus the short side (2 m), at the gable's
/// height, and every slope faces up and out.
#[test]
fn hip_roof_has_four_slopes_and_a_short_ridge() {
    let h = house(Some(Roof {
        kind: RoofKind::Hip { pitch_deg: 30.0 },
        overhang: 0.0,
    }));
    let geo = build_geometry(&h).unwrap();
    let roof = &geo.floors[0].meshes.roof;
    assert!(!roof.indices.is_empty());
    let (lo, hi) = bounds(roof);
    let tan = 30f32.to_radians().tan();
    assert!((hi.z - (2.5 + 4.0 * tan)).abs() < 1e-3, "ridge height {hi}");
    assert!((lo.x - 0.0).abs() < 1e-3 && (hi.x - 10.0).abs() < 1e-3);
    // the ridge: the points at the top span 2 m along x, centred
    let top: Vec<Vec3> = roof
        .positions
        .iter()
        .map(|p| Vec3::from(*p))
        .filter(|p| (p.z - hi.z).abs() < 1e-3)
        .collect();
    let (tx0, tx1) = top
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.x), b.max(p.x)));
    assert!(
        (tx0 - 4.0).abs() < 1e-3 && (tx1 - 6.0).abs() < 1e-3,
        "{tx0}..{tx1}"
    );
    assert!(top.iter().all(|p| (p.y - 4.0).abs() < 1e-3));
    // seen from above it covers the whole footprint once
    assert!(
        (top_area_projected(roof) - 80.0).abs() < 0.5,
        "{}",
        top_area_projected(roof)
    );
}

/// 1.3: a shed roof rises towards its direction: the low eave on one side, the high one
/// opposite, walls closed up to the slope.
#[test]
fn shed_roof_rises_towards_its_direction() {
    let h = house(Some(Roof {
        kind: RoofKind::Shed {
            dir_deg: 90.0,
            pitch_deg: 15.0,
        },
        overhang: 0.3,
    }));
    let geo = build_geometry(&h).unwrap();
    let roof = &geo.floors[0].meshes.roof;
    let tan = 15f32.to_radians().tan();
    let (lo, hi) = bounds(roof);
    // rising along +y over 8 m, with 0.3 m overhang on both sides
    assert!((hi.z - (2.5 + 8.3 * tan)).abs() < 1e-3, "{hi}");
    assert!((lo.z - (2.5 - 0.3 * tan)).abs() < 1e-3, "{lo}");
    let at = |y: f32| {
        roof.positions
            .iter()
            .map(|p| Vec3::from(*p))
            .filter(|p| (p.y - y).abs() < 1e-3)
            .fold(f32::MIN, |m, p| m.max(p.z))
    };
    assert!(at(-0.3) < at(8.3), "low at −y, high at +y");
    // the top slope's normal leans away from the rise (towards −y)
    let tilted = roof.normals.iter().any(|n| n[2] > 0.9 && n[1] < -0.2);
    assert!(tilted);
    assert!((top_area_projected(roof) - 10.6 * 8.6).abs() < 0.5);
}

/// Projected area (on the floor plane) of the triangles facing up.
fn top_area_projected(m: &Mesh) -> f32 {
    m.indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|t| m.normals[t[0] as usize][2] > 0.1)
        .map(|t| {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(m.positions[i as usize]));
            ((b - a).truncate().perp_dot((c - a).truncate()) / 2.0).abs()
        })
        .sum()
}
