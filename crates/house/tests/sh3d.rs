//! Sweet Home 3D import (P2.4.1). The fixture is written by the test into an in-memory
//! zip (CC0; no binary file in the repo).
#![cfg(feature = "import-sh3d")]

use std::io::Write;

use floorlight_house::import::sh3d::Sh3dImporter;
use floorlight_house::import::{ImportError, Importer};
use floorlight_house::*;

fn sh3(home_xml: Option<&str>) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let opts: zip::write::SimpleFileOptions = Default::default();
        z.start_file("Home", opts).unwrap();
        z.write_all(b"serialized java object, ignored").unwrap();
        if let Some(x) = home_xml {
            z.start_file("Home.xml", opts).unwrap();
            z.write_all(x.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }
    buf.into_inner()
}

/// Two levels; a 500 × 400 cm room on the ground floor with a door (mirrored = right
/// hinge) and a window, a sofa rotated by 90°, a room, and things floorlight ignores.
const HOME: &str = r#"<?xml version="1.0"?>
<home version="7200" wallHeight="250">
  <property name="com.eteks.sweethome3d.SweetHome3D.FrameMaximized" value="true"/>
  <level id="lvl0" name="Ground" elevation="0" floorThickness="12" height="250" elevationIndex="0"/>
  <level id="lvl1" name="Upper" elevation="250" floorThickness="12" height="240" elevationIndex="0"/>
  <camera attribute="topCamera" x="0" y="0" z="0" yaw="0" pitch="0" fieldOfView="1"/>
  <wall id="w0" level="lvl0" xStart="0" yStart="0" xEnd="500" yEnd="0" thickness="20" height="250"/>
  <wall id="w1" level="lvl0" xStart="500" yStart="0" xEnd="500" yEnd="400" thickness="20" height="250"/>
  <wall id="w2" level="lvl0" xStart="500.4" yStart="400" xEnd="0" yEnd="400" thickness="20"/>
  <wall id="w3" level="lvl0" xStart="0" yStart="400" xEnd="0" yEnd="0" thickness="20"/>
  <wall id="u0" level="lvl1" xStart="0" yStart="0" xEnd="300" yEnd="0" thickness="15"/>
  <doorOrWindow level="lvl0" name="Door" x="150" y="0" elevation="0" width="90" depth="20" height="210" angle="0" doorOrWindow="true" modelMirrored="true"/>
  <doorOrWindow level="lvl0" name="Window" x="500" y="200" elevation="90" width="120" depth="20" height="120" angle="1.5707964"/>
  <doorOrWindow level="lvl0" name="Lost" x="250" y="200" elevation="0" width="90" depth="20" height="210" angle="0"/>
  <pieceOfFurniture level="lvl0" name="Sofa" x="250" y="300" elevation="0" width="200" depth="90" height="80" angle="1.5707964"/>
  <furnitureGroup level="lvl0" name="Group">
    <pieceOfFurniture level="lvl0" name="Chair" x="100" y="100" width="45" depth="50" height="90"/>
  </furnitureGroup>
  <room level="lvl0" name="Living">
    <point x="0" y="0"/><point x="500" y="0"/><point x="500" y="400"/><point x="0" y="400"/>
  </room>
  <label text="hello" x="10" y="10"/>
  <dimensionLine xStart="0" yStart="0" xEnd="1" yEnd="1" offset="10"/>
</home>"#;

