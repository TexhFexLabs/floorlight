//! An importer of your own (docs/dev/extending.md): turns a file into a house. This one
//! reads a "W×D" text (`5x4`) into a single rectangular room.
//! Build: `cargo build -p floorlight-house --example custom_importer`.

use floorlight_house::import::{Import, ImportError, ImportReport, Importer};

struct Rectangle;

impl Importer for Rectangle {
    fn id(&self) -> &'static str {
        "rectangle"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["rect"]
    }
    fn import(&self, bytes: &[u8]) -> Result<Import, ImportError> {
        let text = std::str::from_utf8(bytes).map_err(|e| ImportError::Xml(e.to_string()))?;
        let (w, d) = text
            .trim()
            .split_once('x')
            .and_then(|(w, d)| Some((w.parse::<f32>().ok()?, d.parse::<f32>().ok()?)))
            .ok_or_else(|| ImportError::Xml("expected WxD".into()))?;
        let ron = format!(
            r#"House(schema: 1, name: "Rectangle", north_deg: 0.0, units: Metric, floors: [
                Floor(id: "eg", name: "Ground floor", elevation: 0.0, height: 2.6,
                  nodes: {{"a": (0.0, 0.0), "b": ({w}, 0.0), "c": ({w}, {d}), "d": (0.0, {d})}},
                  walls: [
                    Wall(id: "w1", from: "a", to: "b", thickness: 0.24, openings: []),
                    Wall(id: "w2", from: "b", to: "c", thickness: 0.24, openings: []),
                    Wall(id: "w3", from: "c", to: "d", thickness: 0.24, openings: []),
                    Wall(id: "w4", from: "d", to: "a", thickness: 0.24, openings: []),
                  ],
                  rooms: [Room(id: "r1", name: "Room", boundary: ["a", "b", "c", "d"])],
                  objects: [])], views: [])"#
        );
        let house =
            floorlight_house::from_ron_str(&ron).map_err(|e| ImportError::Xml(e.to_string()))?;
        let report = ImportReport {
            floors: 1,
            walls: 4,
            rooms: 1,
            ..ImportReport::default()
        };
        Ok(Import { house, report })
    }
}

fn main() {
    let imp = Rectangle.import(b"5x4").expect("a house");
    println!(
        "{} floor(s), {} walls",
        imp.house.floors.len(),
        imp.report.walls
    );
}
