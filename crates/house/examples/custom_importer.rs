//! A minimal [`Importer`]: a line format `wall x1 y1 x2 y2` (metres) becomes one floor
//! with walls. Real importers (SH3D) sit behind a cargo feature; see `docs/dev/extending.md`.

use std::collections::BTreeMap;

use floorlight_house::import::{Import, ImportError, ImportReport, Importer};
use floorlight_house::model::{Floor, FloorId, House, NodeId, Units, Wall, WallId, validate};

struct LineWalls;

impl Importer for LineWalls {
    fn id(&self) -> &'static str {
        "line-walls"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["walls"]
    }

    fn import(&self, bytes: &[u8]) -> Result<Import, ImportError> {
        let text =
            std::str::from_utf8(bytes).map_err(|e| ImportError::Unsupported(e.to_string()))?;
        let mut report = ImportReport::default();
        let mut nodes = BTreeMap::new();
        let mut walls = Vec::new();
        for line in text.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            let nums: Option<Vec<f32>> = parts.iter().skip(1).map(|p| p.parse().ok()).collect();
            match (parts.first(), nums.as_deref()) {
                (Some(&"wall"), Some(&[x1, y1, x2, y2])) => {
                    let n = walls.len();
                    let (a, b) = (
                        NodeId::from(format!("n{n}a").as_str()),
                        NodeId::from(format!("n{n}b").as_str()),
                    );
                    nodes.insert(a.clone(), (x1, y1));
                    nodes.insert(b.clone(), (x2, y2));
                    walls.push(Wall {
                        id: WallId::from(format!("w{n}").as_str()),
                        from: a,
                        to: b,
                        thickness: 0.2,
                        height: None,
                        openings: Vec::new(),
                    });
                    report.walls += 1;
                }
                (None, _) => {}
                _ => report.skip("unknown line"),
            }
        }
        report.floors = 1;
        let house = House {
            area_map: Vec::new(),
            energy: None,
            people: Vec::new(),
            schema: 1,
            name: "Imported".into(),
            north_deg: 0.0,
            units: Units::Metric,
            floors: vec![Floor {
                underlay: None,
                voids: Vec::new(),
                id: FloorId::from("ground"),
                name: "Ground".into(),
                elevation: 0.0,
                height: 2.5,
                nodes,
                walls,
                rooms: Vec::new(),
                objects: Vec::new(),
                measurements: Vec::new(),
                roof: None,
            }],
            views: Vec::new(),
            triggers: Vec::new(),
        };
        validate(&house).map_err(ImportError::Invalid)?;
        Ok(Import { house, report })
    }
}

fn main() {
    let import = LineWalls
        .import(b"wall 0 0 4 0\nwall 4 0 4 3\nroof 1 2\n")
        .expect("valid input");
    assert_eq!(import.report.walls, 2);
    println!(
        "{} walls, skipped {:?}",
        import.report.walls, import.report.skipped
    );
}