#[test]
fn two_levels_walls_door_window_room_furniture() {
    let imp = Sh3dImporter::default();
    assert_eq!(imp.id(), "sh3d");
    assert!(imp.extensions().contains(&"sh3"));
    let out = imp.import(&sh3(Some(HOME))).unwrap();
    let (h, r) = (&out.house, &out.report);
    assert_eq!(
        (r.floors, r.walls, r.openings, r.rooms, r.objects),
        (2, 5, 2, 1, 2)
    );
    assert_eq!(r.skipped.get("doorOrWindow-without-wall"), Some(&1));
    assert_eq!(r.skipped.get("label"), Some(&1));
    assert_eq!(
        r.skipped.get("camera"),
        None,
        "settings are not reported (review M9)"
    );
    let g = &h.floors[0];
    assert_eq!(
        (g.name.as_str(), g.elevation, g.height),
        ("Ground", 0.0, 2.5)
    );
    assert_eq!(h.floors[1].elevation, 2.5);
    assert_eq!(h.floors[1].height, 2.4);
    // shared corners: 4 walls on 4 nodes (500.4 merges with 500 within 1 cm)
    assert_eq!(g.nodes.len(), 4);
    // SH3D y points down: (500, 400) cm is (5, -4) m
    assert!(
        g.nodes
            .values()
            .any(|&(x, y)| (x - 5.0).abs() < 1e-3 && (y + 4.0).abs() < 1e-3)
    );
    let openings: Vec<&Opening> = g.walls.iter().flat_map(|w| &w.openings).collect();
    let door = openings
        .iter()
        .find(|o| o.kind == OpeningKind::Door)
        .unwrap();
    assert_eq!(door.hinge, Hinge::Right, "modelMirrored");
    assert!(
        (door.width - 0.9).abs() < 1e-4 && (door.offset - 1.05).abs() < 1e-3,
        "{door:?}"
    );
    let window = openings
        .iter()
        .find(|o| o.kind == OpeningKind::Window)
        .unwrap();
    assert!((window.sill - 0.9).abs() < 1e-4);
    assert_eq!(g.rooms.len(), 1);
    assert_eq!(g.rooms[0].name, "Living");
    assert_eq!(g.rooms[0].boundary.len(), 4);
    let sofa = g.objects.iter().find(|o| o.size.0 == 2.0).unwrap();
    assert_eq!(sofa.kind, ObjectKind::Box);
    assert!(
        (sofa.yaw + 90.0).abs() < 1e-3,
        "angle → yaw sign flips: {}",
        sofa.yaw
    );
    assert!((sofa.pos.1 + 3.0).abs() < 1e-4);
    validate(h).unwrap();
}

#[test]
fn result_builds_geometry() {
    let out = Sh3dImporter::default().import(&sh3(Some(HOME))).unwrap();
    build_geometry(&out.house).unwrap();
}

#[test]
fn not_a_zip() {
    assert!(matches!(
        Sh3dImporter::default().import(b"hello"),
        Err(ImportError::NotAZip(_))
    ));
}

#[test]
fn zip_without_home_xml() {
    let err = Sh3dImporter::default().import(&sh3(None)).unwrap_err();
    assert!(matches!(err, ImportError::NoHomeXml));
    assert!(err.to_string().contains("5.3"), "{err}");
}

/// Review focus 5: broken numbers and zero-length walls are skipped and counted.
#[test]
fn nan_and_zero_length_are_skipped() {
    let xml = r#"<home wallHeight="250">
      <wall xStart="0" yStart="0" xEnd="400" yEnd="0" thickness="20"/>
      <wall xStart="0" yStart="0" xEnd="0" yEnd="0" thickness="20"/>
      <wall xStart="NaN" yStart="0" xEnd="100" yEnd="0" thickness="20"/>
      <wall xStart="0" yStart="0" xEnd="1e30" yEnd="0" thickness="20"/>
      <pieceOfFurniture x="inf" y="0" width="10" depth="10" height="10"/>
      <pieceOfFurniture x="10" y="0" width="0" depth="10" height="10"/>
    </home>"#;
    let out = Sh3dImporter::default().import(&sh3(Some(xml))).unwrap();
    assert_eq!(out.report.walls, 1);
    assert_eq!(out.report.skipped.get("wall-invalid"), Some(&3));
    assert_eq!(out.report.skipped.get("pieceOfFurniture-invalid"), Some(&2));
    assert_eq!(out.house.floors.len(), 1, "no levels: one floor");
    validate(&out.house).unwrap();
    build_geometry(&out.house).unwrap();
}

#[test]
fn unknown_elements_are_counted() {
    let xml = r#"<home><polyline/><polyline/><environment/></home>"#;
    let out = Sh3dImporter::default().import(&sh3(Some(xml))).unwrap();
    assert_eq!(out.report.skipped.get("polyline"), Some(&2));
    assert_eq!(
        out.report.skipped.get("environment"),
        None,
        "a setting (review M9)"
    );
}

