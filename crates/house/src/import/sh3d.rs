//! Sweet Home 3D (`.sh3`) import (P2.4.1, ADR 0016): `Home.xml` inside the zip. Levels
//! become floors, walls a node graph, doors and windows openings on their wall, rooms
//! rooms, furniture boxes. SH3D measures in centimetres with y pointing down and angles in
//! radians clockwise on screen; floorlight uses metres, y up and yaw in degrees
//! counter-clockwise.

use std::collections::BTreeMap;
use std::io::Read;

use glam::Vec2;

use super::{Import, ImportError, ImportReport, Importer};
use crate::floors::build_floor_geometry;
use crate::model::{
    Floor, FloorId, Hinge, House, NodeId, Object, ObjectId, ObjectKind, Opening, OpeningId,
    OpeningKind, Room, RoomId, SCHEMA_VERSION, Swing, Units, Wall, WallId, validate,
};
use crate::walls::GeometryError;

/// Centimetres → metres.
const CM: f32 = 0.01;
/// Wall endpoints closer than this become one node (metres).
const MERGE_M: f32 = 0.01;
/// Room corners snap to wall nodes within this plus ~0.75 × the thickest wall (rooms in
/// SH3D follow the inner wall faces, half a thickness off the centre lines).
const ROOM_SNAP_M: f32 = 0.02;
/// Elements that hold view or display settings, not house content.
const SETTINGS: [&str; 12] = [
    "property",
    "camera",
    "observerCamera",
    "storedCamera",
    "environment",
    "compass",
    "textStyle",
    "print",
    "backgroundImage",
    "furnitureVisibleProperty",
    "texture",
    "material",
];

/// Coordinates beyond this are treated as broken (metres).
const MAX_COORD_M: f32 = 100_000.0;

/// Largest `Home.xml` read (bytes, after inflating).
pub const MAX_XML_BYTES: u64 = 32 << 20;
/// Most elements in `Home.xml`.
pub const MAX_ELEMENTS: usize = 20_000;

/// The Sweet Home 3D importer, with limits against hostile or broken files.
#[derive(Clone, Copy, Debug)]
pub struct Sh3dImporter {
    max_xml_bytes: u64,
    max_elements: usize,
}

impl Default for Sh3dImporter {
    fn default() -> Self {
        Self {
            max_xml_bytes: MAX_XML_BYTES,
            max_elements: MAX_ELEMENTS,
        }
    }
}

impl Sh3dImporter {
    /// An importer with other limits (tests).
    pub fn with_limits(max_xml_bytes: u64, max_elements: usize) -> Self {
        Self {
            max_xml_bytes,
            max_elements,
        }
    }
}

impl Importer for Sh3dImporter {
    fn id(&self) -> &'static str {
        "sh3d"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["sh3"]
    }

    fn import(&self, bytes: &[u8]) -> Result<Import, ImportError> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .map_err(|e| ImportError::NotAZip(e.to_string()))?;
        let entry = zip
            .by_name("Home.xml")
            .map_err(|_| ImportError::NoHomeXml)?;
        let too_large = || {
            ImportError::TooLarge(format!(
                "Home.xml is larger than {} MiB",
                self.max_xml_bytes >> 20
            ))
        };
        if entry.size() > self.max_xml_bytes {
            return Err(too_large());
        }
        // the header may lie: never inflate more than the limit
        let mut text = String::new();
        entry
            .take(self.max_xml_bytes + 1)
            .read_to_string(&mut text)
            .map_err(|e| ImportError::Xml(e.to_string()))?;
        if text.len() as u64 > self.max_xml_bytes {
            return Err(too_large());
        }
        from_home_xml_limited(&text, self.max_elements)
    }
}

fn num(n: roxmltree::Node<'_, '_>, key: &str) -> Option<f32> {
    n.attribute(key)?.trim().parse::<f32>().ok()
}

/// Centimetres → metres, rounded to 0.1 mm (so 240 cm is exactly 2.4 m), if sane.
fn finite_m(v: Option<f32>) -> Option<f32> {
    v.map(|v| (f64::from(v) * f64::from(CM) * 10_000.0).round() / 10_000.0)
        .map(|v| v as f32)
        .filter(|v| v.is_finite() && v.abs() < MAX_COORD_M)
}

/// The floor-coordinate point of SH3D `(x, y)` in centimetres.
fn point(n: roxmltree::Node<'_, '_>, kx: &str, ky: &str) -> Option<Vec2> {
    Some(Vec2::new(finite_m(num(n, kx))?, -finite_m(num(n, ky))?))
}

