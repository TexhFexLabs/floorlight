//! House schema 2 (1.3, ADR 0067): the new fields round-trip, stay out of files that do
//! not use them, and are validated.

use floorlight_house::*;

fn minimal() -> House {
    from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap()
}

fn e(id: &str) -> Entity {
    Entity(id.into())
}

/// The minimal house with every schema-2 field set.
fn full() -> House {
    let mut h = minimal();
    h.people = vec![
        Person {
            entity: e("person.alex"),
            area: Some(e("sensor.alex_phone_area")),
        },
        Person {
            entity: e("device_tracker.sam"),
            area: None,
        },
    ];
    h.area_map = vec![("Wohnzimmer".into(), RoomId::from("r1"))];
    h.energy = Some(EnergyFlow {
        grid: Some(e("sensor.grid_power")),
        solar: Some(e("sensor.pv_power")),
        battery: None,
        home: None,
    });
    let f = &mut h.floors[0];
    f.underlay = Some(Underlay {
        asset: "ab".repeat(32).into(),
        px: (1600, 1200),
        origin: (-0.5, 4.5),
        m_per_px: 0.004,
        rotation_deg: 1.5,
        opacity: 0.5,
        locked: true,
    });
    f.voids = vec![FloorVoid {
        id: "v1".into(),
        points: vec![(1.0, 1.0), (2.0, 1.0), (2.0, 2.0)],
    }];
    f.roof = Some(Roof {
        kind: RoofKind::Hip { pitch_deg: 30.0 },
        overhang: 0.4,
    });
    let r = &mut f.rooms[0];
    r.scenes = vec![e("scene.movie"), e("script.goodnight")];
    r.power = Some(e("sensor.living_power"));
    r.vacuum_segment = Some("16".into());
    let o = &mut f.objects[0];
    o.power = Some(e("sensor.lamp_power"));
    let mut cam = o.clone();
    cam.id = ObjectId::from("cam1");
    cam.kind = ObjectKind::Camera;
    cam.entity = Some(e("camera.door"));
    cam.motion = Some(e("binary_sensor.door_motion"));
    cam.power = None;
    let mut washer = cam.clone();
    washer.id = ObjectId::from("washer");
    washer.kind = ObjectKind::Appliance(ApplianceKind::Washer);
    washer.entity = Some(e("sensor.washer_status"));
    washer.motion = None;
    washer.appliance = Some(ApplianceBinding {
        power: Some(e("sensor.washer_power")),
        threshold_w: Some(8.0),
        remaining: Some(e("sensor.washer_remaining")),
    });
    let mut vacuum = cam.clone();
    vacuum.id = ObjectId::from("robo");
    vacuum.kind = ObjectKind::Vacuum;
    vacuum.entity = Some(e("vacuum.robo"));
    vacuum.motion = None;
    let mut stairs = cam.clone();
    stairs.id = ObjectId::from("stairs");
    stairs.kind = ObjectKind::Stairs;
    stairs.entity = None;
    stairs.motion = None;
    f.objects.extend([cam, washer, vacuum, stairs]);
    f.measurements.push(Measurement {
        id: "ap1".into(),
        pos: (2.0, 2.0, 1.0),
        entity: Some(e("sensor.esp_wifi_signal")),
    });
    h
}

#[test]
fn every_schema_2_field_round_trips() {
    let h = full();
    let text = to_ron_string(&h);
    let back = from_ron_str(&text).unwrap();
    assert_eq!(back, h);
    assert_eq!(to_ron_string(&back), text);
    for key in [
        "people:",
        "area_map:",
        "energy:",
        "underlay:",
        "voids:",
        "Hip(",
        "scenes:",
        "vacuum_segment:",
        "motion:",
        "appliance:",
        "Camera",
        "Vacuum",
        "Stairs",
        "Appliance(Washer)",
    ] {
        assert!(text.contains(key), "{key} missing in\n{text}");
    }
}

#[test]
fn unused_schema_2_fields_are_not_written() {
    let text = to_ron_string(&minimal());
    for key in [
        "people",
        "area_map",
        "energy",
        "underlay",
        "voids",
        "scenes",
        "vacuum_segment",
        "motion",
        "appliance",
        "power",
    ] {
        assert!(!text.contains(key), "{key} written for an old house");
    }
}

fn invalid(h: &House) -> String {
    match validate(h) {
        Err(HouseError::Invalid { id, .. }) => id.into(),
        other => panic!("expected Invalid, got {other:?}"),
    }
}

#[test]
fn full_house_is_valid() {
    validate(&full()).unwrap();
}