#[test]
fn broken_xml_is_an_error() {
    let err = Sh3dImporter::default()
        .import(&sh3(Some("<home><wall")))
        .unwrap_err();
    assert!(matches!(err, ImportError::Xml(_)));
}

/// Phase 2 review I1: a deflate bomb (or any huge Home.xml) is refused before it fills
/// memory.
#[test]
fn oversized_home_xml_is_refused() {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        z.start_file("Home.xml", zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(b"<home>").unwrap();
        let zeros = vec![b' '; 1 << 20];
        for _ in 0..4 {
            z.write_all(&zeros).unwrap();
        }
        z.write_all(b"</home>").unwrap();
        z.finish().unwrap();
    }
    let bytes = buf.into_inner();
    assert!(bytes.len() < 64 * 1024, "compresses well: {}", bytes.len());
    let small = Sh3dImporter::with_limits(1 << 20, 1000);
    let err = small.import(&bytes).unwrap_err();
    assert!(matches!(err, ImportError::TooLarge(_)), "{err:?}");
    // too many elements
    let mut xml = String::from("<home>");
    for i in 0..50 {
        xml.push_str(&format!(
            r#"<pieceOfFurniture x="{i}" y="0" width="10" depth="10" height="10"/>"#
        ));
    }
    xml.push_str("</home>");
    let err = Sh3dImporter::with_limits(1 << 20, 20)
        .import(&sh3(Some(&xml)))
        .unwrap_err();
    assert!(matches!(err, ImportError::TooLarge(_)), "{err:?}");
    // the default importer handles normal files
    assert!(Sh3dImporter::default().import(&sh3(Some(&xml))).is_ok());
}

/// Phase 2 review I5: SH3D rooms follow the inner wall faces (half a wall thickness away
/// from the centre lines) and may come before the walls in the file; their corners still
/// snap to the wall nodes.
#[test]
fn rooms_on_inner_faces_snap_to_wall_nodes() {
    let xml = r#"<home wallHeight="250">
      <room name="Inner"><point x="10" y="10"/><point x="490" y="10"/><point x="490" y="390"/><point x="10" y="390"/></room>
      <wall xStart="0" yStart="0" xEnd="500" yEnd="0" thickness="20"/>
      <wall xStart="500" yStart="0" xEnd="500" yEnd="400" thickness="20"/>
      <wall xStart="500" yStart="400" xEnd="0" yEnd="400" thickness="20"/>
      <wall xStart="0" yStart="400" xEnd="0" yEnd="0" thickness="20"/>
    </home>"#;
    let out = Sh3dImporter::default().import(&sh3(Some(xml))).unwrap();
    let f = &out.house.floors[0];
    assert_eq!(f.nodes.len(), 4, "no orphan room nodes");
    assert_eq!(f.rooms.len(), 1);
    assert_eq!(exterior_walls_of(f), 4, "the room borders all four walls");
}

fn exterior_walls_of(f: &Floor) -> usize {
    floorlight_house::edit::exterior_walls(f).len()
}

/// Phase 2 review M9: settings-like elements are not reported as skipped, and furniture in
/// a group without its own level lands on the group's level.
#[test]
fn harmless_elements_are_not_skipped_and_groups_keep_their_level() {
    let xml = r#"<home wallHeight="250">
      <property name="x" value="y"/><camera attribute="topCamera"/><observerCamera attribute="observerCamera"/>
      <environment/><compass x="0" y="0" diameter="100"/><textStyle attribute="areaStyle" fontSize="24"/>
      <level id="l0" name="Ground" elevation="0" height="250"/>
      <level id="l1" name="Upper" elevation="250" height="250"/>
      <furnitureGroup level="l1" name="G"><pieceOfFurniture x="10" y="10" width="40" depth="40" height="40"/></furnitureGroup>
      <label text="hi"/>
    </home>"#;
    let out = Sh3dImporter::default().import(&sh3(Some(xml))).unwrap();
    let skipped: Vec<&str> = out.report.skipped.keys().map(|k| &**k).collect();
    assert_eq!(skipped, ["label"], "only real content counts as skipped");
    assert_eq!(out.house.floors[1].objects.len(), 1, "the group's level");
    assert!(out.house.floors[0].objects.is_empty());
}