struct Builder {
    floors: Vec<Floor>,
    level_ids: Vec<String>,
    report: ImportReport,
}

impl Builder {
    /// The floor of an element: its own `level`, else the nearest group's (review M9).
    fn floor_of(&self, n: roxmltree::Node<'_, '_>) -> usize {
        n.ancestors()
            .find_map(|a| a.attribute("level"))
            .and_then(|l| self.level_ids.iter().position(|id| id == l))
            .unwrap_or(0)
    }

    /// The node at `p` on floor `fi`: an existing one within `tol`, or a new one.
    fn node(&mut self, fi: usize, p: Vec2, tol: f32) -> NodeId {
        let f = &mut self.floors[fi];
        let nearest = f
            .nodes
            .iter()
            .map(|(id, q)| (id, Vec2::from(*q).distance(p)))
            .filter(|(_, d)| *d < tol)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((id, _)) = nearest {
            return id.clone();
        }
        let id = NodeId(format!("n{}", f.nodes.len() + 1).into());
        f.nodes.insert(id.clone(), (p.x, p.y));
        id
    }

    fn wall(&mut self, n: roxmltree::Node<'_, '_>) {
        let fi = self.floor_of(n);
        let (Some(a), Some(b), Some(t)) = (
            point(n, "xStart", "yStart"),
            point(n, "xEnd", "yEnd"),
            finite_m(num(n, "thickness")),
        ) else {
            return self.report.skip("wall-invalid");
        };
        if a.distance(b) < MERGE_M || t <= 0.0 {
            return self.report.skip("wall-invalid");
        }
        let (from, to) = (self.node(fi, a, MERGE_M), self.node(fi, b, MERGE_M));
        if from == to {
            return self.report.skip("wall-invalid");
        }
        let f = &mut self.floors[fi];
        let height = finite_m(num(n, "height")).filter(|h| *h > 0.0 && (h - f.height).abs() > 1e-3);
        let id = WallId(format!("w{}", f.walls.len() + 1).into());
        f.walls.push(Wall {
            id,
            from,
            to,
            thickness: t,
            height,
            openings: Vec::new(),
        });
    }

    fn opening(&mut self, n: roxmltree::Node<'_, '_>) {
        let fi = self.floor_of(n);
        let (Some(c), Some(width), Some(height)) = (
            point(n, "x", "y"),
            finite_m(num(n, "width")),
            finite_m(num(n, "height")),
        ) else {
            return self.report.skip("doorOrWindow-invalid");
        };
        let depth = finite_m(num(n, "depth")).unwrap_or(0.2);
        let elevation = finite_m(num(n, "elevation")).unwrap_or(0.0).max(0.0);
        let angle = num(n, "angle").filter(|a| a.is_finite()).unwrap_or(0.0);
        if width <= 0.0 || height <= 0.0 {
            return self.report.skip("doorOrWindow-invalid");
        }
        let dir = Vec2::from_angle(-angle);
        let f = &self.floors[fi];
        let best = f
            .walls
            .iter()
            .enumerate()
            .filter_map(|(i, w)| {
                let a = Vec2::from(*f.nodes.get(&w.from)?);
                let b = Vec2::from(*f.nodes.get(&w.to)?);
                let len = a.distance(b);
                let d = (b - a) / len;
                let t = (c - a).dot(d);
                let off = (c - a).perp_dot(d).abs();
                let parallel = d.perp_dot(dir).abs() < 0.2;
                (parallel
                    && (0.0..=len).contains(&t)
                    && off <= w.thickness / 2.0 + depth / 2.0 + 0.05)
                    .then_some((i, t, off))
            })
            .min_by(|x, y| x.2.total_cmp(&y.2));
        let Some((wi, t, _)) = best else {
            return self.report.skip("doorOrWindow-without-wall");
        };
        let kind = if elevation < 0.05 {
            OpeningKind::Door
        } else {
            OpeningKind::Window
        };
        let prefix = if kind == OpeningKind::Door {
            "d"
        } else {
            "win"
        };
        let count = f.walls.iter().map(|w| w.openings.len()).sum::<usize>() + 1;
        let opening = Opening {
            id: OpeningId(format!("{prefix}{count}").into()),
            kind,
            offset: (t - width / 2.0).max(0.0),
            width,
            sill: elevation,
            height,
            hinge: if n.attribute("modelMirrored") == Some("true") {
                Hinge::Right
            } else {
                Hinge::Left
            },
            swing: Swing::Inward,
            contact: None,
            contact_right: None,
        };
        self.floors[fi].walls[wi].openings.push(opening);
    }

