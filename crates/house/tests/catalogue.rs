//! The object catalogue (P8.10.4, ADR 0046): ids, groups, old ids, looks.

use floorlight_house::presets::{CATALOGUE_IDS, Group, PRESETS, look_fits, preset};
use floorlight_house::shapes::{Lod, MeshData, build};
use floorlight_house::*;

fn obj(kind: ObjectKind, look: Option<&str>) -> Object {
    let mut o: Object = from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
        .unwrap()
        .floors[0]
        .objects[0]
        .clone();
    o.kind = kind;
    o.look = look.map(Into::into);
    o.points.clear();
    o
}

fn parts(o: &Object) -> Vec<Part> {
    let mut out = Vec::new();
    object_parts(o, &mut out);
    out
}

#[test]
fn every_catalogue_id_builds_within_u16() {
    assert!(CATALOGUE_IDS.len() >= 45, "{}", CATALOGUE_IDS.len());
    for id in CATALOGUE_IDS {
        let p = preset(id).unwrap_or_else(|| panic!("{id}"));
        assert_eq!(p.id, *id);
        for lod in [Lod::High, Lod::Low] {
            let mut verts = 0;
            for b in p.parts {
                if let Shape::Kit(def) = b.shape {
                    let mut m = MeshData::default();
                    build(def, lod, &mut m);
                    assert!(!m.indices.is_empty(), "{id}");
                    verts += m.vertices.len();
                }
            }
            assert!(verts < u16::MAX as usize, "{id}");
        }
    }
    assert!(
        PRESETS.iter().all(|p| !p.id.starts_with("draft_")),
        "the drafts became catalogue ids"
    );
}

#[test]
fn catalogue_has_every_group() {
    for g in Group::CATALOGUE {
        let n = CATALOGUE_IDS
            .iter()
            .filter(|id| preset(id).unwrap().group == *g)
            .count();
        assert!(n >= 4, "{g:?}: {n}");
    }
    for id in [
        "sofa_l_left",
        "sofa_u",
        "bed_box",
        "kitchen_l",
        "shower",
        "light_bar",
        "speaker_portable",
        "smoke",
    ] {
        assert!(CATALOGUE_IDS.contains(&id), "{id}");
    }
}

#[test]
fn old_preset_ids_map() {
    for (old, new) in [
        ("sofa", "sofa_3"),
        ("bed", "bed_double"),
        ("table", "dining_table"),
        ("kitchen", "kitchen_run"),
        ("cabinet", "wardrobe"),
        ("speaker", "speaker_tall"),
        ("tv", "tv"),
        ("soundbar", "soundbar"),
        ("server", "server"),
        ("thermostat", "thermostat"),
        ("draft_sofa_3", "sofa_3"),
    ] {
        assert_eq!(preset(old).map(|p| p.id), Some(new), "{old}");
    }
    // the device presets keep their moving and lit parts
    for id in ["blind", "garage_door", "fan"] {
        assert!(
            preset(id)
                .unwrap()
                .parts
                .iter()
                .any(|b| b.role == PartRole::Moving)
        );
    }
    for id in ["lock", "thermostat"] {
        assert!(
            preset(id)
                .unwrap()
                .parts
                .iter()
                .any(|b| b.role == PartRole::Emitter)
        );
    }
}

#[test]
fn look_must_match_kind() {
    let lamp = ObjectKind::Lamp(LampKind::TableLamp);
    let sensor = ObjectKind::Sensor(SensorKind::Generic);
    assert!(look_fits(&lamp, "table_globe"));
    assert!(look_fits(&sensor, "smoke"));
    assert!(look_fits(&ObjectKind::Server, "server"));
    assert!(!look_fits(&lamp, "sofa_3"));
    assert!(!look_fits(&lamp, "smoke"));
    assert!(!look_fits(&sensor, "pendant"));
    assert!(!look_fits(&ObjectKind::Box, "pendant"));
    assert!(!look_fits(&lamp, "no_such_id"));
    // a look of the wrong group draws the kind's default
    assert_eq!(
        parts(&obj(lamp.clone(), Some("sofa_3"))),
        parts(&obj(lamp.clone(), None))
    );
    // a fitting look draws its preset, and a lamp look keeps a lit part
    let globe = parts(&obj(lamp, Some("table_globe")));
    assert_eq!(globe.len(), preset("table_globe").unwrap().parts.len());
    assert!(globe.iter().any(|p| p.role == PartRole::Emitter));
    let smoke = parts(&obj(sensor, Some("smoke")));
    assert_eq!(smoke.len(), preset("smoke").unwrap().parts.len());
}

