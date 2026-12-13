//! House file schema v2: parsing, migration, validation and serialisation.

use floorlight_house::*;

fn minimal_text() -> String {
    std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/houses/minimal.ron"
    ))
    .unwrap()
}

#[test]
fn minimal_parses() {
    let h = from_ron_str(&minimal_text()).unwrap();
    assert_eq!(h.schema, SCHEMA_VERSION);
    assert_eq!(h.floors.len(), 1);
    let f = &h.floors[0];
    assert_eq!(f.walls.len(), 4);
    assert_eq!(f.nodes[&NodeId::from("n2")], (5.0, 0.0));
    let lamp = f
        .objects
        .iter()
        .find(|o| o.id.0.as_ref() == "lamp1")
        .unwrap();
    assert_eq!(lamp.kind, ObjectKind::Lamp(LampKind::FloorLamp));
    let entity = lamp.entity.as_ref().unwrap().to_ref();
    assert_eq!(entity.id.as_str(), "light.demo");
    assert_eq!(entity.source, floorlight_protocol::SourceId(0));
    assert_eq!(f.walls[0].openings[0].kind, OpeningKind::Door);
    assert_eq!(h.views[0].floor, FloorId::from("eg"));
}

#[test]
fn spec_example_parses() {
    // The example from SPEC §10.1, including the optional fields.
    let text = r#"House(
      schema: 1, name: "Example", north_deg: 12.5, units: Metric,
      floors: [ Floor(
          id: "eg", name: "Ground floor", elevation: 0.0, height: 2.6,
          nodes: { "n1": (0.0, 0.0), "n2": (6.0, 0.0), "n3": (6.0, 4.0), "n4": (0.0, 4.0) },
          walls: [ Wall(id: "w1", from: "n1", to: "n2", thickness: 0.24, height: None,
                   openings: [ Opening(id: "o1", kind: Window, offset: 1.0, width: 1.0, sill: 0.9, height: 1.2,
                               hinge: Left, swing: Inward, contact: Some(Entity("binary_sensor.living_window"))) ]) ],
          rooms: [ Room(id: "r1", name: "Living", boundary: ["n1", "n2", "n3", "n4"],
                        climate: Some(RoomClimate(temperature: Some(Entity("sensor.living_temp"))))) ],
          objects: [
            Object(id: "lamp1", kind: Lamp(FloorLamp), pos: (4.6, 1.2, 0.0), yaw: 0.0,
                   size: (0.3, 0.3, 1.6), entity: Some(Entity("light.living_floor"))),
            Object(id: "sb", kind: Preset("soundbar"), pos: (1.2, 0.6, 0.5), yaw: 0.0,
                   size: (1.0, 0.12, 0.08), entity: Some(Entity("media_player.living_sonos")),
                   overlay: Some(OverlayPrefs(visibility: WhenActive))),
            Object(id: "mm1", kind: Sensor(Presence), pos: (5.8, 3.9, 2.2), yaw: 225.0,
                   size: (0.05, 0.05, 0.05), fov: Some(Fov(h_deg: 120.0, range_m: 6.0)),
                   entity: Some(Entity("sensor.ld2450_targets"))),
          ],
          measurements: [],
      ) ],
      views: [ View(name: "Home", floor: "eg", target: (3.0, 2.0, 0.0), yaw: 45.0, pitch: 55.0, dist: 12.0) ],
    )"#;
    let h = from_ron_str(text).unwrap();
    let f = &h.floors[0];
    assert_eq!(
        f.objects[2].fov,
        Some(Fov {
            h_deg: 120.0,
            range_m: 6.0
        })
    );
    assert_eq!(f.objects[1].kind, ObjectKind::Preset("soundbar".into()));
    assert!(f.rooms[0].climate.as_ref().unwrap().temperature.is_some());
}

#[test]
fn minimal_roundtrip_is_byte_stable() {
    let once = to_ron_string(&from_ron_str(&minimal_text()).unwrap());
    let twice = to_ron_string(&from_ron_str(&once).unwrap());
    assert_eq!(once, twice);
    assert_eq!(
        from_ron_str(&once).unwrap(),
        from_ron_str(&minimal_text()).unwrap()
    );
}

fn with(f: impl FnOnce(&mut House)) -> String {
    let mut h = from_ron_str(&minimal_text()).unwrap();
    f(&mut h);
    to_ron_string(&h)
}