#[test]
fn room_scenes_take_scenes_scripts_and_buttons_only() {
    let mut h = full();
    h.floors[0].rooms[0].scenes.push(e("light.kitchen"));
    assert_eq!(invalid(&h), "r1");
}

#[test]
fn a_void_needs_three_finite_points_and_a_unique_id() {
    let mut h = full();
    h.floors[0].voids[0].points.truncate(2);
    assert_eq!(invalid(&h), "v1");
    let mut h = full();
    h.floors[0].voids[0].points[0].0 = f32::NAN;
    assert_eq!(invalid(&h), "v1");
    let mut h = full();
    let dup = h.floors[0].voids[0].clone();
    h.floors[0].voids.push(dup);
    assert_eq!(invalid(&h), "v1");
}

#[test]
fn underlay_numbers_are_checked() {
    let floor_id = minimal().floors[0].id.to_string();
    let bad: [fn(&mut Underlay); 6] = [
        |u| u.px = (4096, 100),
        |u| u.px = (0, 100),
        |u| u.m_per_px = 0.0,
        |u| u.opacity = 1.5,
        |u| u.origin.0 = f32::INFINITY,
        |u| u.asset = "../etc/passwd".into(),
    ];
    for f in bad {
        let mut h = full();
        f(h.floors[0].underlay.as_mut().unwrap());
        assert_eq!(invalid(&h), floor_id);
    }
}

#[test]
fn hip_and_shed_pitch_is_checked() {
    let mut h = full();
    h.floors[0].roof = Some(Roof {
        kind: RoofKind::Shed {
            dir_deg: 90.0,
            pitch_deg: 80.0,
        },
        overhang: 0.2,
    });
    assert!(validate(&h).is_err());
    h.floors[0].roof = Some(Roof {
        kind: RoofKind::Shed {
            dir_deg: 90.0,
            pitch_deg: 10.0,
        },
        overhang: 0.2,
    });
    validate(&h).unwrap();
}

#[test]
fn appliance_threshold_must_not_be_negative() {
    let mut h = full();
    let washer = h.floors[0]
        .objects
        .iter_mut()
        .find(|o| o.id.as_str() == "washer")
        .unwrap();
    washer.appliance.as_mut().unwrap().threshold_w = Some(-1.0);
    assert_eq!(invalid(&h), "washer");
}

#[test]
fn area_map_must_name_a_room() {
    let mut h = full();
    h.area_map.push(("Attic".into(), RoomId::from("nope")));
    assert_eq!(invalid(&h), "nope");
}

#[test]
fn people_are_persons_or_trackers() {
    let mut h = full();
    h.people.push(Person {
        entity: e("light.alex"),
        area: None,
    });
    assert_eq!(invalid(&h), "light.alex");
}

/// Owner decision E2: only a camera object bound to the entity places it.
#[test]
fn places_camera_needs_a_camera_object() {
    use floorlight_protocol::{EntityRef, SourceId};
    let mut h = minimal();
    let door = EntityRef::new(SourceId(0), "camera.door");
    assert!(!h.places_camera(&door));
    let mut cam = h.floors[0].objects[0].clone();
    cam.id = ObjectId::from("cam");
    cam.kind = ObjectKind::Camera;
    cam.entity = Some(e("camera.door"));
    h.floors[0].objects.push(cam.clone());
    assert!(h.places_camera(&door));
    assert!(!h.places_camera(&EntityRef::new(SourceId(0), "camera.garden")));
    // another kind bound to the camera entity does not count
    h.floors[0].objects.last_mut().unwrap().kind = ObjectKind::Box;
    assert!(!h.places_camera(&door));
}

/// Owner decision E3: `room_switch` defaults to `true` (files without it are unchanged),
/// is written only when `false`, round-trips and is set by an undoable edit.
#[test]
fn room_switch_defaults_on_and_is_written_only_when_off() {
    use floorlight_house::edit::{EditCommand, EditStack, UNDO_DEPTH};
    let original = minimal();
    assert!(original.floors[0].objects.iter().all(|o| o.room_switch));
    assert!(!to_ron_string(&original).contains("room_switch"));
    let mut h = original.clone();
    let mut stack = EditStack::new(UNDO_DEPTH);
    stack
        .apply(
            &mut h,
            EditCommand::SetRoomSwitch {
                floor: FloorId::from("eg"),
                id: ObjectId::from("lamp1"),
                on: false,
            },
        )
        .unwrap();
    assert!(!h.floors[0].objects[0].room_switch);
    let text = to_ron_string(&h);
    assert!(text.contains("room_switch: false"), "{text}");
    assert!(text.contains("schema: 2"));
    assert_eq!(from_ron_str(&text).unwrap(), h);
    stack.undo(&mut h);
    assert_eq!(h, original);
}