#[test]
fn missing_look_uses_kind_default() {
    use floorlight_house::presets::default_look;
    assert_eq!(
        default_look(&ObjectKind::Lamp(LampKind::Pendant)),
        Some("pendant")
    );
    assert_eq!(
        default_look(&ObjectKind::Sensor(SensorKind::Presence)),
        Some("sensor_motion")
    );
    assert_eq!(default_look(&ObjectKind::Server), Some("server"));
    // the LED strip keeps its polyline; a generic lamp and a station keep their boxes
    assert_eq!(default_look(&ObjectKind::Lamp(LampKind::LedStrip)), None);
    let k = ObjectKind::Lamp(LampKind::Pendant);
    assert_eq!(
        parts(&obj(k.clone(), None)),
        parts(&obj(k, Some("pendant")))
    );
}

#[test]
fn old_build_ignores_look() {
    // `look` is optional and not written when unset …
    let mut h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    assert!(!to_ron_string(&h).contains("look"));
    h.floors[0].objects[0].look = Some("table_globe".into());
    let text = to_ron_string(&h);
    assert!(text.contains(r#"look: Some("table_globe")"#), "{text}");
    assert_eq!(from_ron_str(&text).unwrap(), h);
    // … and a model without the field reads such a file: unknown fields are ignored
    let future = text.replace(r#"look: Some("table_globe")"#, "glint: Some(3)");
    let back = from_ron_str(&future).unwrap();
    assert_eq!(back.floors[0].objects[0].look, None);
}

/// P8.10.4: the editor sets a look of the kind's group; another group is refused.
#[test]
fn set_look_checks_the_kind() {
    use floorlight_house::edit::{EditCommand, EditStack, UNDO_DEPTH};
    let mut h = from_ron_str(include_str!("../../../examples/houses/minimal.ron")).unwrap();
    let mut s = EditStack::new(UNDO_DEPTH);
    let set = |look: Option<&str>| EditCommand::SetLook {
        floor: FloorId::from("eg"),
        id: ObjectId::from("lamp1"),
        look: look.map(Into::into),
    };
    s.apply(&mut h, set(Some("table_globe"))).unwrap();
    assert_eq!(h.floors[0].objects[0].look.as_deref(), Some("table_globe"));
    assert!(s.apply(&mut h, set(Some("sofa_3"))).is_err());
    s.apply(&mut h, set(None)).unwrap();
    assert_eq!(h.floors[0].objects[0].look, None);
    s.undo(&mut h);
    assert_eq!(h.floors[0].objects[0].look.as_deref(), Some("table_globe"));
}

/// P8.10.4: the library lists every catalogue object once, by group.
#[test]
fn library_groups_cover_the_catalogue() {
    use floorlight_house::edit::{LibraryGroup, library, library_groups};
    let groups = library_groups();
    assert_eq!(groups.first().map(|g| g.0), Some(LibraryGroup::Basic));
    let flat: Vec<ObjectKind> = groups.iter().flat_map(|g| g.1.clone()).collect();
    assert_eq!(flat, library());
    for id in CATALOGUE_IDS {
        let p = preset(id).unwrap();
        // lamps, sensors and the server are kinds with looks, not presets
        let as_preset = flat.contains(&ObjectKind::Preset((*id).into()));
        match p.group {
            Group::Lamps => assert!(!as_preset, "{id}"),
            Group::Sensors if *id != "thermostat" => assert!(!as_preset, "{id}"),
            _ if *id == "server" => assert!(flat.contains(&ObjectKind::Server)),
            _ => assert!(as_preset, "{id}"),
        }
    }
    assert!(flat.contains(&ObjectKind::Preset("blind".into())));
}