    fn room(&mut self, n: roxmltree::Node<'_, '_>) {
        let fi = self.floor_of(n);
        let pts: Option<Vec<Vec2>> = n
            .children()
            .filter(|c| c.has_tag_name("point"))
            .map(|c| point(c, "x", "y"))
            .collect();
        let Some(pts) = pts.filter(|p| p.len() >= 3) else {
            return self.report.skip("room-invalid");
        };
        let thickest = self.floors[fi]
            .walls
            .iter()
            .map(|w| w.thickness)
            .fold(0.0f32, f32::max);
        let tol = ROOM_SNAP_M + 0.75 * thickest;
        let mut boundary: Vec<NodeId> = Vec::new();
        for p in pts {
            let id = self.node(fi, p, tol);
            if boundary.last() != Some(&id) {
                boundary.push(id);
            }
        }
        if boundary.len() > 1 && boundary.first() == boundary.last() {
            boundary.pop();
        }
        if boundary.len() < 3 {
            return self.report.skip("room-invalid");
        }
        let f = &mut self.floors[fi];
        let id = RoomId(format!("r{}", f.rooms.len() + 1).into());
        let name = n
            .attribute("name")
            .map_or_else(|| format!("Room {}", f.rooms.len() + 1), str::to_owned);
        f.rooms.push(Room {
            power: None,
            scenes: Vec::new(),
            vacuum_segment: None,
            id,
            name,
            boundary,
            climate: None,
            occupancy: None,
            outdoor: false,
        });
    }

    fn furniture(&mut self, n: roxmltree::Node<'_, '_>) {
        let fi = self.floor_of(n);
        let (Some(c), Some(w), Some(d), Some(h)) = (
            point(n, "x", "y"),
            finite_m(num(n, "width")),
            finite_m(num(n, "depth")),
            finite_m(num(n, "height")),
        ) else {
            return self.report.skip("pieceOfFurniture-invalid");
        };
        if w <= 0.0 || d <= 0.0 || h <= 0.0 {
            return self.report.skip("pieceOfFurniture-invalid");
        }
        let z = finite_m(num(n, "elevation")).unwrap_or(0.0);
        let yaw = -num(n, "angle")
            .filter(|a| a.is_finite())
            .unwrap_or(0.0)
            .to_degrees();
        // object ids are unique in the whole house
        let n: usize = self.floors.iter().map(|f| f.objects.len()).sum();
        let f = &mut self.floors[fi];
        let id = ObjectId(format!("o{}", n + 1).into());
        f.objects.push(Object {
            appliance: None,
            motion: None,
            power: None,
            id,
            kind: ObjectKind::Box,
            pos: (c.x, c.y, z),
            yaw: if yaw == 0.0 { 0.0 } else { yaw },
            size: (w, d, h),
            entity: None,
            overlay: None,
            fov: None,
            device: None,
            points: Vec::new(),
            remote: None,
            station: None,
            look: None,
            server: None,
            targets: Vec::new(),
        });
    }

    fn element(&mut self, n: roxmltree::Node<'_, '_>) {
        match n.tag_name().name() {
            "level" => {}
            "wall" => self.wall(n),
            "doorOrWindow" => {}
            "pieceOfFurniture" => self.furniture(n),
            "furnitureGroup" => {
                for c in n.children().filter(roxmltree::Node::is_element) {
                    self.element(c);
                }
            }
            // rooms come in a second pass, after every wall exists
            "room" => {}
            // view and display settings: nothing a house needs, not worth reporting (M9)
            name if SETTINGS.contains(&name) => {}
            other => self.report.skip(other),
        }
    }

    /// Drops openings and walls whose geometry does not work (counted), so the house always
    /// builds.
    fn repair(&mut self) {
        for fi in 0..self.floors.len() {
            let f = &self.floors[fi];
            let budget =
                f.walls.len() + f.walls.iter().map(|w| w.openings.len()).sum::<usize>() + 1;
            for _ in 0..budget {
                match build_floor_geometry(&self.floors[fi]) {
                    Ok(_) => break,
                    Err(GeometryError::InvalidOpening { id }) => {
                        for w in &mut self.floors[fi].walls {
                            w.openings.retain(|o| *o.id.0 != *id);
                        }
                        self.report.skip("opening-does-not-fit");
                    }
                    Err(GeometryError::DegenerateWall { id }) => {
                        self.floors[fi].walls.retain(|w| *w.id.0 != *id);
                        self.report.skip("wall-does-not-fit");
                    }
                }
            }
        }
    }
}