#[test]
fn unknown_schema_errors() {
    let text = minimal_text().replacen("schema: 2", "schema: 99", 1);
    assert_eq!(
        from_ron_str(&text).unwrap_err(),
        HouseError::UnsupportedSchema { found: 99 }
    );
    let text = minimal_text().replacen("schema: 2", "schema: 0", 1);
    assert_eq!(
        from_ron_str(&text).unwrap_err(),
        HouseError::UnsupportedSchema { found: 0 }
    );
}

#[test]
fn missing_schema_is_parse_error() {
    assert!(matches!(
        from_ron_str("House(name: \"x\")"),
        Err(HouseError::Parse(_))
    ));
    assert!(matches!(
        from_ron_str("not ron at all ((("),
        Err(HouseError::Parse(_))
    ));
}

fn invalid_id(text: &str) -> String {
    match from_ron_str(text) {
        Err(HouseError::Invalid { id, .. }) => id.into(),
        other => panic!("expected Invalid, got {other:?}"),
    }
}

#[test]
fn degenerate_wall_errors() {
    let text = with(|h| h.floors[0].walls[0].to = NodeId::from("n1"));
    assert_eq!(invalid_id(&text), "w1");
}

#[test]
fn zero_length_wall_between_coincident_nodes_errors() {
    let text = with(|h| {
        h.floors[0].nodes.insert(NodeId::from("n5"), (0.0, 0.0));
        h.floors[0].walls[0].to = NodeId::from("n5");
    });
    assert_eq!(invalid_id(&text), "w1");
}

#[test]
fn missing_node_errors() {
    let text = with(|h| h.floors[0].walls[2].from = NodeId::from("nope"));
    assert_eq!(invalid_id(&text), "w3");
}

#[test]
fn duplicate_ids_error() {
    let text = with(|h| h.floors[0].walls[1].id = WallId::from("w1"));
    assert_eq!(invalid_id(&text), "w1");
    let text = with(|h| h.floors[0].objects[1].id = ObjectId::from("lamp1"));
    assert_eq!(invalid_id(&text), "lamp1");
}

#[test]
fn non_positive_thickness_errors() {
    let text = with(|h| h.floors[0].walls[3].thickness = 0.0);
    assert_eq!(invalid_id(&text), "w4");
}

#[test]
fn room_with_unknown_node_errors() {
    let text = with(|h| h.floors[0].rooms[0].boundary.push(NodeId::from("n9")));
    assert_eq!(invalid_id(&text), "r1");
}

#[test]
fn view_with_unknown_floor_errors() {
    let text = with(|h| h.views[0].floor = FloorId::from("attic"));
    assert_eq!(invalid_id(&text), "Home");
}

#[test]
fn nan_coordinates_error() {
    let text = minimal_text().replacen("(5.0, 0.0)", "(NaN, 0.0)", 1);
    assert_eq!(invalid_id(&text), "n2");
}

#[test]
fn negative_opening_dimensions_error() {
    let text = with(|h| h.floors[0].walls[0].openings[0].width = -1.0);
    assert_eq!(invalid_id(&text), "d1");
}

/// Phase 2 fields (ADR 0013 addendum 1) are optional: old files load unchanged, and the
/// fields round-trip when set.
#[test]
fn phase_2_fields_are_additive() {
    let h = from_ron_str(&minimal_text()).unwrap();
    let lamp = &h.floors[0].objects[0];
    assert_eq!(lamp.device, None);
    assert!(lamp.points.is_empty());
    assert!(h.views.iter().all(|v| !v.home));
    let out = to_ron_string(&h);
    for field in ["device", "points", "home"] {
        assert!(!out.contains(field), "unset `{field}` is not written");
    }
    let text = with(|h| {
        let o = &mut h.floors[0].objects[0];
        o.device = Some("onoff".into());
        o.points = vec![(0.0, 0.0), (1.0, 0.0)];
    });
    let back = from_ron_str(&text).unwrap();
    assert_eq!(back.floors[0].objects[0].device.as_deref(), Some("onoff"));
    assert_eq!(
        back.floors[0].objects[0].points,
        vec![(0.0, 0.0), (1.0, 0.0)]
    );
}

#[test]
fn devices_example_parses() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/houses/devices.ron"
    ))
    .unwrap();
    let h = from_ron_str(&text).unwrap();
    assert_eq!(h.floors[0].objects.len(), 11);
    assert!(h.views[0].home);
    build_geometry(&h).unwrap();
}

