//! RoomPlan import (ADR 0074): Apple's `CapturedRoom` or `CapturedStructure`, encoded with
//! `JSONEncoder` by the iOS app, becomes a house. Walls become a node graph, doors,
//! windows and openings go onto their wall, rooms come from the floor polygons (or the
//! wall loop), objects become boxes or catalogue presets, stories become floors.
//!
//! RoomPlan measures in metres in ARKit's world: y up, the camera looks along -z. The
//! plan uses x and -z, so it stays right-handed with z up. Every surface has a
//! `transform` (its local x axis runs along a wall or an opening) and `dimensions`
//! (width, height, depth).
//!
//! The JSON follows Swift's `Codable`: vectors are arrays, enums are either a string or
//! `{"case": {...}}` (the synthesized form), matrices either 16 numbers (column-major) or
//! 4 columns of 4. Unknown fields are ignored, so newer RoomPlan versions still import.

use std::collections::BTreeMap;

use glam::{Mat4, Vec2, Vec3, Vec4};
use serde::Deserialize;
use serde_json::Value;

use super::{Import, ImportError, ImportReport, Importer};
use crate::model::{
    Floor, FloorId, Hinge, House, NodeId, Object, ObjectId, ObjectKind, Opening, OpeningId,
    OpeningKind, Room, RoomId, SCHEMA_VERSION, Swing, Units, Wall, WallId, validate,
};

/// Largest JSON read (a whole-flat scan is a few hundred KiB).
pub const MAX_JSON_BYTES: usize = 16 << 20;
/// Most surfaces and objects in one scan.
pub const MAX_ELEMENTS: usize = 5_000;
/// Wall thickness: RoomPlan reports walls as planes (depth 0).
pub const WALL_THICKNESS_M: f32 = 0.12;
/// Wall ends closer than this become one node.
const MERGE_M: f32 = 0.15;
/// Room corners snap to wall nodes within this (the floor polygon follows the wall faces).
const ROOM_SNAP_M: f32 = 0.3;
/// An opening belongs to a wall within this distance of its centre line.
const OPENING_SNAP_M: f32 = 0.35;
/// Walls whose bottoms differ by more than this are on different floors.
const STORY_GAP_M: f32 = 1.5;
/// Coordinates beyond this are treated as broken.
const MAX_COORD_M: f32 = 10_000.0;

/// The RoomPlan importer.
#[derive(Clone, Copy, Debug, Default)]
pub struct RoomPlanImporter;

impl Importer for RoomPlanImporter {
    fn id(&self) -> &'static str {
        "roomplan"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["roomplan", "json"]
    }

    fn import(&self, bytes: &[u8]) -> Result<Import, ImportError> {
        from_json(bytes)
    }
}

// --- the Codable shape --------------------------------------------------------------