/// Builds a house from the text of `Home.xml`.
pub fn from_home_xml(text: &str) -> Result<Import, ImportError> {
    from_home_xml_limited(text, MAX_ELEMENTS)
}

fn from_home_xml_limited(text: &str, max_elements: usize) -> Result<Import, ImportError> {
    let opts = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit: u32::try_from(max_elements.saturating_mul(4)).unwrap_or(u32::MAX),
        ..roxmltree::ParsingOptions::default()
    };
    let doc = roxmltree::Document::parse_with_options(text, opts).map_err(|e| match e {
        roxmltree::Error::NodesLimitReached => {
            ImportError::TooLarge(format!("Home.xml has more than {max_elements} elements"))
        }
        e => ImportError::Xml(e.to_string()),
    })?;
    let elements = doc
        .descendants()
        .filter(roxmltree::Node::is_element)
        .count();
    if elements > max_elements {
        return Err(ImportError::TooLarge(format!(
            "Home.xml has more than {max_elements} elements"
        )));
    }
    let root = doc.root_element();
    let wall_height = finite_m(num(root, "wallHeight"))
        .filter(|h| *h > 0.0)
        .unwrap_or(2.5);
    let levels: Vec<roxmltree::Node<'_, '_>> = root
        .children()
        .filter(|n| n.has_tag_name("level"))
        .collect();
    let floor = |id: String, name: String, elevation: f32, height: f32| Floor {
        underlay: None,
        voids: Vec::new(),
        id: FloorId(id.into()),
        name,
        elevation,
        height,
        nodes: BTreeMap::new(),
        walls: Vec::new(),
        rooms: Vec::new(),
        objects: Vec::new(),
        measurements: Vec::new(),
        roof: None,
    };
    let mut b = Builder {
        floors: Vec::new(),
        level_ids: Vec::new(),
        report: ImportReport::default(),
    };
    if levels.is_empty() {
        b.floors
            .push(floor("eg".into(), "Ground floor".into(), 0.0, wall_height));
    }
    for (i, l) in levels.iter().enumerate() {
        b.level_ids
            .push(l.attribute("id").unwrap_or_default().to_owned());
        b.floors.push(floor(
            format!("f{}", i + 1),
            l.attribute("name")
                .map_or_else(|| format!("Floor {}", i + 1), str::to_owned),
            finite_m(num(*l, "elevation")).unwrap_or(0.0),
            finite_m(num(*l, "height"))
                .filter(|h| *h > 0.0)
                .unwrap_or(wall_height),
        ));
    }
    let elements: Vec<roxmltree::Node<'_, '_>> = root
        .children()
        .filter(roxmltree::Node::is_element)
        .collect();
    // walls and furniture in document order; rooms and openings afterwards, so they find
    // every wall whatever order the file uses
    for n in &elements {
        b.element(*n);
    }
    for n in elements.iter().filter(|n| n.has_tag_name("room")) {
        b.room(*n);
    }
    let mut openings = Vec::new();
    for n in &elements {
        collect_openings(*n, &mut openings);
    }
    for n in openings {
        b.opening(n);
    }
    b.repair();
    let house = House {
        area_map: Vec::new(),
        energy: None,
        people: Vec::new(),
        schema: SCHEMA_VERSION,
        name: "Sweet Home 3D import".into(),
        north_deg: 0.0,
        units: Units::Metric,
        floors: b.floors,
        views: Vec::new(),
        triggers: Vec::new(),
    };
    validate(&house).map_err(ImportError::Invalid)?;
    let mut report = b.report;
    report.floors = house.floors.len() as u32;
    for f in &house.floors {
        report.walls += f.walls.len() as u32;
        report.openings += f.walls.iter().map(|w| w.openings.len() as u32).sum::<u32>();
        report.rooms += f.rooms.len() as u32;
        report.objects += f.objects.len() as u32;
    }
    Ok(Import { house, report })
}

fn collect_openings<'a, 'i>(n: roxmltree::Node<'a, 'i>, out: &mut Vec<roxmltree::Node<'a, 'i>>) {
    match n.tag_name().name() {
        "doorOrWindow" => out.push(n),
        "furnitureGroup" => {
            for c in n.children().filter(roxmltree::Node::is_element) {
                collect_openings(c, out);
            }
        }
        _ => {}
    }
}