/// Phase 2 review C1: the viewer binds objects by id across floors, so object ids must be
/// unique in the whole house, not just per floor.
#[test]
fn object_ids_are_unique_across_floors() {
    let mut h = from_ron_str(&minimal_text()).unwrap();
    let mut upper = h.floors[0].clone();
    upper.id = FloorId::from("og");
    upper.elevation = 2.6;
    for w in &mut upper.walls {
        w.openings.clear();
    }
    h.floors.push(upper);
    let err = validate(&h).unwrap_err();
    assert!(
        matches!(&err, HouseError::Invalid { reason, .. } if reason.contains("duplicate object id")),
        "{err}"
    );
}

/// Plan Task 4.1.3: the new optional room climate fields change no existing file.
#[test]
fn schema1_files_without_phase4_fields_load() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/houses");
    let mut n = 0;
    for e in std::fs::read_dir(dir).unwrap() {
        let path = e.unwrap().path();
        if path.extension().is_some_and(|x| x == "ron") {
            let text = std::fs::read_to_string(&path).unwrap();
            let h = from_ron_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            // no new keys are written for a house without the new fields
            let out = to_ron_string(&h);
            assert!(
                !out.contains("co2:") && !out.contains("values:"),
                "{} gains phase 4 keys",
                path.display()
            );
            assert_eq!(from_ron_str(&out).unwrap(), h);
            n += 1;
        }
    }
    assert!(n >= 3);
}

#[test]
fn room_climate_roundtrips() {
    let text = with(|h| {
        h.floors[0].rooms[0].climate = Some(RoomClimate {
            temperature: Some(Entity("sensor.t".into())),
            humidity: None,
            co2: Some(Entity("sensor.co2".into())),
            values: vec![Entity("sensor.power".into())],
        });
    });
    let back = from_ron_str(&text).unwrap();
    let c = back.floors[0].rooms[0].climate.as_ref().unwrap();
    assert_eq!(c.co2.as_ref().unwrap().0.as_ref(), "sensor.co2");
    assert_eq!(c.values.len(), 1);
    assert_eq!(to_ron_string(&back), text);
}

/// P4.3.1: a station binds a device (or a manual list) and the values shown, in order.
#[test]
fn station_binding_roundtrips() {
    let text = with(|h| {
        let mut o = h.floors[0].objects[0].clone();
        o.id = "station".into();
        o.kind = ObjectKind::Sensor(SensorKind::Station);
        o.pos = (-3.0, -3.0, 0.0); // outdoors
        o.station = Some(StationBinding {
            device: Some("dev1".into()),
            entities: vec![Entity("sensor.t".into()), Entity("sensor.wind".into())],
            shown: vec![Entity("sensor.wind".into()), Entity("sensor.t".into())],
            profile: None,
        });
        h.floors[0].objects.push(o);
    });
    assert!(text.contains("Station"), "{text}");
    let back = from_ron_str(&text).unwrap();
    let st = back.floors[0]
        .objects
        .iter()
        .find(|o| o.id.as_str() == "station")
        .unwrap();
    let b = st.station.as_ref().unwrap();
    assert_eq!(b.shown[0].0.as_ref(), "sensor.wind");
    assert_eq!(to_ron_string(&back), text);
}

/// P7.8.2: `"<source>:<entity>"` names an entity of another source; no prefix is source 0.
#[test]
fn entity_with_source_prefix_parses() {
    use floorlight_protocol::{EntityRef, SourceId};
    assert_eq!(
        Entity("light.a".into()).to_ref(),
        EntityRef::new(SourceId(0), "light.a")
    );
    assert_eq!(
        Entity("2:sensor.cpu".into()).to_ref(),
        EntityRef::new(SourceId(2), "sensor.cpu")
    );
    // not a number: kept as it is (HA ids never contain ':')
    assert_eq!(
        Entity("x:sensor.a".into()).to_ref(),
        EntityRef::new(SourceId(0), "x:sensor.a")
    );
    for r in [
        EntityRef::new(SourceId(0), "light.a"),
        EntityRef::new(SourceId(3), "binary_sensor.kuma_web"),
    ] {
        assert_eq!(Entity::from_ref(&r).to_ref(), r);
    }
    assert_eq!(
        &*Entity::from_ref(&EntityRef::new(SourceId(0), "light.a")).0,
        "light.a"
    );
}

