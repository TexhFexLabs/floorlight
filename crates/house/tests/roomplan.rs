//! RoomPlan import (ADR 0074). The fixtures are written from Apple's documented
//! `CapturedRoom` / `CapturedStructure` schema (Codable JSON); no real scans.
#![cfg(feature = "import-roomplan")]

use floorlight_house::import::roomplan::{MAX_JSON_BYTES, RoomPlanImporter, from_json};
use floorlight_house::import::{ImportError, Importer, import_bytes};
use floorlight_house::*;

const SINGLE: &str = include_str!("fixtures/roomplan/single_room.json");
const STRUCTURE: &str = include_str!("fixtures/roomplan/structure_two_rooms.json");
const STORIES: &str = include_str!("fixtures/roomplan/two_stories.json");

fn node(f: &Floor, id: &NodeId) -> (f32, f32) {
    f.nodes[id]
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn one_room_becomes_four_walls_on_shared_corners() {
    let i = from_json(SINGLE.as_bytes()).unwrap();
    let f = &i.house.floors[0];
    assert_eq!(i.house.floors.len(), 1);
    assert_eq!(f.walls.len(), 4);
    assert_eq!(f.nodes.len(), 4, "the wall ends meet in 4 corners");
    assert!(close(f.height, 2.5));
    // plan y is -z: the room spans x 0..4, y 0..3
    let mut xs: Vec<f32> = f.nodes.values().map(|p| p.0).collect();
    let mut ys: Vec<f32> = f.nodes.values().map(|p| p.1).collect();
    xs.sort_by(f32::total_cmp);
    ys.sort_by(f32::total_cmp);
    assert!(close(xs[0], 0.0) && close(xs[3], 4.0), "{xs:?}");
    assert!(close(ys[0], 0.0) && close(ys[3], 3.0), "{ys:?}");
    assert!(build_geometry(&i.house).is_ok());
}

#[test]
fn the_door_sits_on_its_parent_wall_and_the_window_on_the_nearest() {
    let i = from_json(SINGLE.as_bytes()).unwrap();
    let f = &i.house.floors[0];
    let all: Vec<(&Wall, &Opening)> = f
        .walls
        .iter()
        .flat_map(|w| w.openings.iter().map(move |o| (w, o)))
        .collect();
    assert_eq!(all.len(), 2);
    let (dw, door) = all
        .iter()
        .find(|(_, o)| o.kind == OpeningKind::Door)
        .unwrap();
    assert!(close(door.width, 0.9) && close(door.height, 2.0) && close(door.sill, 0.0));
    // the door's centre is 1 m from the wall's start at x = 0
    let a = node(f, &dw.from);
    let b = node(f, &dw.to);
    let start: f32 = if a.0 < b.0 { 0.0 } else { 4.0 };
    let centre_from_start = (door.offset + door.width / 2.0 - (1.0 - start).abs()).abs();
    assert!(centre_from_start < 0.01, "offset {}", door.offset);
    let (_, win) = all
        .iter()
        .find(|(_, o)| o.kind == OpeningKind::Window)
        .unwrap();
    assert!(close(win.sill, 0.9) && close(win.width, 1.2), "{win:?}");
}

#[test]
fn the_room_comes_from_the_floor_polygon_and_gets_its_section_name() {
    let i = from_json(SINGLE.as_bytes()).unwrap();
    let f = &i.house.floors[0];
    assert_eq!(f.rooms.len(), 1);
    assert_eq!(f.rooms[0].name, "Bedroom");
    assert_eq!(f.rooms[0].boundary.len(), 4);
    assert_eq!(f.nodes.len(), 4, "room corners snap to the wall nodes");
}

#[test]
fn objects_become_presets_or_boxes_on_the_floor() {
    let i = from_json(SINGLE.as_bytes()).unwrap();
    let objs = &i.house.floors[0].objects;
    assert_eq!(objs.len(), 3);
    let bed = objs
        .iter()
        .find(|o| o.kind == ObjectKind::Preset("bed_double".into()))
        .unwrap();
    assert!(close(bed.pos.0, 1.2) && close(bed.pos.1, 2.0) && close(bed.pos.2, 0.0));
    assert!(close(bed.size.0, 1.6) && close(bed.size.1, 2.0) && close(bed.size.2, 0.6));
    let table = objs
        .iter()
        .find(|o| o.kind == ObjectKind::Preset("dining_table".into()))
        .unwrap();
    // its x axis runs along world -z = plan +y: 90 degrees
    assert!(close(table.yaw, 90.0), "{}", table.yaw);
    assert!(
        objs.iter().any(|o| o.kind == ObjectKind::Box),
        "washer-dryer"
    );
    assert_eq!(i.report.skipped.get("object-washerDryer-as-box"), Some(&1));
}

#[test]
fn a_structure_keeps_the_shared_wall_once_and_names_both_rooms() {
    let i = from_json(STRUCTURE.as_bytes()).unwrap();
    let f = &i.house.floors[0];
    assert_eq!(f.walls.len(), 7, "4 + 4 walls, the shared one once");
    assert_eq!(f.nodes.len(), 6);
    let mut names: Vec<&str> = f.rooms.iter().map(|r| r.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["Kitchen", "Living room"]);
    let kinds: Vec<OpeningKind> = f
        .walls
        .iter()
        .flat_map(|w| w.openings.iter().map(|o| o.kind))
        .collect();
    assert_eq!(
        kinds.iter().filter(|k| **k == OpeningKind::Door).count(),
        2,
        "{kinds:?}"
    );
    assert_eq!(
        kinds.iter().filter(|k| **k == OpeningKind::Window).count(),
        1
    );
    assert_eq!(i.report.skipped.get("opening-as-door"), Some(&1));
    let presets: Vec<String> = f
        .objects
        .iter()
        .filter_map(|o| match &o.kind {
            ObjectKind::Preset(p) => Some(p.to_string()),
            _ => None,
        })
        .collect();
    assert!(presets.contains(&"sofa_3".into()) && presets.contains(&"fridge".into()));
    assert!(build_geometry(&i.house).is_ok());
}

#[test]
fn two_stories_become_two_floors_with_their_contents() {
    let i = from_json(STORIES.as_bytes()).unwrap();
    assert_eq!(i.house.floors.len(), 2);
    let (g, u) = (&i.house.floors[0], &i.house.floors[1]);
    assert!(close(g.elevation, 0.0) && close(u.elevation, 2.8));
    assert!(close(u.height, 2.6));
    assert_eq!((g.walls.len(), u.walls.len()), (4, 4));
    // no floor surfaces: the wall loop makes one room per floor that has walls
    assert_eq!(g.rooms.len(), 1);
    let win = u.walls.iter().flat_map(|w| &w.openings).next().unwrap();
    assert!(close(win.sill, 1.0), "{win:?}");
    assert_eq!(g.objects.len(), 1, "the stairs");
    assert_eq!(u.objects.len(), 1, "the bed upstairs");
    assert!(close(u.objects[0].pos.2, 0.0));
}

#[test]
fn bad_input_is_refused_with_a_reason() {
    assert!(matches!(from_json(b"{"), Err(ImportError::Json(_))));
    assert!(matches!(from_json(b"[1,2]"), Err(ImportError::Json(_))));
    assert!(matches!(
        from_json(br#"{"name":"x"}"#),
        Err(ImportError::Json(_))
    ));
    assert!(matches!(
        from_json(br#"{"walls":[]}"#),
        Err(ImportError::Json(_))
    ));
    let big = vec![b' '; MAX_JSON_BYTES + 1];
    assert!(matches!(from_json(&big), Err(ImportError::TooLarge(_))));
    // a wall with a broken matrix is skipped, the rest imports
    let mut v: serde_json::Value = serde_json::from_str(SINGLE).unwrap();
    v["walls"][0]["transform"] = serde_json::json!([1, 2, 3]);
    let i = from_json(v.to_string().as_bytes()).unwrap();
    assert_eq!(i.house.floors[0].walls.len(), 3);
    assert_eq!(i.report.skipped.get("wall-invalid"), Some(&1));
}

#[test]
fn import_bytes_picks_the_importer_by_extension() {
    let i = import_bytes("scan.roomplan.json", SINGLE.as_bytes()).unwrap();
    assert_eq!(i.report.walls, 4);
    assert_eq!(i.report.rooms, 1);
    assert!(import_bytes("Scan.ROOMPLAN", SINGLE.as_bytes()).is_ok());
    assert_eq!(RoomPlanImporter.id(), "roomplan");
}
