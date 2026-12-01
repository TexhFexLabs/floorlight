//! Object library (P2.2.6): presets as multi-box parts, library entries, object edits.

use floorlight_house::edit::{EditCommand, EditStack, UNDO_DEPTH, library, new_object};
use floorlight_house::presets::{PRESETS, preset};
use floorlight_house::*;
use glam::Vec3;

#[test]
fn every_preset_has_parts_inside_unit_box() {
    let ids: Vec<&str> = PRESETS.iter().map(|p| p.id).collect();
    for want in [
        "sofa", "bed", "table", "kitchen", "cabinet", "tv", "speaker", "soundbar", "server",
    ] {
        assert!(ids.contains(&want), "{want}");
    }
    for p in PRESETS {
        assert!(!p.parts.is_empty(), "{}", p.id);
        let (sx, sy, sz) = p.default_size;
        assert!(sx > 0.0 && sy > 0.0 && sz > 0.0, "{}", p.id);
        for b in p.parts {
            for i in 0..3 {
                assert!(b.min[i] < b.max[i], "{} {b:?}", p.id);
            }
            assert!(b.min[0] >= -0.5 && b.max[0] <= 0.5 && b.min[1] >= -0.5 && b.max[1] <= 0.5);
            assert!(b.min[2] >= 0.0 && b.max[2] <= 1.0, "{} {b:?}", p.id);
        }
    }
}

fn obj(kind: ObjectKind) -> Object {
    Object {
        id: ObjectId::from("o"),
        kind,
        pos: (0.0, 0.0, 0.0),
        yaw: 0.0,
        size: (1.0, 1.0, 1.0),
        entity: None,
        overlay: None,
        fov: None,
        device: None,
        points: Vec::new(),
        remote: None,
        station: None,
        server: None,
        targets: Vec::new(),
    }
}

#[test]
fn presets_become_parts() {
    let mut out = Vec::new();
    object_parts(&obj(ObjectKind::Preset("sofa".into())), &mut out);
    assert_eq!(out.len(), preset("sofa").unwrap().parts.len());
    let mut server = Vec::new();
    object_parts(&obj(ObjectKind::Server), &mut server);
    assert_eq!(server.len(), preset("server").unwrap().parts.len());
    let p = out[0].local.transform_point3(Vec3::ZERO);
    assert!(p.z >= 0.0 && p.z <= 1.0);
}

#[test]
fn unknown_preset_is_one_box() {
    let mut out = Vec::new();
    object_parts(&obj(ObjectKind::Preset("spaceship".into())), &mut out);
    assert_eq!(out.len(), 1);
}

#[test]
fn library_covers_primitives_presets_lamps_and_sensors() {
    let lib = library();
    assert!(lib.contains(&ObjectKind::Box) && lib.contains(&ObjectKind::Cylinder));
    assert!(lib.contains(&ObjectKind::Preset("tv".into())));
    assert!(lib.contains(&ObjectKind::Lamp(LampKind::Spot)));
    assert!(lib.contains(&ObjectKind::Sensor(SensorKind::Presence)));
    let h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    let presence = new_object(&h, 0, ObjectKind::Sensor(SensorKind::Presence), (1.0, 1.0));
    assert_eq!(
        presence.fov,
        Some(Fov {
            h_deg: 120.0,
            range_m: 6.0
        })
    );
    assert!(
        new_object(&h, 0, ObjectKind::Sensor(SensorKind::Climate), (1.0, 1.0))
            .fov
            .is_none()
    );
    let sofa = new_object(&h, 0, ObjectKind::Preset("sofa".into()), (1.0, 2.0));
    assert_eq!(sofa.size, preset("sofa").unwrap().default_size);
    assert_ne!(sofa.id, ObjectId::from("sofa"), "a fresh id");
}

#[test]
fn add_transform_delete_object_with_undo() {
    let mut h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    let original = h.clone();
    let f = FloorId::from("eg");
    let mut s = EditStack::new(UNDO_DEPTH);
    let tv = new_object(&h, 0, ObjectKind::Preset("tv".into()), (2.0, 0.3));
    let id = tv.id.clone();
    s.apply(
        &mut h,
        EditCommand::AddObject {
            floor: f.clone(),
            object: tv,
        },
    )
    .unwrap();
    s.apply(
        &mut h,
        EditCommand::SetObjectTransform {
            floor: f.clone(),
            id: id.clone(),
            pos: (2.5, 0.4, 0.8),
            yaw: 90.0,
            size: (1.2, 0.1, 0.7),
        },
    )
    .unwrap();
    let o = h.floors[0].objects.iter().find(|o| o.id == id).unwrap();
    assert_eq!(
        (o.pos, o.yaw, o.size),
        ((2.5, 0.4, 0.8), 90.0, (1.2, 0.1, 0.7))
    );
    // a zero size is invalid
    assert!(
        s.apply(
            &mut h,
            EditCommand::SetObjectTransform {
                floor: f.clone(),
                id: id.clone(),
                pos: (2.5, 0.4, 0.8),
                yaw: 0.0,
                size: (0.0, 0.1, 0.7),
            },
        )
        .is_err()
    );
    s.apply(&mut h, EditCommand::DeleteObject { floor: f, id })
        .unwrap();
    s.undo(&mut h);
    s.undo(&mut h);
    s.undo(&mut h);
    assert_eq!(h, original);
}

