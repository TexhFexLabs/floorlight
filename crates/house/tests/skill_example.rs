//! The worked example of the AI floor-plan skill (`skills/floorlight-floorplan/`) is a
//! valid house: it parses, its geometry builds, and `format.md` shows exactly this file.

const EXAMPLE: &str = include_str!("../../../skills/floorlight-floorplan/example.ron");
const FORMAT: &str = include_str!("../../../skills/floorlight-floorplan/format.md");

#[test]
fn skill_example_is_a_valid_house() {
    let house = floorlight_house::from_ron_str(EXAMPLE).unwrap_or_else(|e| panic!("{e}"));
    floorlight_house::build_geometry(&house).unwrap_or_else(|e| panic!("{e}"));
    // F7: the example shows the double casement window
    assert!(
        house.floors[0]
            .walls
            .iter()
            .flat_map(|w| &w.openings)
            .any(|o| o.kind == floorlight_house::OpeningKind::DoubleWindow)
    );
    assert!(
        FORMAT.contains(EXAMPLE.trim_end()),
        "format.md must show example.ron unchanged"
    );
}

const TERRACE: &str = include_str!("../../../skills/floorlight-floorplan/example-terrace.ron");

/// Review M7: the terrace snippet of `format.md` is the worked example plus an outdoor
/// room; the file loads, the terrace is outdoor and unroofed, and the snippet's lines are
/// the file's lines.
#[test]
fn skill_terrace_example_is_a_valid_house() {
    let house = floorlight_house::from_ron_str(TERRACE).unwrap_or_else(|e| panic!("{e}"));
    let f = &house.floors[0];
    let terrace = f.rooms.iter().find(|r| r.outdoor).expect("an outdoor room");
    assert_eq!(terrace.id.as_str(), "r_terrace");
    floorlight_house::build_geometry(&house).unwrap_or_else(|e| panic!("{e}"));
    for line in [
        "\"t1\": (7.0, 7.5),",
        "\"t2\": (4.0, 7.5),",
        "Room(id: \"r_terrace\", name: \"Terrace\", boundary: [\"e\", \"d\", \"t1\", \"t2\"], outdoor: true),",
    ] {
        assert!(TERRACE.contains(line), "example-terrace.ron lacks {line}");
        assert!(FORMAT.contains(line), "format.md lacks {line}");
    }
}