/// A `CapturedRoom`, or a `CapturedStructure` (which adds `rooms` and merges the surfaces
/// of all rooms at the top level).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Captured {
    #[serde(default)]
    walls: Vec<Surface>,
    #[serde(default)]
    doors: Vec<Surface>,
    #[serde(default)]
    windows: Vec<Surface>,
    #[serde(default)]
    openings: Vec<Surface>,
    #[serde(default)]
    objects: Vec<Element>,
    #[serde(default)]
    floors: Vec<Surface>,
    #[serde(default)]
    sections: Vec<Section>,
    #[serde(default)]
    rooms: Vec<Captured>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Surface {
    #[serde(default)]
    identifier: Option<String>,
    #[serde(default)]
    parent_identifier: Option<String>,
    #[serde(default)]
    category: Value,
    dimensions: [f32; 3],
    transform: Value,
    #[serde(default)]
    polygon_corners: Vec<[f32; 3]>,
    #[serde(default)]
    curve: Value,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Element {
    #[serde(default)]
    category: Value,
    dimensions: [f32; 3],
    transform: Value,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Section {
    #[serde(default)]
    label: Value,
    center: [f32; 3],
}

/// The case name of a Codable enum: `"wall"` or `{"wall": {}}`.
fn case_name(v: &Value) -> Option<&str> {
    match v {
        Value::String(s) => Some(s),
        Value::Object(m) if m.len() == 1 => m.keys().next().map(String::as_str),
        _ => None,
    }
}

/// A `simd_float4x4`: 16 numbers column-major, or 4 columns of 4.
fn matrix(v: &Value) -> Option<Mat4> {
    let a = v.as_array()?;
    let mut f = [0.0f32; 16];
    match a.len() {
        16 => {
            for (o, x) in f.iter_mut().zip(a) {
                *o = x.as_f64()? as f32;
            }
        }
        4 => {
            for (c, col) in a.iter().enumerate() {
                let col = col.as_array().filter(|c| c.len() == 4)?;
                for (r, x) in col.iter().enumerate() {
                    f[c * 4 + r] = x.as_f64()? as f32;
                }
            }
        }
        _ => return None,
    }
    let m = Mat4::from_cols_array(&f);
    m.to_cols_array()
        .iter()
        .all(|x| x.is_finite() && x.abs() < MAX_COORD_M)
        .then_some(m)
}

fn dims_ok(d: [f32; 3]) -> bool {
    d.iter()
        .all(|x| x.is_finite() && (0.0..MAX_COORD_M).contains(x))
}

/// The plan point of a world position.
fn plan(v: Vec3) -> Vec2 {
    Vec2::new(v.x, -v.z)
}

/// Rounds to millimetres (stable files, exact sizes in the editor).
fn mm(v: f32) -> f32 {
    (v * 1000.0).round() / 1000.0
}

// --- building -----------------------------------------------------------------------

/// A wall in world space, before it gets a floor.
struct WallIn {
    id: Option<String>,
    a: Vec2,
    b: Vec2,
    bottom: f32,
    height: f32,
}

struct Story {
    bottom: f32,
    floor: Floor,
    /// Wall indices in `floor.walls` by RoomPlan identifier.
    wall_ids: BTreeMap<String, usize>,
}

struct Builder {
    stories: Vec<Story>,
    report: ImportReport,
    openings: usize,
    objects: usize,
}

impl Builder {
    /// The story whose floor is nearest below (or at) `y`.
    fn story_at(&self, y: f32) -> usize {
        self.stories
            .iter()
            .enumerate()
            .filter(|(_, s)| s.bottom <= y + 0.3)
            .max_by(|a, b| a.1.bottom.total_cmp(&b.1.bottom))
            .map_or(0, |(i, _)| i)
    }

    fn node(&mut self, si: usize, p: Vec2, tol: f32) -> NodeId {
        let f = &mut self.stories[si].floor;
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
        f.nodes.insert(id.clone(), (mm(p.x), mm(p.y)));
        id
    }

    fn add_wall(&mut self, w: &WallIn) {
        let si = self.story_at(w.bottom);
        let (from, to) = (self.node(si, w.a, MERGE_M), self.node(si, w.b, MERGE_M));
        if from == to {
            return self.report.skip("wall-too-short");
        }
        let s = &mut self.stories[si];
        // two rooms of a structure both report the wall between them
        if let Some(i) = s
            .floor
            .walls
            .iter()
            .position(|x| (x.from == from && x.to == to) || (x.from == to && x.to == from))
        {
            if let Some(rid) = &w.id {
                s.wall_ids.insert(rid.clone(), i);
            }
            return self.report.skip("wall-duplicate");
        }
        let id = WallId(format!("w{}", s.floor.walls.len() + 1).into());
        let height = ((w.height - s.floor.height).abs() > 0.05).then_some(mm(w.height));
        if let Some(rid) = &w.id {
            s.wall_ids.insert(rid.clone(), s.floor.walls.len());
        }
        s.floor.walls.push(Wall {
            id,
            from,
            to,
            thickness: WALL_THICKNESS_M,
            height,
            openings: Vec::new(),
        });
    }

    fn add_opening(&mut self, s: &Surface, case: &str) {
        let Some(m) = matrix(&s.transform).filter(|_| dims_ok(s.dimensions)) else {
            return self.report.skip("opening-invalid");
        };
        let [width, height, _] = s.dimensions;
        if width < 0.1 || height < 0.1 {
            return self.report.skip("opening-invalid");
        }
        let centre = m.w_axis.truncate();
        let bottom = centre.y - height / 2.0;
        let si = self.story_at(bottom);
        let c = plan(centre);
        let dir = plan(m.x_axis.truncate()).normalize_or_zero();
        let story = &self.stories[si];
        let f = &story.floor;
        let by_parent = s
            .parent_identifier
            .as_ref()
            .and_then(|p| story.wall_ids.get(p))
            .copied();
        let fit = |wi: usize| -> Option<(f32, f32, f32)> {
            let w = &f.walls[wi];
            let a = Vec2::from(*f.nodes.get(&w.from)?);
            let b = Vec2::from(*f.nodes.get(&w.to)?);
            let len = a.distance(b);
            let d = (b - a) / len;
            let t = (c - a).dot(d);
            let off = (c - a).perp_dot(d).abs();
            Some((t, off, len))
        };
        let best = by_parent
            .and_then(|wi| fit(wi).map(|r| (wi, r)))
            .or_else(|| {
                (0..f.walls.len())
                    .filter_map(|wi| fit(wi).map(|r| (wi, r)))
                    .filter(|(wi, (t, off, len))| {
                        let w = &f.walls[*wi];
                        let parallel = match (f.nodes.get(&w.from), f.nodes.get(&w.to)) {
                            (Some(a), Some(b)) => {
                                let d = (Vec2::from(*b) - Vec2::from(*a)).normalize_or_zero();
                                dir == Vec2::ZERO || d.perp_dot(dir).abs() < 0.25
                            }
                            _ => false,
                        };
                        parallel && *off <= OPENING_SNAP_M && (-0.1..=*len + 0.1).contains(t)
                    })
                    .min_by(|x, y| x.1.1.total_cmp(&y.1.1))
            });
        let Some((wi, (t, _, len))) = best else {
            return self.report.skip("opening-without-wall");
        };
        let floor_bottom = story.bottom;
        let kind = match case {
            "window" => OpeningKind::Window,
            "opening" => {
                // a passage without a leaf: floorlight draws it as a door
                self.report.skip("opening-as-door");
                OpeningKind::Door
            }
            _ => OpeningKind::Door,
        };
        let width = width.min(len);
        self.openings += 1;
        let prefix = if kind.is_window() { "win" } else { "d" };
        let opening = Opening {
            id: OpeningId(format!("{prefix}{}", self.openings).into()),
            kind,
            offset: mm((t - width / 2.0).clamp(0.0, (len - width).max(0.0))),
            width: mm(width),
            sill: mm((bottom - floor_bottom).max(0.0)),
            height: mm(height),
            hinge: Hinge::Left,
            swing: Swing::Inward,
            contact: None,
            contact_right: None,
        };
        self.stories[si].floor.walls[wi].openings.push(opening);
    }

    fn add_object(&mut self, e: &Element) {
        let Some(m) = matrix(&e.transform).filter(|_| dims_ok(e.dimensions)) else {
            return self.report.skip("object-invalid");
        };
        let [w, h, d] = e.dimensions;
        if w <= 0.01 || h <= 0.01 || d <= 0.01 {
            return self.report.skip("object-invalid");
        }
        let category = case_name(&e.category).unwrap_or("unknown");
        let centre = m.w_axis.truncate();
        let bottom = centre.y - h / 2.0;
        let si = self.story_at(bottom);
        let c = plan(centre);
        let x = plan(m.x_axis.truncate());
        let yaw = if x.length_squared() > 1e-6 {
            mm(x.y.atan2(x.x).to_degrees())
        } else {
            0.0
        };
        let kind = match preset_for(category, w) {
            Some(p) => ObjectKind::Preset(p.into()),
            None => {
                self.report.skip(&format!("object-{category}-as-box"));
                ObjectKind::Box
            }
        };
        self.objects += 1;
        let floor_bottom = self.stories[si].bottom;
        self.stories[si].floor.objects.push(Object {
            id: ObjectId(format!("o{}", self.objects).into()),
            kind,
            pos: (mm(c.x), mm(c.y), mm((bottom - floor_bottom).max(0.0))),
            yaw: if yaw == 0.0 { 0.0 } else { yaw },
            size: (mm(w), mm(d), mm(h)),
            entity: None,
            overlay: None,
            fov: None,
            device: None,
            points: Vec::new(),
            remote: None,
            station: None,
            server: None,
            targets: Vec::new(),
            look: None,
        });
    }

    /// A room from plan corners (world-space floor polygon) on the story at `y`.
    fn add_room(&mut self, corners: &[Vec2], y: f32, name: Option<String>) {
        if corners.len() < 3 {
            return self.report.skip("room-invalid");
        }
        let si = self.story_at(y);
        let mut boundary: Vec<NodeId> = Vec::new();
        for p in corners {
            let id = self.node(si, *p, ROOM_SNAP_M);
            if boundary.last() != Some(&id) && !boundary.contains(&id) {
                boundary.push(id);
            }
        }
        if boundary.len() < 3 {
            return self.report.skip("room-invalid");
        }
        let f = &mut self.stories[si].floor;
        let n = f.rooms.len() + 1;
        f.rooms.push(Room {
            id: RoomId(format!("r{n}").into()),
            name: name.unwrap_or_else(|| format!("Room {n}")),
            boundary,
            climate: None,
            occupancy: None,
            outdoor: false,
        });
    }

    /// Drops openings and walls whose geometry does not work, so the house always builds.
    fn repair(&mut self) {
        for s in &mut self.stories {
            super::repair_floor(&mut s.floor, &mut self.report);
        }
    }
}

/// The catalogue preset for a RoomPlan object category; `None`: a plain box.
fn preset_for(category: &str, width: f32) -> Option<&'static str> {
    let id = match category {
        "bed" if width < 1.3 => "bed_single",
        "bed" => "bed_double",
        "sofa" if width < 1.9 => "sofa_2",
        "sofa" => "sofa_3",
        "table" => "dining_table",
        "chair" => "chair",
        "storage" => "wardrobe",
        "refrigerator" => "fridge",
        "stove" => "hob",
        "sink" => "sink",
        "toilet" => "toilet",
        "bathtub" => "bathtub",
        "television" => "tv",
        // washerDryer, oven, dishwasher, fireplace, stairs: no catalogue shape
        _ => return None,
    };
    crate::presets::preset(id).map(|_| id)
}

/// A readable room name for a RoomPlan section label.
fn room_name(label: &str) -> Option<String> {
    let name = match label {
        "livingRoom" => "Living room",
        "bedroom" => "Bedroom",
        "bathroom" => "Bathroom",
        "kitchen" => "Kitchen",
        "diningRoom" => "Dining room",
        _ => return None,
    };
    Some(name.to_owned())
}

/// The world-space corners of a floor surface: its polygon, or its rectangle.
fn floor_corners(s: &Surface) -> Option<(Vec<Vec2>, f32)> {
    let m = matrix(&s.transform)?;
    let corners: Vec<Vec3> = if s.polygon_corners.len() >= 3 {
        s.polygon_corners
            .iter()
            .map(|c| (m * Vec4::new(c[0], c[1], c[2], 1.0)).truncate())
            .collect()
    } else {
        let [w, h, _] = s.dimensions;
        if !(dims_ok(s.dimensions) && w > 0.1 && h > 0.1) {
            return None;
        }
        // a floor's local x/y span the plane (RoomPlan rotates floors to lie flat)
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .iter()
            .map(|(sx, sy)| (m * Vec4::new(sx * w / 2.0, sy * h / 2.0, 0.0, 1.0)).truncate())
            .collect()
    };
    let y = corners.iter().map(|c| c.y).fold(f32::INFINITY, f32::min);
    Some((corners.into_iter().map(plan).collect(), y))
}

/// The corners of a room without a floor surface: its wall ends, ordered around their
/// centre (a convex or star-shaped room).
fn wall_loop(walls: &[WallIn]) -> Vec<Vec2> {
    let mut pts: Vec<Vec2> = Vec::new();
    for w in walls {
        for p in [w.a, w.b] {
            if !pts.iter().any(|q| q.distance(p) < MERGE_M) {
                pts.push(p);
            }
        }
    }
    if pts.is_empty() {
        return pts;
    }
    let c = pts.iter().copied().sum::<Vec2>() / pts.len() as f32;
    pts.sort_by(|a, b| {
        let (aa, bb) = ((*a - c).to_angle(), (*b - c).to_angle());
        aa.total_cmp(&bb)
    });
    pts
}

fn walls_in(c: &Captured, report: &mut ImportReport) -> Vec<WallIn> {
    let mut out = Vec::new();
    for s in &c.walls {
        let Some(m) = matrix(&s.transform).filter(|_| dims_ok(s.dimensions)) else {
            report.skip("wall-invalid");
            continue;
        };
        let [len, height, _] = s.dimensions;
        if len < 0.05 || height < 0.1 {
            report.skip("wall-invalid");
            continue;
        }
        if !s.curve.is_null() {
            report.skip("curved-wall-straightened");
        }
        let centre = m.w_axis.truncate();
        let dir = m.x_axis.truncate().normalize_or_zero();
        out.push(WallIn {
            id: s.identifier.clone(),
            a: plan(centre - dir * len / 2.0),
            b: plan(centre + dir * len / 2.0),
            bottom: centre.y - height / 2.0,
            height,
        });
    }
    out
}

fn count(c: &Captured) -> usize {
    c.walls.len()
        + c.doors.len()
        + c.windows.len()
        + c.openings.len()
        + c.objects.len()
        + c.floors.len()
        + c.rooms.iter().map(count).sum::<usize>()
}

/// Builds a house from RoomPlan JSON.
///
/// # Errors
/// Not JSON, not a RoomPlan scan, too large, or no walls.
pub fn from_json(bytes: &[u8]) -> Result<Import, ImportError> {
    if bytes.len() > MAX_JSON_BYTES {
        return Err(ImportError::TooLarge(format!(
            "the scan is larger than {} MiB",
            MAX_JSON_BYTES >> 20
        )));
    }
    let value: Value =
        serde_json::from_slice(bytes).map_err(|e| ImportError::Json(e.to_string()))?;
    let is_scan = value
        .as_object()
        .is_some_and(|m| m.contains_key("walls") || m.contains_key("rooms"));
    if !is_scan {
        return Err(ImportError::Json("not a RoomPlan scan (no walls)".into()));
    }
    let scan: Captured =
        serde_json::from_value(value).map_err(|e| ImportError::Json(e.to_string()))?;
    if count(&scan) > MAX_ELEMENTS {
        return Err(ImportError::TooLarge(format!(
            "the scan has more than {MAX_ELEMENTS} surfaces"
        )));
    }
    let mut report = ImportReport::default();
    // a structure merges its rooms' surfaces at the top level; older exports may not
    let merged = !scan.walls.is_empty() || scan.rooms.is_empty();
    let parts: Vec<&Captured> = if merged {
        vec![&scan]
    } else {
        scan.rooms.iter().collect()
    };
    let walls: Vec<WallIn> = parts
        .iter()
        .flat_map(|c| walls_in(c, &mut report))
        .collect();
    if walls.is_empty() {
        return Err(ImportError::Json("the scan has no walls".into()));
    }
    let mut b = Builder {
        stories: stories(&walls),
        report,
        openings: 0,
        objects: 0,
    };
    for w in &walls {
        b.add_wall(w);
    }
    for c in &parts {
        for (list, case) in [
            (&c.doors, "door"),
            (&c.windows, "window"),
            (&c.openings, "opening"),
        ] {
            for s in list {
                let case = case_name(&s.category).unwrap_or(case);
                b.add_opening(s, case);
            }
        }
        for e in &c.objects {
            b.add_object(e);
        }
    }
    add_rooms(&mut b, &scan, &walls);
    b.repair();
    let floors: Vec<Floor> = b.stories.into_iter().map(|s| s.floor).collect();
    let house = House {
        schema: SCHEMA_VERSION,
        name: "RoomPlan scan".into(),
        north_deg: 0.0,
        units: Units::Metric,
        floors,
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

/// Floors from the wall bottoms: a gap of more than [`STORY_GAP_M`] starts a new floor.
fn stories(walls: &[WallIn]) -> Vec<Story> {
    let mut bottoms: Vec<f32> = walls.iter().map(|w| w.bottom).collect();
    bottoms.sort_by(f32::total_cmp);
    let mut groups: Vec<Vec<f32>> = Vec::new();
    for y in bottoms {
        match groups.last_mut() {
            Some(g) if y - g[g.len() - 1] <= STORY_GAP_M => g.push(y),
            _ => groups.push(vec![y]),
        }
    }
    let base = groups.first().map_or(0.0, |g| g[0]);
    groups
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let bottom = g[0];
            let mut heights: Vec<f32> = walls
                .iter()
                .filter(|w| (w.bottom - bottom).abs() <= STORY_GAP_M && w.bottom >= bottom - 0.01)
                .map(|w| w.height)
                .collect();
            heights.sort_by(f32::total_cmp);
            let height = heights.get(heights.len() / 2).copied().unwrap_or(2.5);
            Story {
                bottom,
                wall_ids: BTreeMap::new(),
                floor: Floor {
                    id: FloorId(format!("f{}", i + 1).into()),
                    name: if i == 0 {
                        "Ground floor".into()
                    } else {
                        format!("Floor {}", i + 1)
                    },
                    elevation: mm(bottom - base),
                    height: mm(height),
                    nodes: BTreeMap::new(),
                    walls: Vec::new(),
                    rooms: Vec::new(),
                    objects: Vec::new(),
                    measurements: Vec::new(),
                    roof: None,
                },
            }
        })
        .collect()
}

/// One room per captured room (a structure) or per floor surface; the wall loop when a
/// scan has no floor. Section labels name the room they lie in.
fn add_rooms(b: &mut Builder, scan: &Captured, walls: &[WallIn]) {
    let sections: Vec<&Section> = scan
        .sections
        .iter()
        .chain(scan.rooms.iter().flat_map(|r| &r.sections))
        .collect();
    let name_at = |poly: &[Vec2]| -> Option<String> {
        sections.iter().find_map(|s| {
            let c = plan(Vec3::from(s.center));
            point_in(poly, c)
                .then(|| case_name(&s.label).and_then(room_name))
                .flatten()
        })
    };
    let mut floors: Vec<&Surface> = scan.floors.iter().collect();
    if floors.is_empty() {
        floors = scan.rooms.iter().flat_map(|r| &r.floors).collect();
    }
    let mut added = false;
    for s in floors {
        match floor_corners(s) {
            Some((poly, y)) => {
                let name = name_at(&poly);
                b.add_room(&poly, y, name);
                added = true;
            }
            None => b.report.skip("floor-invalid"),
        }
    }
    if !added && scan.rooms.len() <= 1 {
        let poly = wall_loop(walls);
        let y = walls.iter().map(|w| w.bottom).fold(f32::INFINITY, f32::min);
        let name = name_at(&poly);
        b.add_room(&poly, y, name);
    } else if !added {
        b.report.skip("room-without-floor");
    }
}

/// Even-odd point in polygon.
fn point_in(poly: &[Vec2], p: Vec2) -> bool {
    let mut inside = false;
    let n = poly.len();
    for i in 0..n {
        let (a, c) = (poly[i], poly[(i + n - 1) % n]);
        if (a.y > p.y) != (c.y > p.y) && p.x < (c.x - a.x) * (p.y - a.y) / (c.y - a.y) + a.x {
            inside = !inside;
        }
    }
    inside
}