/// P9.1 (ADR 0051): a house without outdoor rooms is written exactly as before; the
/// field only appears when it is set.
#[test]
fn old_files_round_trip_without_outdoor() {
    for name in ["minimal", "devices", "bench"] {
        let text = std::fs::read_to_string(format!(
            "{}/../../examples/houses/{name}.ron",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let h = from_ron_str(&text).unwrap();
        assert!(h.floors.iter().flat_map(|f| &f.rooms).all(|r| !r.outdoor));
        let once = to_ron_string(&h);
        assert!(!once.contains("outdoor"), "{name}");
        assert_eq!(once, to_ron_string(&from_ron_str(&once).unwrap()), "{name}");
    }
}

/// Review M7: the example houses are written byte for byte as 1.0.2 wrote them (fixtures
/// made with the 1.0.2 code, before outdoor rooms existed).
#[test]
fn old_files_are_written_as_1_0_2_wrote_them() {
    for (name, golden) in [
        ("minimal", include_str!("fixtures/minimal.1.0.2.ron")),
        ("devices", include_str!("fixtures/devices.1.0.2.ron")),
    ] {
        let text = std::fs::read_to_string(format!(
            "{}/../../examples/houses/{name}.ron",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        // 1.3 writes schema 2 (ADR 0067); nothing else changes
        let golden = golden.replacen("schema: 1,", "schema: 2,", 1);
        assert_eq!(
            to_ron_string(&from_ron_str(&text).unwrap()),
            golden,
            "{name}"
        );
        assert_eq!(
            to_ron_string(&from_ron_str(&golden).unwrap()),
            golden,
            "{name}"
        );
    }
}

/// P9.1: `outdoor: true` survives a round trip.
#[test]
fn outdoor_flag_roundtrips() {
    let text = with(|h| h.floors[0].rooms[0].outdoor = true);
    assert!(text.contains("outdoor: true"), "{text}");
    let h = from_ron_str(&text).unwrap();
    assert!(h.floors[0].rooms[0].outdoor);
    assert_eq!(to_ron_string(&h), text);
}

/// P9.1: an outdoor room needs at least 3 nodes like any room.
#[test]
fn outdoor_room_needs_three_nodes() {
    let text = with(|h| {
        let r = &mut h.floors[0].rooms[0];
        r.outdoor = true;
        r.boundary.truncate(2);
    });
    assert_eq!(invalid_id(&text), "r1");
}

/// A terrace south of the minimal house: an outdoor room on the house wall's nodes and two
/// new ones, without walls of its own.
fn with_terrace() -> House {
    let text = minimal_text()
        .replacen(
            "\"n4\": (0.0, 4.0),",
            "\"n4\": (0.0, 4.0), \"t1\": (5.0, 6.5), \"t2\": (0.0, 6.5),",
            1,
        )
        .replacen(
            "boundary: [\"n1\", \"n2\", \"n3\", \"n4\"]),",
            "boundary: [\"n1\", \"n2\", \"n3\", \"n4\"]),\n Room(id: \"terrace\", name: \"Terrace\", boundary: [\"n4\", \"n3\", \"t1\", \"t2\"], outdoor: true),",
            1,
        );
    from_ron_str(&text).unwrap()
}

/// P9.1: an outdoor room needs no walls: a terrace next to the house builds a floor slab
/// and nothing else.
#[test]
fn outdoor_room_without_walls_builds_geometry() {
    let h = with_terrace();
    assert!(h.floors[0].rooms[1].outdoor);
    let geo = build_geometry(&h).unwrap();
    let floor = &geo.floors[0].meshes.floor;
    // the terrace's slab reaches y = 6.5, the walls stay where they were
    assert!(floor.positions.iter().any(|p| (p[1] - 6.5).abs() < 1e-5));
    assert!(
        geo.floors[0]
            .walls
            .mesh
            .positions
            .iter()
            .all(|p| p[1] < 4.2)
    );
}

/// ADR 0067: a schema-1 file (written by 1.0–1.2) migrates to schema 2 on load: every
/// field stays as it was, and saving writes `schema: 2`.
#[test]
fn schema_1_file_migrates_to_2() {
    for golden in [
        include_str!("fixtures/minimal.1.0.2.ron"),
        include_str!("fixtures/devices.1.0.2.ron"),
    ] {
        assert_eq!(schema_of(golden).unwrap(), 1);
        let h = from_ron_str(golden).unwrap();
        assert_eq!(h.schema, 2);
        let out = to_ron_string(&h);
        assert!(out.contains("schema: 2,"), "{out}");
        assert_eq!(out, golden.replacen("schema: 1,", "schema: 2,", 1));
    }
}

/// ADR 0067: a file newer than this build is refused with the clear message, not a parse
/// error on a field or variant it does not know.
#[test]
fn newer_schema_is_refused_with_clear_message() {
    let text = minimal_text().replacen("schema: 2", "schema: 3", 1);
    let err = from_ron_str(&text).unwrap_err();
    assert_eq!(err, HouseError::UnsupportedSchema { found: 3 });
    assert!(err.to_string().contains("schema 1 to 2"), "{err}");
}