#[test]
fn set_entity_roundtrips_through_ron() {
    use floorlight_house::edit::EntityTarget;
    let mut h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    let mut s = EditStack::new(UNDO_DEPTH);
    s.apply(
        &mut h,
        EditCommand::SetEntity {
            floor: FloorId::from("eg"),
            target: EntityTarget::Object(ObjectId::from("sofa")),
            entity: Some(Entity("switch.sofa_light".into())),
        },
    )
    .unwrap();
    s.apply(
        &mut h,
        EditCommand::SetEntity {
            floor: FloorId::from("eg"),
            target: EntityTarget::OpeningContact(WallId::from("w1"), OpeningId::from("d1")),
            entity: Some(Entity("binary_sensor.front".into())),
        },
    )
    .unwrap();
    let text = to_ron_string(&h);
    assert!(
        text.contains(r#"entity: Some(Entity("switch.sofa_light"))"#),
        "{text}"
    );
    assert!(text.contains(r#"contact: Some(Entity("binary_sensor.front"))"#));
    let back = from_ron_str(&text).unwrap();
    assert_eq!(back, h);
    // clearing works too
    s.apply(
        &mut h,
        EditCommand::SetEntity {
            floor: FloorId::from("eg"),
            target: EntityTarget::Object(ObjectId::from("sofa")),
            entity: None,
        },
    )
    .unwrap();
    assert!(
        h.floors[0]
            .objects
            .iter()
            .find(|o| o.id.as_str() == "sofa")
            .unwrap()
            .entity
            .is_none()
    );
}

/// Phase 2 review C1: a new object's id is fresh in the whole house.
#[test]
fn new_object_ids_are_unique_across_floors() {
    let mut h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    let mut upper = h.floors[0].clone();
    upper.id = FloorId::from("og");
    upper.objects.clear();
    for w in &mut upper.walls {
        w.openings.clear();
    }
    h.floors.push(upper);
    h.floors[0].objects[0].id = ObjectId::from("o1");
    let o = new_object(&h, 1, ObjectKind::Box, (1.0, 1.0));
    assert_ne!(
        o.id,
        ObjectId::from("o1"),
        "o1 is taken on the ground floor"
    );
}

/// Phase 2 review M1: moving or turning an LED strip moves its polyline with it.
#[test]
fn transforming_a_strip_moves_its_points() {
    let mut h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    let mut s = EditStack::new(UNDO_DEPTH);
    let mut strip = new_object(&h, 0, ObjectKind::Lamp(LampKind::LedStrip), (1.0, 1.0));
    strip.points = vec![(1.0, 1.0), (3.0, 1.0)];
    let id = strip.id.clone();
    let (pos, size) = (strip.pos, strip.size);
    s.apply(
        &mut h,
        EditCommand::AddObject {
            floor: FloorId::from("eg"),
            object: strip,
        },
    )
    .unwrap();
    // move by (+1, +0.5) and turn by 90° around the object position
    s.apply(
        &mut h,
        EditCommand::SetObjectTransform {
            floor: FloorId::from("eg"),
            id: id.clone(),
            pos: (pos.0 + 1.0, pos.1 + 0.5, pos.2),
            yaw: 90.0,
            size,
        },
    )
    .unwrap();
    let o = h.floors[0].objects.iter().find(|o| o.id == id).unwrap();
    let close = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-4 && (a.1 - b.1).abs() < 1e-4;
    assert!(close(o.points[0], (2.0, 1.5)), "{:?}", o.points);
    assert!(close(o.points[1], (2.0, 3.5)), "{:?}", o.points);
}

/// P4.1.3: a room's climate sensors are bound through `SetEntity` too.
#[test]
fn room_climate_slots_bind_and_clear() {
    use floorlight_house::edit::{ClimateSlot, EntityTarget};
    let mut h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    let room = h.floors[0].rooms[0].id.clone();
    let mut s = EditStack::new(UNDO_DEPTH);
    let set = |slot, e: Option<&str>| EditCommand::SetEntity {
        floor: FloorId::from("eg"),
        target: EntityTarget::RoomClimate(room.clone(), slot),
        entity: e.map(|e| Entity(e.into())),
    };
    s.apply(&mut h, set(ClimateSlot::Temperature, Some("sensor.t")))
        .unwrap();
    s.apply(&mut h, set(ClimateSlot::Co2, Some("sensor.co2")))
        .unwrap();
    // an index past the end appends
    s.apply(&mut h, set(ClimateSlot::Value(9), Some("sensor.p1")))
        .unwrap();
    s.apply(&mut h, set(ClimateSlot::Value(9), Some("sensor.p2")))
        .unwrap();
    s.apply(&mut h, set(ClimateSlot::Value(0), Some("sensor.p0")))
        .unwrap();
    let c = h.floors[0].rooms[0].climate.clone().unwrap();
    assert_eq!(c.temperature.unwrap().0.as_ref(), "sensor.t");
    assert_eq!(c.co2.unwrap().0.as_ref(), "sensor.co2");
    let values: Vec<_> = c.values.iter().map(|e| e.0.as_ref()).collect();
    assert_eq!(values, ["sensor.p0", "sensor.p2"]);
    s.apply(&mut h, set(ClimateSlot::Value(0), None)).unwrap();
    s.apply(&mut h, set(ClimateSlot::Value(0), None)).unwrap();
    s.apply(&mut h, set(ClimateSlot::Temperature, None))
        .unwrap();
    s.apply(&mut h, set(ClimateSlot::Co2, None)).unwrap();
    assert_eq!(
        h.floors[0].rooms[0].climate, None,
        "nothing bound: no climate"
    );
    s.undo(&mut h);
    assert!(h.floors[0].rooms[0].climate.is_some());
    assert!(
        s.apply(
            &mut h,
            EditCommand::SetEntity {
                floor: FloorId::from("eg"),
                target: EntityTarget::RoomClimate("nope".into(), ClimateSlot::Humidity),
                entity: None,
            }
        )
        .is_err()
    );
}

/// P4.1.1: an object's overlay visibility is set in the editor; `Always` removes the field.
#[test]
fn overlay_visibility_is_edited() {
    use floorlight_house::OverlayVisibility;
    let mut h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    let mut s = EditStack::new(UNDO_DEPTH);
    let set = |v| EditCommand::SetOverlay {
        floor: FloorId::from("eg"),
        id: ObjectId::from("sofa"),
        visibility: v,
    };
    let sofa = |h: &floorlight_house::House| {
        h.floors[0]
            .objects
            .iter()
            .find(|o| o.id.as_str() == "sofa")
            .unwrap()
            .overlay
            .clone()
    };
    s.apply(&mut h, set(OverlayVisibility::WhenActive)).unwrap();
    assert_eq!(
        sofa(&h).map(|p| p.visibility),
        Some(OverlayVisibility::WhenActive)
    );
    assert!(to_ron_string(&h).contains("WhenActive"));
    s.apply(&mut h, set(OverlayVisibility::Always)).unwrap();
    assert_eq!(sofa(&h), None, "the default is not written");
    s.undo(&mut h);
    assert!(sofa(&h).is_some());
}

/// P8.10.2: the object drafts cover every catalogue group with ids `draft_*`.
#[test]
fn drafts_cover_every_group() {
    use floorlight_house::presets::{Group, drafts};
    let d: Vec<_> = drafts().collect();
    assert!(d.len() >= 16, "{}", d.len());
    for g in Group::CATALOGUE {
        assert!(d.iter().any(|p| p.group == *g), "{g:?}");
    }
    assert!(d.iter().all(|p| p.id.starts_with("draft_")));
    let mut ids: Vec<_> = PRESETS.iter().map(|p| p.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), PRESETS.len(), "unique ids");
}

/// P8.10.2: every kit shape a preset uses is in the atlas list, once.
#[test]
fn kit_shapes_cover_every_preset_part() {
    use floorlight_house::presets::kit_shapes;
    let kit = kit_shapes();
    for (i, a) in kit.iter().enumerate() {
        assert!(!kit[..i].contains(a), "listed once: {a:?}");
    }
    for p in PRESETS {
        let mut out = Vec::new();
        object_parts(&obj(ObjectKind::Preset(p.id.into())), &mut out);
        for part in out {
            if let Shape::Kit(def) = part.shape {
                assert!(kit.contains(&def), "{} uses an unlisted shape", p.id);
            }
        }
    }
}

/// P8.10.2: a turned part still fills exactly its box, and every draft fits u16 indices.
#[test]
fn turned_parts_stay_in_their_box() {
    use floorlight_house::shapes::{Lod, MeshData, build};
    for p in PRESETS {
        let mut out = Vec::new();
        object_parts(&obj(ObjectKind::Preset(p.id.into())), &mut out);
        assert_eq!(out.len(), p.parts.len());
        let mut verts = 0usize;
        for (part, b) in out.iter().zip(p.parts) {
            let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
            for c in 0..8 {
                let u = Vec3::new(
                    if c & 1 == 0 { -0.5 } else { 0.5 },
                    if c & 2 == 0 { -0.5 } else { 0.5 },
                    if c & 4 == 0 { -0.5 } else { 0.5 },
                );
                let w = part.local.transform_point3(u);
                lo = lo.min(w);
                hi = hi.max(w);
            }
            assert!(
                (lo - Vec3::from(b.min)).abs().max_element() < 1e-5
                    && (hi - Vec3::from(b.max)).abs().max_element() < 1e-5,
                "{}: {lo} {hi} vs {b:?}",
                p.id
            );
            if let Shape::Kit(def) = part.shape {
                let mut m = MeshData::default();
                build(def, Lod::High, &mut m);
                verts += m.vertices.len();
            }
        }
        assert!(verts < u16::MAX as usize, "{}", p.id);
    }
}
