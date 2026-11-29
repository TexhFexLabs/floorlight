//! Doors and windows in the editor's plan view: seen from above at full wall height, the
//! lintel hides every opening, so the plan overlay draws floor-plan symbols for them.

use floorlight_house::{OpeningKind, from_ron_str};
use floorlight_ui::editor::symbols::{OpeningSymbol, opening_symbols};
use glam::Vec2;

fn close(a: Vec2, b: Vec2) -> bool {
    a.distance(b) < 1e-4
}

fn symbols() -> Vec<OpeningSymbol> {
    let h = from_ron_str(include_str!("../../../examples/houses/devices.ron")).unwrap();
    let mut out = Vec::new();
    opening_symbols(&h.floors[0], &mut out);
    out
}

#[test]
fn every_opening_gets_a_symbol() {
    let h = from_ron_str(include_str!("../../../examples/houses/devices.ron")).unwrap();
    let f = &h.floors[0];
    let mut s = Vec::new();
    opening_symbols(f, &mut s);
    let count = |k: OpeningKind| {
        f.walls
            .iter()
            .flat_map(|w| &w.openings)
            .filter(|o| o.kind == k)
            .count()
    };
    assert!(count(OpeningKind::Door) >= 2 && count(OpeningKind::Window) >= 1);
    for k in [OpeningKind::Door, OpeningKind::Window] {
        assert_eq!(s.iter().filter(|s| s.kind == k).count(), count(k), "{s:?}");
    }
}

#[test]
fn door_symbol_sits_in_its_wall_and_swings_to_its_side() {
    let s = symbols();
    // d1: wall n1 (0,0) → n2 (6,0), offset 0.6, width 0.9, hinge left, swing inward
    let d1 = &s[0];
    assert!(close(d1.start, Vec2::new(0.6, 0.0)), "{d1:?}");
    assert!(close(d1.end, Vec2::new(1.5, 0.0)), "{d1:?}");
    assert!((d1.thickness - 0.24).abs() < 1e-6);
    assert!(close(d1.hinge, Vec2::new(0.6, 0.0)));
    // inward = the wall's left side looking from n1 to n2 = +y
    assert!(close(d1.open_dir, Vec2::Y), "{d1:?}");
    // d2: offset 3.6, hinge right, swing outward → hinge at 4.5, opens to −y
    let d2 = &s[1];
    assert!(close(d2.hinge, Vec2::new(4.5, 0.0)), "{d2:?}");
    assert!(close(d2.open_dir, Vec2::NEG_Y), "{d2:?}");
}
