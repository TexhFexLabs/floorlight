//! The worked example of the AI floor-plan skill (`skills/floorlight-floorplan/`) is a
//! valid house: it parses, its geometry builds, and `format.md` shows exactly this file.

const EXAMPLE: &str = include_str!("../../../skills/floorlight-floorplan/example.ron");
const FORMAT: &str = include_str!("../../../skills/floorlight-floorplan/format.md");

#[test]
fn skill_example_is_a_valid_house() {
    let house = floorlight_house::from_ron_str(EXAMPLE).unwrap_or_else(|e| panic!("{e}"));
    floorlight_house::build_geometry(&house).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        FORMAT.contains(EXAMPLE.trim_end()),
        "format.md must show example.ron unchanged"
    );
}
