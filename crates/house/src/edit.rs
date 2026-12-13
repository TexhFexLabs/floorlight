//! Undoable edits of a house (P2.2.1): every edit is validated (references, numbers and
//! the geometry of the floors it touches) and rolled back on error; undo and redo restore
//! snapshots of the touched floors.

use std::fmt;

use crate::floors::build_floor_geometry;
use crate::model::{
    Entity, Floor, FloorId, Hinge, House, HouseError, NodeId, ObjectId, ObjectKind, Opening,
    OpeningId, OpeningKind, RoomId, Swing, WallId, validate,
};
use crate::walls::GeometryError;

/// How many edits undo remembers.
pub const UNDO_DEPTH: usize = 200;
/// Default thickness of exterior walls in metres (ADR 0013).
pub const EXTERIOR_THICKNESS: f32 = 0.24;
/// Default thickness of interior walls (and of newly drawn walls) in metres.
pub const INTERIOR_THICKNESS: f32 = 0.115;

/// One edit. Later tasks add variants (walls, rooms, openings, floors, objects).
#[derive(Clone, Debug, PartialEq)]
pub enum EditCommand {
    MoveNode {
        floor: FloorId,
        node: NodeId,
        to: (f32, f32),
    },
    /// `None` leaves a field as it is; `height: Some(None)` resets to the floor height.
    SetWall {
        floor: FloorId,
        wall: WallId,
        thickness: Option<f32>,
        height: Option<Option<f32>>,
    },
    /// A polyline of new walls (the wall tool). Points join existing nodes, split the
    /// walls they land on, and walls the segments cross are split at the crossing.
    AddWallChain {
        floor: FloorId,
        points: Vec<WallPoint>,
        thickness: f32,
    },
    /// A room from detected boundary nodes. With `exterior`, walls that now border exactly
    /// one room and still have the interior default thickness get the exterior one.
    AddRoom {
        floor: FloorId,
        boundary: Vec<NodeId>,
        name: String,
        exterior: bool,
    },
    RenameRoom {
        floor: FloorId,
        room: RoomId,
        name: String,
    },
    /// An outdoor area from the area tool (P9.4, ADR 0051): a new room with `outdoor`,
    /// its corners joining nodes within 1 mm or adding new ones; no walls. Refused below
    /// 3 distinct corners or without area.
    AddArea {
        floor: FloorId,
        points: Vec<(f32, f32)>,
        name: String,
    },
    /// The inspector's Outdoors switch (P9.4); any room can be switched.
    SetOutdoor {
        floor: FloorId,
        room: RoomId,
        outdoor: bool,
    },
    DeleteRoom {
        floor: FloorId,
        room: RoomId,
    },
    AddOpening {
        floor: FloorId,
        wall: WallId,
        opening: Opening,
    },
    SetOpening {
        floor: FloorId,
        wall: WallId,
        id: OpeningId,
        patch: OpeningPatch,
    },
    DeleteOpening {
        floor: FloorId,
        wall: WallId,
        id: OpeningId,
    },
    AddObject {
        floor: FloorId,
        object: Box<crate::model::Object>,
    },
    SetObjectTransform {
        floor: FloorId,
        id: ObjectId,
        pos: (f32, f32, f32),
        yaw: f32,
        size: (f32, f32, f32),
    },
    DeleteObject {
        floor: FloorId,
        id: ObjectId,
    },
    /// Whether an object's overlay shows always, when its device is active, or never
    /// (P4.1.1). `Always` (the default) removes the field.
    SetOverlay {
        floor: FloorId,
        id: ObjectId,
        visibility: crate::model::OverlayVisibility,
    },
    /// The look of a lamp, sensor or server (P8.10.4, ADR 0046); `None` = the kind's
    /// default. A look of another group is refused.
    SetLook {
        floor: FloorId,
        id: ObjectId,
        look: Option<Box<str>>,
    },
    /// A station object's binding (P4.3.1); `None` unbinds it.
    SetStation {
        floor: FloorId,
        id: ObjectId,
        binding: Option<crate::model::StationBinding>,
    },
    /// Links (or unlinks) a server object to a dashboard server id (P4.4.4).
    /// A presence radar's targets and field of view (P7.3.1).
    SetPresence {
        floor: FloorId,
        id: ObjectId,
        targets: Vec<(Entity, Entity)>,
        fov: Option<crate::model::Fov>,
    },
    SetObjectServer {
        floor: FloorId,
        id: ObjectId,
        server: Option<Box<str>>,
    },
    /// Whether the room's "All on" / "All off" switch this object (owner decision E3).
    SetRoomSwitch {
        floor: FloorId,
        id: ObjectId,
        on: bool,
    },
    /// The polyline of an LED strip.
    SetObjectPoints {
        floor: FloorId,
        id: ObjectId,
        points: Vec<(f32, f32)>,
    },
    /// Binds (or, with `None`, unbinds) an entity: an object's entity or an opening's
    /// contact sensor.
    SetEntity {
        floor: FloorId,
        target: EntityTarget,
        entity: Option<Entity>,
    },
    /// Saves a named view (replacing one with the same name).
    SaveView {
        view: crate::model::View,
    },
    DeleteView {
        name: String,
    },
    /// Makes a view the home view of its floor (the previous one stops being it).
    SetHomeView {
        floor: FloorId,
        name: String,
    },
    /// A new, empty floor on top of the highest one (height 2.60 m).
    AddFloor {
        name: String,
    },
    RenameFloor {
        floor: FloorId,
        name: String,
    },
    /// Moves a floor to `to_index` in the floor list (the switcher order).
    MoveFloor {
        floor: FloorId,
        to_index: usize,
    },
    /// Deletes a floor and the views that show it. The last floor cannot be deleted.
    DeleteFloor {
        floor: FloorId,
    },
    SetFloorLevels {
        floor: FloorId,
        elevation: f32,
        height: f32,
    },
    /// Sets (or, with `None`, removes) a floor's roof (P7.6.1).
    SetRoof {
        floor: FloorId,
        roof: Option<crate::model::Roof>,
    },
    /// A hole in the floor's slab (a stairwell; 1.3): a polygon inside one room. Refused
    /// below 3 distinct corners, without area, crossing itself or outside every room.
    AddVoid {
        floor: FloorId,
        points: Vec<(f32, f32)>,
    },
    DeleteVoid {
        floor: FloorId,
        id: Box<str>,
    },
    /// Sets (or, with `None`, removes) a floor's plan underlay (1.3).
    SetUnderlay {
        floor: FloorId,
        underlay: Option<crate::model::Underlay>,
    },
    /// Replaces the trigger bar's entities (P7.1.4).
    SetTriggers {
        triggers: Vec<Entity>,
    },
    /// Several edits as one undo step.
    Batch(Vec<EditCommand>),
}

/// Height of a new floor in metres.
pub const NEW_FLOOR_HEIGHT: f32 = 2.60;

/// What an entity is assigned to.
#[derive(Clone, Debug, PartialEq)]
pub enum EntityTarget {
    Object(ObjectId),
    OpeningContact(WallId, OpeningId),
    /// Second contact sensor for the right sash of a [`OpeningKind::DoubleWindow`] (F14).
    OpeningContactRight(WallId, OpeningId),
    /// One of a room's climate sensors (P4.1.3).
    RoomClimate(RoomId, ClimateSlot),
    /// A media player object's remote (P4.2.3).
    ObjectRemote(ObjectId),
    /// A room's occupancy sensor (FP2 zones, P7.3.2).
    RoomOccupancy(RoomId),
}

/// Which sensor of a room's climate binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClimateSlot {
    Temperature,
    Humidity,
    Co2,
    /// The `n`-th generic value; an index past the end appends.
    Value(usize),
}

/// Changes to an opening; `None` keeps a field. `contact: Some(None)` removes the contact.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpeningPatch {
    pub offset: Option<f32>,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub sill: Option<f32>,
    pub hinge: Option<Hinge>,
    pub swing: Option<Swing>,
    /// Door, single window or double casement window (F7/F14).
    pub kind: Option<OpeningKind>,
    pub contact: Option<Option<Entity>>,
    /// Second contact sensor for the right sash of a double window (F14).
    pub contact_right: Option<Option<Entity>>,
}

/// Door default size (width, height, sill) in metres.
pub const DOOR_DEFAULT: (f32, f32, f32) = (0.90, 2.10, 0.0);
/// Window default size (width, height, sill) in metres.
pub const WINDOW_DEFAULT: (f32, f32, f32) = (1.00, 1.20, 0.90);
/// Double casement window default size (width, height, sill) in metres (F7).
pub const DOUBLE_WINDOW_DEFAULT: (f32, f32, f32) = (1.40, 1.30, 0.90);

/// A new opening with the default size and a fresh id (`d<k>` / `win<k>`, unique on the
/// floor).
pub fn new_opening(floor: &Floor, kind: OpeningKind, offset: f32) -> Opening {
    let ((width, height, sill), prefix) = match kind {
        OpeningKind::Door => (DOOR_DEFAULT, "d"),
        OpeningKind::Window => (WINDOW_DEFAULT, "win"),
        OpeningKind::DoubleWindow => (DOUBLE_WINDOW_DEFAULT, "win"),
    };
    let used = |s: &str| {
        floor
            .walls
            .iter()
            .flat_map(|w| &w.openings)
            .any(|o| o.id.as_str() == s)
    };
    Opening {
        id: OpeningId(next_id(prefix, used)),
        kind,
        offset,
        width,
        sill,
        height,
        hinge: Hinge::Left,
        swing: Swing::Inward,
        contact: None,
        contact_right: None,
    }
}

/// The offset of a `width`-wide opening centred under `p`, clamped to the wall's clear span
/// (outside the corner joins).
pub fn opening_offset_at(floor: &Floor, wall: &WallId, p: glam::Vec2, width: f32) -> Option<f32> {
    let i = floor.walls.iter().position(|w| &w.id == wall)?;
    let fp = crate::walls::footprints(floor).ok()?.into_iter().nth(i)?;
    let (lo, hi) = fp.clear_span();
    let want = fp.t(p) - width / 2.0;
    Some(if hi - lo < width {
        lo
    } else {
        want.clamp(lo, hi - width)
    })
}

/// A point of a wall chain.
#[derive(Clone, Debug, PartialEq)]
pub enum WallPoint {
    Node(NodeId),
    New(f32, f32),
    /// On a wall's centre line at `t` (0 at `from` … 1 at `to`).
    OnWall(WallId, f32),
}

/// Points closer than this are the same node.
const MERGE_M: f32 = 1e-3;

/// Why an edit was not applied. The house is unchanged.
#[derive(Clone, Debug, PartialEq)]
pub enum EditError {
    /// The result fails validation.
    Invalid(HouseError),
    /// The result has no valid geometry (an opening no longer fits, a wall overlaps).
    Geometry(GeometryError),
    /// The edit references something that does not exist.
    NotFound(Box<str>),
    /// The edit is not allowed here (a message key, e.g. `touch-scope`).
    Refused(Box<str>),
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(e) => e.fmt(f),
            Self::Geometry(e) => e.fmt(f),
            Self::NotFound(what) => write!(f, "`{what}` does not exist"),
            Self::Refused(why) => write!(f, "not allowed: {why}"),
        }
    }
}

impl std::error::Error for EditError {}

fn not_found(what: &impl fmt::Display) -> EditError {
    EditError::NotFound(what.to_string().into())
}

fn floor_mut<'a>(house: &'a mut House, id: &FloorId) -> Result<&'a mut Floor, EditError> {
    house
        .floors
        .iter_mut()
        .find(|f| &f.id == id)
        .ok_or_else(|| not_found(id))
}

fn wall_mut<'a>(f: &'a mut Floor, id: &WallId) -> Result<&'a mut crate::model::Wall, EditError> {
    f.walls
        .iter_mut()
        .find(|w| &w.id == id)
        .ok_or_else(|| not_found(id))
}

fn opening_mut<'a>(
    w: &'a mut crate::model::Wall,
    id: &OpeningId,
) -> Result<&'a mut Opening, EditError> {
    w.openings
        .iter_mut()
        .find(|o| &o.id == id)
        .ok_or_else(|| not_found(id))
}

fn object_mut<'a>(
    f: &'a mut Floor,
    id: &ObjectId,
) -> Result<&'a mut crate::model::Object, EditError> {
    f.objects
        .iter_mut()
        .find(|o| &o.id == id)
        .ok_or_else(|| not_found(id))
}

/// A group of the editor's library (P8.10.4, design §11.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryGroup {
    /// Box and cylinder.
    Basic,
    Catalogue(crate::presets::Group),
}

impl LibraryGroup {
    /// The localisation key suffix (`lib-group-<key>`).
    pub fn key(self) -> &'static str {
        match self {
            LibraryGroup::Basic => "basic",
            LibraryGroup::Catalogue(g) => g.key(),
        }
    }
}

/// The library by group: primitives, the catalogue groups (lamps and sensors as their
/// kinds, which wear a look; the server as its kind), then the device presets.
pub fn library_groups() -> Vec<(LibraryGroup, Vec<ObjectKind>)> {
    use crate::model::{LampKind, SensorKind};
    use crate::presets::{Group, catalogue};
    let presets = |g: Group| -> Vec<ObjectKind> {
        catalogue()
            .chain(
                crate::presets::PRESETS
                    .iter()
                    .filter(|p| p.group == Group::Devices),
            )
            .filter(|p| p.group == g)
            .map(|p| {
                if p.id == "server" {
                    ObjectKind::Server
                } else {
                    ObjectKind::Preset(p.id.into())
                }
            })
            .collect()
    };
    let mut out = vec![(
        LibraryGroup::Basic,
        vec![ObjectKind::Box, ObjectKind::Cylinder],
    )];
    for &g in Group::CATALOGUE.iter().chain([Group::Devices].iter()) {
        let kinds = match g {
            Group::Lamps => [
                LampKind::Ceiling,
                LampKind::Pendant,
                LampKind::FloorLamp,
                LampKind::TableLamp,
                LampKind::Spot,
                LampKind::LedStrip,
                LampKind::Generic,
            ]
            .map(ObjectKind::Lamp)
            .to_vec(),
            Group::Sensors => {
                let mut v: Vec<ObjectKind> = [
                    SensorKind::Climate,
                    SensorKind::Contact,
                    SensorKind::Presence,
                    SensorKind::Generic,
                    SensorKind::Station,
                ]
                .map(ObjectKind::Sensor)
                .to_vec();
                // the thermostat stays a preset: its device lights the dial
                v.push(ObjectKind::Preset("thermostat".into()));
                v
            }
            _ => presets(g),
        };
        out.push((LibraryGroup::Catalogue(g), kinds));
    }
    // 1.3: stairs with the basic shapes; cameras, appliances and the vacuum with the
    // devices
    out[0].1.push(ObjectKind::Stairs);
    if let Some((_, devices)) = out
        .iter_mut()
        .find(|(g, _)| *g == LibraryGroup::Catalogue(Group::Devices))
    {
        use crate::model::ApplianceKind;
        devices.push(ObjectKind::Camera);
        devices.push(ObjectKind::Vacuum);
        devices.extend(
            [
                ApplianceKind::Washer,
                ApplianceKind::Dryer,
                ApplianceKind::Dishwasher,
                ApplianceKind::Oven,
            ]
            .map(ObjectKind::Appliance),
        );
    }
    out
}

/// Every object the library offers, in library order.
pub fn library() -> Vec<ObjectKind> {
    library_groups().into_iter().flat_map(|g| g.1).collect()
}

/// A new object of `kind` at point `at` of floor `floor` (index) with its default size,
/// height and an id that is fresh in the whole house. Presence sensors get a 120° / 6 m
/// field of view.
pub fn new_object(
    house: &House,
    floor: usize,
    kind: ObjectKind,
    at: (f32, f32),
) -> crate::model::Object {
    use crate::model::{Fov, LampKind, SensorKind};
    let used = |s: &str| {
        house
            .floors
            .iter()
            .flat_map(|f| &f.objects)
            .any(|o| o.id.as_str() == s)
    };
    let id = ObjectId(next_id("o", used));
    let Some(floor) = house.floors.get(floor) else {
        return crate::model::Object {
            appliance: None,
            room_switch: true,
            motion: None,
            power: None,
            id,
            kind,
            pos: (at.0, at.1, 0.0),
            yaw: 0.0,
            size: (0.5, 0.5, 0.5),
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
        };
    };
    let ceiling = floor.height;
    let (size, z) = match &kind {
        ObjectKind::Box => ((0.5, 0.5, 0.5), 0.0),
        ObjectKind::Cylinder => ((0.4, 0.4, 0.6), 0.0),
        ObjectKind::Preset(id) => (
            crate::presets::preset(id).map_or((0.5, 0.5, 0.5), |p| p.default_size),
            0.0,
        ),
        ObjectKind::Server => (
            crate::presets::preset("server").map_or((0.6, 1.0, 2.0), |p| p.default_size),
            0.0,
        ),
        ObjectKind::Lamp(l) => match l {
            LampKind::Ceiling => ((0.4, 0.4, 0.1), ceiling - 0.1),
            LampKind::Pendant => ((0.4, 0.4, 0.8), ceiling - 0.8),
            LampKind::FloorLamp => ((0.35, 0.35, 1.6), 0.0),
            LampKind::TableLamp => ((0.3, 0.3, 0.5), 0.75),
            LampKind::Spot => ((0.12, 0.12, 0.12), ceiling - 0.12),
            LampKind::LedStrip => ((0.03, 0.03, 0.02), ceiling - 0.3),
            LampKind::Generic => ((0.3, 0.3, 0.3), 0.0),
        },
        ObjectKind::Sensor(_) => ((0.08, 0.08, 0.08), 1.5),
        ObjectKind::Camera => ((0.12, 0.12, 0.12), (ceiling - 0.3).max(0.0)),
        ObjectKind::Appliance(_) => ((0.6, 0.6, 0.85), 0.0),
        ObjectKind::Vacuum => ((0.35, 0.35, 0.1), 0.0),
        ObjectKind::Stairs => ((1.0, 3.0, ceiling), 0.0),
    };
    let points = if kind == ObjectKind::Lamp(LampKind::LedStrip) {
        vec![at, (at.0 + 1.0, at.1)]
    } else {
        Vec::new()
    };
    let fov = match kind {
        ObjectKind::Sensor(SensorKind::Presence) => Some(Fov {
            h_deg: 120.0,
            range_m: 6.0,
        }),
        ObjectKind::Camera => Some(Fov {
            h_deg: 90.0,
            range_m: 6.0,
        }),
        _ => None,
    };
    crate::model::Object {
        appliance: None,
        room_switch: true,
        motion: None,
        power: None,
        id,
        kind,
        pos: (at.0, at.1, z),
        yaw: 0.0,
        size,
        entity: None,
        overlay: None,
        fov,
        device: None,
        points,
        remote: None,
        station: None,
        look: None,
        server: None,
        targets: Vec::new(),
    }
}

fn floor_index(house: &House, id: &FloorId) -> Result<usize, EditError> {
    house
        .floors
        .iter()
        .position(|f| &f.id == id)
        .ok_or_else(|| not_found(id))
}

impl EditCommand {
    /// Whether the edit changes the floor list or the views (undo then snapshots the whole
    /// house).
    fn house_scope(&self) -> bool {
        match self {
            Self::AddFloor { .. }
            | Self::RenameFloor { .. }
            | Self::MoveFloor { .. }
            | Self::DeleteFloor { .. }
            | Self::SetFloorLevels { .. }
            | Self::SaveView { .. }
            | Self::DeleteView { .. }
            | Self::SetHomeView { .. }
            | Self::SetTriggers { .. } => true,
            Self::Batch(cmds) => cmds.iter().any(Self::house_scope),
            _ => false,
        }
    }

    /// The floors this edit touches.
    pub fn floors(&self) -> Vec<FloorId> {
        let mut out = Vec::new();
        self.collect_floors(&mut out);
        out
    }

    fn collect_floors(&self, out: &mut Vec<FloorId>) {
        match self {
            Self::MoveNode { floor, .. }
            | Self::SetWall { floor, .. }
            | Self::AddWallChain { floor, .. }
            | Self::AddRoom { floor, .. }
            | Self::RenameRoom { floor, .. }
            | Self::AddArea { floor, .. }
            | Self::SetOutdoor { floor, .. }
            | Self::DeleteRoom { floor, .. }
            | Self::AddOpening { floor, .. }
            | Self::SetOpening { floor, .. }
            | Self::DeleteOpening { floor, .. }
            | Self::AddObject { floor, .. }
            | Self::SetObjectTransform { floor, .. }
            | Self::DeleteObject { floor, .. }
            | Self::SetObjectPoints { floor, .. }
            | Self::SetEntity { floor, .. }
            | Self::SetOverlay { floor, .. }
            | Self::SetLook { floor, .. }
            | Self::SetStation { floor, .. }
            | Self::SetObjectServer { floor, .. }
            | Self::SetRoomSwitch { floor, .. }
            | Self::SetPresence { floor, .. }
            | Self::SetRoof { floor, .. }
            | Self::AddVoid { floor, .. }
            | Self::DeleteVoid { floor, .. }
            | Self::SetUnderlay { floor, .. } => {
                if !out.contains(floor) {
                    out.push(floor.clone());
                }
            }
            Self::RenameFloor { floor, .. }
            | Self::MoveFloor { floor, .. }
            | Self::DeleteFloor { floor }
            | Self::SetFloorLevels { floor, .. } => {
                if !out.contains(floor) {
                    out.push(floor.clone());
                }
            }
            Self::AddFloor { .. }
            | Self::SaveView { .. }
            | Self::DeleteView { .. }
            | Self::SetHomeView { .. }
            | Self::SetTriggers { .. } => {}
            Self::Batch(cmds) => cmds.iter().for_each(|c| c.collect_floors(out)),
        }
    }

    /// Applies the edit without validation (the stack validates and rolls back).
    fn apply_to(&self, house: &mut House) -> Result<(), EditError> {
        match self {
            Self::MoveNode { floor, node, to } => {
                let f = floor_mut(house, floor)?;
                *f.nodes.get_mut(node).ok_or_else(|| not_found(node))? = *to;
            }
            Self::SetWall {
                floor,
                wall,
                thickness,
                height,
            } => {
                let f = floor_mut(house, floor)?;
                let w = f
                    .walls
                    .iter_mut()
                    .find(|w| &w.id == wall)
                    .ok_or_else(|| not_found(wall))?;
                if let Some(t) = thickness {
                    w.thickness = *t;
                }
                if let Some(h) = height {
                    w.height = *h;
                }
            }
            Self::AddWallChain {
                floor,
                points,
                thickness,
            } => add_wall_chain(floor_mut(house, floor)?, points, *thickness)?,
            Self::AddRoom {
                floor,
                boundary,
                name,
                exterior,
            } => {
                let f = floor_mut(house, floor)?;
                let id = RoomId(next_id("r", |s| f.rooms.iter().any(|r| r.id.as_str() == s)));
                f.rooms.push(crate::model::Room {
                    power: None,
                    scenes: Vec::new(),
                    vacuum_segment: None,
                    id,
                    name: name.clone(),
                    boundary: boundary.clone(),
                    climate: None,
                    occupancy: None,
                    outdoor: false,
                });
                if *exterior {
                    let ext = exterior_walls(f);
                    for w in &mut f.walls {
                        if ext.contains(&w.id) && (w.thickness - INTERIOR_THICKNESS).abs() < 1e-6 {
                            w.thickness = EXTERIOR_THICKNESS;
                        }
                    }
                }
            }
            Self::AddArea {
                floor,
                points,
                name,
            } => {
                let f = floor_mut(house, floor)?;
                let mut pts: Vec<glam::Vec2> =
                    points.iter().map(|&p| glam::Vec2::from(p)).collect();
                if pts.len() >= 4 && !crate::roof::is_simple(&pts) {
                    return Err(EditError::Refused("area-crosses".into()));
                }
                let area = crate::rooms::signed_area(&pts);
                if pts.len() < 3 || area.abs() < 0.01 {
                    return Err(EditError::Refused("area-too-small".into()));
                }
                // counter-clockwise, like the rooms the editor detects
                if area < 0.0 {
                    pts.reverse();
                }
                let mut boundary: Vec<NodeId> = Vec::with_capacity(pts.len());
                for p in pts {
                    let n = node_at(f, p);
                    if boundary.contains(&n) {
                        return Err(EditError::Refused("area-too-small".into()));
                    }
                    boundary.push(n);
                }
                let id = RoomId(next_id("r", |s| f.rooms.iter().any(|r| r.id.as_str() == s)));
                f.rooms.push(crate::model::Room {
                    power: None,
                    scenes: Vec::new(),
                    vacuum_segment: None,
                    id,
                    name: name.clone(),
                    boundary,
                    climate: None,
                    occupancy: None,
                    outdoor: true,
                });
            }
            Self::SetOutdoor {
                floor,
                room,
                outdoor,
            } => {
                let f = floor_mut(house, floor)?;
                f.rooms
                    .iter_mut()
                    .find(|r| &r.id == room)
                    .ok_or_else(|| not_found(room))?
                    .outdoor = *outdoor;
            }
            Self::RenameRoom { floor, room, name } => {
                let f = floor_mut(house, floor)?;
                let r = f
                    .rooms
                    .iter_mut()
                    .find(|r| &r.id == room)
                    .ok_or_else(|| not_found(room))?;
                r.name = name.clone();
            }
            Self::DeleteRoom { floor, room } => {
                let f = floor_mut(house, floor)?;
                let i = f
                    .rooms
                    .iter()
                    .position(|r| &r.id == room)
                    .ok_or_else(|| not_found(room))?;
                let gone = f.rooms.remove(i);
                // an outdoor area's own corners belong to no wall: they go with it (review M6)
                for n in &gone.boundary {
                    let used = f.walls.iter().any(|w| &w.from == n || &w.to == n)
                        || f.rooms.iter().any(|r| r.boundary.contains(n));
                    if !used {
                        f.nodes.remove(n);
                    }
                }
            }
            Self::AddOpening {
                floor,
                wall,
                opening,
            } => wall_mut(floor_mut(house, floor)?, wall)?
                .openings
                .push(opening.clone()),
            Self::SetOpening {
                floor,
                wall,
                id,
                patch,
            } => {
                let o = opening_mut(wall_mut(floor_mut(house, floor)?, wall)?, id)?;
                let p = patch.clone();
                o.offset = p.offset.unwrap_or(o.offset);
                o.width = p.width.unwrap_or(o.width);
                o.height = p.height.unwrap_or(o.height);
                o.sill = p.sill.unwrap_or(o.sill);
                o.hinge = p.hinge.unwrap_or(o.hinge);
                o.swing = p.swing.unwrap_or(o.swing);
                o.kind = p.kind.unwrap_or(o.kind);
                if let Some(c) = p.contact {
                    o.contact = c;
                }
                if let Some(c) = p.contact_right {
                    o.contact_right = c;
                }
                if o.kind != OpeningKind::DoubleWindow {
                    o.contact_right = None;
                }
            }
            Self::DeleteOpening { floor, wall, id } => {
                let w = wall_mut(floor_mut(house, floor)?, wall)?;
                let i = w
                    .openings
                    .iter()
                    .position(|o| &o.id == id)
                    .ok_or_else(|| not_found(id))?;
                w.openings.remove(i);
            }
            Self::AddObject { floor, object } => {
                floor_mut(house, floor)?.objects.push((**object).clone())
            }
            Self::SetObjectTransform {
                floor,
                id,
                pos,
                yaw,
                size,
            } => {
                let o = object_mut(floor_mut(house, floor)?, id)?;
                // an LED strip's polyline (floor coordinates) moves and turns with it
                if !o.points.is_empty() {
                    let (old_c, new_c) = (
                        glam::Vec2::new(o.pos.0, o.pos.1),
                        glam::Vec2::new(pos.0, pos.1),
                    );
                    let turn = glam::Mat2::from_angle((yaw - o.yaw).to_radians());
                    for p in &mut o.points {
                        let q = new_c + turn * (glam::Vec2::from(*p) - old_c);
                        *p = (q.x, q.y);
                    }
                }
                o.pos = *pos;
                o.yaw = yaw.rem_euclid(360.0);
                o.size = *size;
            }
            Self::DeleteObject { floor, id } => {
                let f = floor_mut(house, floor)?;
                let i = f
                    .objects
                    .iter()
                    .position(|o| &o.id == id)
                    .ok_or_else(|| not_found(id))?;
                f.objects.remove(i);
            }
            Self::SetObjectPoints { floor, id, points } => {
                object_mut(floor_mut(house, floor)?, id)?.points = points.clone();
            }
            Self::SetStation { floor, id, binding } => {
                object_mut(floor_mut(house, floor)?, id)?.station = binding.clone();
            }
            Self::SetPresence {
                floor,
                id,
                targets,
                fov,
            } => {
                let o = object_mut(floor_mut(house, floor)?, id)?;
                o.targets.clone_from(targets);
                o.fov = *fov;
            }
            Self::SetObjectServer { floor, id, server } => {
                object_mut(floor_mut(house, floor)?, id)?.server = server.clone();
            }
            Self::SetRoomSwitch { floor, id, on } => {
                object_mut(floor_mut(house, floor)?, id)?.room_switch = *on;
            }
            Self::SetLook { floor, id, look } => {
                let o = object_mut(floor_mut(house, floor)?, id)?;
                if let Some(l) = look
                    && !crate::presets::look_fits(&o.kind, l)
                {
                    return Err(EditError::Refused("look-mismatch".into()));
                }
                o.look = look.clone();
            }
            Self::SetOverlay {
                floor,
                id,
                visibility,
            } => {
                let o = object_mut(floor_mut(house, floor)?, id)?;
                o.overlay = (*visibility != crate::model::OverlayVisibility::Always).then_some(
                    crate::model::OverlayPrefs {
                        visibility: *visibility,
                    },
                );
            }
            Self::SetEntity {
                floor,
                target,
                entity,
            } => {
                let f = floor_mut(house, floor)?;
                match target {
                    EntityTarget::Object(id) => object_mut(f, id)?.entity = entity.clone(),
                    EntityTarget::ObjectRemote(id) => object_mut(f, id)?.remote = entity.clone(),
                    EntityTarget::OpeningContact(w, o) => {
                        opening_mut(wall_mut(f, w)?, o)?.contact = entity.clone();
                    }
                    EntityTarget::OpeningContactRight(w, o) => {
                        opening_mut(wall_mut(f, w)?, o)?.contact_right = entity.clone();
                    }
                    EntityTarget::RoomOccupancy(room) => {
                        f.rooms
                            .iter_mut()
                            .find(|r| &r.id == room)
                            .ok_or_else(|| not_found(room))?
                            .occupancy
                            .clone_from(entity);
                    }
                    EntityTarget::RoomClimate(room, slot) => {
                        let r = f
                            .rooms
                            .iter_mut()
                            .find(|r| &r.id == room)
                            .ok_or_else(|| not_found(room))?;
                        let c = r.climate.get_or_insert_with(Default::default);
                        match slot {
                            ClimateSlot::Temperature => c.temperature = entity.clone(),
                            ClimateSlot::Humidity => c.humidity = entity.clone(),
                            ClimateSlot::Co2 => c.co2 = entity.clone(),
                            ClimateSlot::Value(i) => match (entity, *i < c.values.len()) {
                                (Some(e), true) => c.values[*i] = e.clone(),
                                (Some(e), false) => c.values.push(e.clone()),
                                (None, true) => {
                                    c.values.remove(*i);
                                }
                                (None, false) => {}
                            },
                        }
                        if c.is_empty() {
                            r.climate = None;
                        }
                    }
                }
            }
            Self::SetTriggers { triggers } => house.triggers.clone_from(triggers),
            Self::SaveView { view } => match house.views.iter_mut().find(|v| v.name == view.name) {
                Some(v) => {
                    *v = crate::model::View {
                        home: v.home,
                        ..view.clone()
                    }
                }
                None => house.views.push(view.clone()),
            },
            Self::DeleteView { name } => {
                let i = house
                    .views
                    .iter()
                    .position(|v| &v.name == name)
                    .ok_or_else(|| not_found(name))?;
                house.views.remove(i);
            }
            Self::SetHomeView { floor, name } => {
                if !house
                    .views
                    .iter()
                    .any(|v| &v.name == name && &v.floor == floor)
                {
                    return Err(not_found(name));
                }
                for v in house.views.iter_mut().filter(|v| &v.floor == floor) {
                    v.home = &v.name == name;
                }
            }
            Self::AddFloor { name } => {
                let elevation = house
                    .floors
                    .iter()
                    .map(|f| f.elevation + f.height)
                    .fold(0.0f32, f32::max);
                let id = FloorId(next_id("f", |s| {
                    house.floors.iter().any(|f| f.id.as_str() == s)
                }));
                house.floors.push(Floor {
                    underlay: None,
                    voids: Vec::new(),
                    id,
                    name: name.clone(),
                    elevation,
                    height: NEW_FLOOR_HEIGHT,
                    nodes: Default::default(),
                    walls: Vec::new(),
                    rooms: Vec::new(),
                    objects: Vec::new(),
                    measurements: Vec::new(),
                    roof: None,
                });
            }
            Self::RenameFloor { floor, name } => floor_mut(house, floor)?.name = name.clone(),
            Self::MoveFloor { floor, to_index } => {
                let i = floor_index(house, floor)?;
                let f = house.floors.remove(i);
                let to = (*to_index).min(house.floors.len());
                house.floors.insert(to, f);
            }
            Self::DeleteFloor { floor } => {
                let i = floor_index(house, floor)?;
                if house.floors.len() == 1 {
                    return Err(EditError::Refused("last-floor".into()));
                }
                house.floors.remove(i);
                house.views.retain(|v| &v.floor != floor);
            }
            Self::SetFloorLevels {
                floor,
                elevation,
                height,
            } => {
                let f = floor_mut(house, floor)?;
                f.elevation = *elevation;
                f.height = *height;
            }
            Self::SetRoof { floor, roof } => floor_mut(house, floor)?.roof = *roof,
            Self::AddVoid { floor, points } => {
                let f = floor_mut(house, floor)?;
                let pts: Vec<glam::Vec2> = points.iter().map(|&p| glam::Vec2::from(p)).collect();
                if pts.len() >= 4 && !crate::roof::is_simple(&pts) {
                    return Err(EditError::Refused("void-crosses".into()));
                }
                if pts.len() < 3 || crate::rooms::signed_area(&pts).abs() < 0.01 {
                    return Err(EditError::Refused("void-too-small".into()));
                }
                if crate::floors::void_room(f, &pts).is_none() {
                    return Err(EditError::Refused("void-outside-room".into()));
                }
                let used = |id: &str| f.voids.iter().any(|v| &*v.id == id);
                let id = next_id("v", used);
                f.voids.push(crate::model::FloorVoid {
                    id,
                    points: points.clone(),
                });
            }
            Self::DeleteVoid { floor, id } => {
                let f = floor_mut(house, floor)?;
                let i = f
                    .voids
                    .iter()
                    .position(|v| v.id == *id)
                    .ok_or_else(|| EditError::NotFound(id.clone()))?;
                f.voids.remove(i);
            }
            Self::SetUnderlay { floor, underlay } => {
                floor_mut(house, floor)?.underlay = underlay.clone();
            }
            Self::Batch(cmds) => {
                for c in cmds {
                    c.apply_to(house)?;
                }
            }
        }
        Ok(())
    }
}

/// The smallest `<prefix><k>` (k ≥ 1) not in use.
pub fn next_id(prefix: &str, used: impl Fn(&str) -> bool) -> Box<str> {
    (1..)
        .map(|k| format!("{prefix}{k}"))
        .find(|id| !used(id))
        .expect("an unused id exists")
        .into()
}

fn pos(f: &Floor, n: &NodeId) -> Result<glam::Vec2, EditError> {
    f.nodes
        .get(n)
        .map(|&p| glam::Vec2::from(p))
        .ok_or_else(|| not_found(n))
}

/// The node at `p`: an existing one within 1 mm, or a new one.
fn node_at(f: &mut Floor, p: glam::Vec2) -> NodeId {
    if let Some((id, _)) = f
        .nodes
        .iter()
        .find(|(_, q)| glam::Vec2::from(**q).distance(p) < MERGE_M)
    {
        return id.clone();
    }
    let id = NodeId(next_id("n", |s| f.nodes.contains_key(&NodeId::from(s))));
    f.nodes.insert(id.clone(), (p.x, p.y));
    id
}

/// Splits `wall` at `t` (0…1) with a node; the openings stay where they are. Returns the
/// node. A split through an opening is refused.
fn split_wall(f: &mut Floor, wall: &WallId, t: f32) -> Result<NodeId, EditError> {
    let i = f
        .walls
        .iter()
        .position(|w| &w.id == wall)
        .ok_or_else(|| not_found(wall))?;
    let (a, b) = (pos(f, &f.walls[i].from)?, pos(f, &f.walls[i].to)?);
    let p = a + (b - a) * t.clamp(0.0, 1.0);
    let n = node_at(f, p);
    if n == f.walls[i].from || n == f.walls[i].to {
        return Ok(n);
    }
    let cut = a.distance(p);
    if f.walls[i]
        .openings
        .iter()
        .any(|o| o.offset < cut && o.offset + o.width > cut)
    {
        return Err(EditError::Refused("split-hits-opening".into()));
    }
    let new_id = WallId(next_id("w", |s| f.walls.iter().any(|w| w.id.as_str() == s)));
    let w = &mut f.walls[i];
    let (keep, mut moved): (Vec<_>, Vec<_>) = w.openings.drain(..).partition(|o| o.offset < cut);
    for o in &mut moved {
        o.offset -= cut;
    }
    w.openings = keep;
    let second = crate::model::Wall {
        id: new_id,
        from: n.clone(),
        to: w.to.clone(),
        thickness: w.thickness,
        height: w.height,
        openings: moved,
    };
    w.to = n.clone();
    f.walls.insert(i + 1, second);
    Ok(n)
}

/// Where segment a–b properly crosses wall c–d (strictly inside both), as (s on a–b, t on
/// c–d).
fn crossing(a: glam::Vec2, b: glam::Vec2, c: glam::Vec2, d: glam::Vec2) -> Option<(f32, f32)> {
    let r = b - a;
    let q = d - c;
    let den = r.perp_dot(q);
    if den.abs() < 1e-9 {
        return None;
    }
    let s = (c - a).perp_dot(q) / den;
    let t = (c - a).perp_dot(r) / den;
    let eps = 1e-4;
    (s > eps && s < 1.0 - eps && t > eps && t < 1.0 - eps).then_some((s, t))
}

fn add_wall_chain(f: &mut Floor, points: &[WallPoint], thickness: f32) -> Result<(), EditError> {
    let mut nodes = Vec::with_capacity(points.len());
    for p in points {
        let n = match p {
            WallPoint::Node(n) => {
                pos(f, n)?;
                n.clone()
            }
            WallPoint::New(x, y) => {
                if !(x.is_finite() && y.is_finite()) {
                    return Err(EditError::Refused("not-a-number".into()));
                }
                let p = glam::Vec2::new(*x, *y);
                // a point on an existing wall splits it (no overlapping duplicates)
                match wall_under(f, p) {
                    Some((w, t))
                        if !f
                            .nodes
                            .values()
                            .any(|q| glam::Vec2::from(*q).distance(p) < MERGE_M) =>
                    {
                        split_wall(f, &w, t)?
                    }
                    _ => node_at(f, p),
                }
            }
            WallPoint::OnWall(w, t) => split_wall(f, w, *t)?,
        };
        if nodes.last() != Some(&n) {
            nodes.push(n);
        }
    }
    for pair in nodes.windows(2) {
        let (start, end) = (pair[0].clone(), pair[1].clone());
        // walk the segment, splitting every wall it crosses
        let mut at = start;
        loop {
            let (a, b) = (pos(f, &at)?, pos(f, &end)?);
            let hit = f
                .walls
                .iter()
                .filter(|w| ![&w.from, &w.to].contains(&&at) && ![&w.from, &w.to].contains(&&end))
                .filter_map(|w| {
                    let (c, d) = (pos(f, &w.from).ok()?, pos(f, &w.to).ok()?);
                    crossing(a, b, c, d).map(|(s, t)| (s, t, w.id.clone()))
                })
                .min_by(|x, y| x.0.total_cmp(&y.0));
            // an existing node lying on the segment comes first if it is nearer
            let on_node = f
                .nodes
                .iter()
                .filter(|(id, _)| **id != at && **id != end)
                .filter_map(|(id, q)| {
                    let q = glam::Vec2::from(*q);
                    let ab = b - a;
                    let s = (q - a).dot(ab) / ab.length_squared();
                    let off = (a + ab * s).distance(q);
                    (s > 1e-4 && s < 1.0 - 1e-4 && off < MERGE_M).then(|| (s, id.clone()))
                })
                .min_by(|x, y| x.0.total_cmp(&y.0));
            let next = match (hit, on_node) {
                (Some((sh, _, _)), Some((sn, n))) if sn <= sh => n,
                (Some((_, t, wall)), _) => split_wall(f, &wall, t)?,
                (None, Some((_, n))) => n,
                (None, None) => end.clone(),
            };
            add_wall(f, &at, &next, thickness);
            if next == end {
                break;
            }
            at = next;
        }
    }
    Ok(())
}

/// The wall whose centre line passes within 1 mm of `p` (strictly between its ends), with
/// the position along it.
fn wall_under(f: &Floor, p: glam::Vec2) -> Option<(WallId, f32)> {
    f.walls.iter().find_map(|w| {
        let a = glam::Vec2::from(*f.nodes.get(&w.from)?);
        let b = glam::Vec2::from(*f.nodes.get(&w.to)?);
        let ab = b - a;
        let t = (p - a).dot(ab) / ab.length_squared();
        ((1e-4..1.0 - 1e-4).contains(&t) && (a + ab * t).distance(p) < MERGE_M)
            .then(|| (w.id.clone(), t))
    })
}

/// Whether two walls cross, overlap, or one ends on the other without a shared node: the
/// wall graph must stay planar (phase 2 review I4).
pub fn walls_cross(f: &Floor) -> Option<WallId> {
    let seg = |w: &crate::model::Wall| -> Option<(glam::Vec2, glam::Vec2)> {
        Some((
            glam::Vec2::from(*f.nodes.get(&w.from)?),
            glam::Vec2::from(*f.nodes.get(&w.to)?),
        ))
    };
    let on_interior = |p: glam::Vec2, a: glam::Vec2, b: glam::Vec2| {
        let ab = b - a;
        let t = (p - a).dot(ab) / ab.length_squared();
        t > 1e-4 && t < 1.0 - 1e-4 && (a + ab * t).distance(p) < MERGE_M
    };
    for (i, w1) in f.walls.iter().enumerate() {
        let Some((a, b)) = seg(w1) else { continue };
        for w2 in &f.walls[i + 1..] {
            let Some((c, d)) = seg(w2) else { continue };
            let shared = [&w1.from, &w1.to]
                .iter()
                .any(|n| **n == w2.from || **n == w2.to);
            // an end of one wall on the inside of the other (also catches collinear overlap)
            let touching = on_interior(c, a, b)
                || on_interior(d, a, b)
                || on_interior(a, c, d)
                || on_interior(b, c, d);
            if touching || (!shared && crossing(a, b, c, d).is_some()) {
                return Some(w2.id.clone());
            }
        }
    }
    None
}

/// Adds a wall between two nodes unless one already joins them.
fn add_wall(f: &mut Floor, a: &NodeId, b: &NodeId, thickness: f32) {
    if a == b
        || f.walls
            .iter()
            .any(|w| (&w.from == a && &w.to == b) || (&w.from == b && &w.to == a))
    {
        return;
    }
    let id = WallId(next_id("w", |s| f.walls.iter().any(|w| w.id.as_str() == s)));
    f.walls.push(crate::model::Wall {
        id,
        from: a.clone(),
        to: b.clone(),
        thickness,
        height: None,
        openings: Vec::new(),
    });
}

/// Walls that border exactly one room (their midpoint lies on exactly one room outline).
pub fn exterior_walls(f: &Floor) -> Vec<WallId> {
    let outlines: Vec<Vec<glam::Vec2>> = f
        .rooms
        .iter()
        .map(|r| {
            r.boundary
                .iter()
                .filter_map(|n| f.nodes.get(n).map(|&p| glam::Vec2::from(p)))
                .collect()
        })
        .collect();
    f.walls
        .iter()
        .filter(|w| {
            let (Ok(a), Ok(b)) = (pos(f, &w.from), pos(f, &w.to)) else {
                return false;
            };
            let mid = (a + b) / 2.0;
            let rooms = outlines
                .iter()
                .filter(|ring| {
                    (0..ring.len()).any(|i| {
                        let (c, d) = (ring[i], ring[(i + 1) % ring.len()]);
                        let cd = d - c;
                        let t = ((mid - c).dot(cd) / cd.length_squared()).clamp(0.0, 1.0);
                        (c + cd * t).distance(mid) < 1e-3
                    })
                })
                .count();
            rooms == 1
        })
        .map(|w| w.id.clone())
        .collect()
}

/// What undo restores: some floors, or all floors and views.
#[derive(Clone, Debug)]
enum Snap {
    Floors(Vec<Floor>),
    House {
        floors: Vec<Floor>,
        views: Vec<crate::model::View>,
        triggers: Vec<Entity>,
    },
}

impl Snap {
    fn take(house: &House, scope_house: bool, ids: &[FloorId]) -> Result<Self, EditError> {
        Ok(if scope_house {
            Self::House {
                floors: house.floors.clone(),
                views: house.views.clone(),
                triggers: house.triggers.clone(),
            }
        } else {
            Self::Floors(snapshot(house, ids)?)
        })
    }

    fn restore(&self, house: &mut House) {
        match self {
            Self::Floors(f) => restore(house, f),
            Self::House {
                floors,
                views,
                triggers,
            } => {
                house.floors.clone_from(floors);
                house.views.clone_from(views);
                house.triggers.clone_from(triggers);
            }
        }
    }

    /// The floors to rebuild after restoring.
    fn ids(&self) -> Vec<FloorId> {
        match self {
            Self::Floors(f) | Self::House { floors: f, .. } => ids(f),
        }
    }
}

/// The house before and after an edit.
#[derive(Clone, Debug)]
struct Entry {
    before: Snap,
    after: Snap,
}

fn snapshot(house: &House, ids: &[FloorId]) -> Result<Vec<Floor>, EditError> {
    ids.iter()
        .map(|id| {
            house
                .floors
                .iter()
                .find(|f| &f.id == id)
                .cloned()
                .ok_or_else(|| not_found(id))
        })
        .collect()
}

fn restore(house: &mut House, floors: &[Floor]) {
    for snap in floors {
        if let Some(f) = house.floors.iter_mut().find(|f| f.id == snap.id) {
            *f = snap.clone();
        }
    }
}

fn ids(floors: &[Floor]) -> Vec<FloorId> {
    floors.iter().map(|f| f.id.clone()).collect()
}

/// The undo/redo stack.
#[derive(Clone, Debug)]
pub struct EditStack {
    depth: usize,
    undo: Vec<Entry>,
    redo: Vec<Entry>,
}

impl EditStack {
    pub fn new(depth: usize) -> Self {
        Self {
            depth,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// Applies `cmd`, validates the result and records it. On error the house is
    /// unchanged. Returns the floors whose geometry must be rebuilt.
    pub fn apply(
        &mut self,
        house: &mut House,
        cmd: EditCommand,
    ) -> Result<Vec<FloorId>, EditError> {
        let scope = cmd.house_scope();
        let touched = cmd.floors();
        let before = Snap::take(house, scope, &touched)?;
        let checked = cmd.apply_to(house).and_then(|()| {
            let check_ids = if scope {
                ids(&house.floors)
            } else {
                touched.clone()
            };
            check(house, &check_ids)
        });
        if let Err(e) = checked {
            before.restore(house);
            return Err(e);
        }
        let after = Snap::take(house, scope, &touched)?;
        let touched = if scope { after.ids() } else { touched };
        self.undo.push(Entry { before, after });
        if self.undo.len() > self.depth {
            self.undo.remove(0);
        }
        self.redo.clear();
        Ok(touched)
    }

    /// Undoes the last edit; returns the floors it touched.
    pub fn undo(&mut self, house: &mut House) -> Option<Vec<FloorId>> {
        let e = self.undo.pop()?;
        e.before.restore(house);
        let touched = e.before.ids();
        self.redo.push(e);
        Some(touched)
    }

    /// Redoes the last undone edit; returns the floors it touched.
    pub fn redo(&mut self, house: &mut House) -> Option<Vec<FloorId>> {
        let e = self.redo.pop()?;
        e.after.restore(house);
        let touched = e.after.ids();
        self.undo.push(e);
        Some(touched)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

/// References and numbers of the whole house; geometry and a planar wall graph on the
/// touched floors.
fn check(house: &House, touched: &[FloorId]) -> Result<(), EditError> {
    validate(house).map_err(EditError::Invalid)?;
    for f in house.floors.iter().filter(|f| touched.contains(&f.id)) {
        if walls_cross(f).is_some() {
            return Err(EditError::Refused("walls-cross".into()));
        }
        build_floor_geometry(f).map_err(EditError::Geometry)?;
    }
    Ok(())
}

/// What is under a point of the plan view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hit {
    Node(crate::model::NodeId),
    Opening(WallId, OpeningId),
    Object(crate::model::ObjectId),
    Wall(WallId),
}

/// Minimum distance from `p` to the line segment `[a, b]`.
fn dist_to_segment(p: glam::Vec2, a: glam::Vec2, b: glam::Vec2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 <= 1e-12 {
        return a.distance(p);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    (a + ab * t).distance(p)
}

/// Tests whether `p` hits `o` with a minimum pick radius `tol_m` (F11: thin objects like
/// LED strips and wall lamps stay easy to click). Returns `(footprint_area, outside_dist)`
/// so smaller objects sitting over larger furniture win.
fn hit_object(o: &crate::Object, p: glam::Vec2, tol_m: f32) -> Option<(f32, f32)> {
    use glam::Vec2;
    if o.points.len() >= 2 {
        let half_w = o.size.0.min(o.size.1).max(0.0) / 2.0;
        let pick_r = half_w.max(tol_m);
        let mut min_d = f32::INFINITY;
        let mut total_len = 0.0f32;
        for w in o.points.windows(2) {
            let (a, b) = (Vec2::from(w[0]), Vec2::from(w[1]));
            min_d = min_d.min(dist_to_segment(p, a, b));
            total_len += a.distance(b);
        }
        if min_d <= pick_r {
            let area = total_len * (half_w * 2.0).max(0.02);
            return Some((area, (min_d - half_w).max(0.0)));
        }
        return None;
    }
    let local = glam::Mat2::from_angle(-o.yaw.to_radians()) * (p - Vec2::new(o.pos.0, o.pos.1));
    let (hx, hy) = (o.size.0 / 2.0, o.size.1 / 2.0);
    let (pick_hx, pick_hy) = (hx.max(tol_m), hy.max(tol_m));
    if local.x.abs() <= pick_hx && local.y.abs() <= pick_hy {
        let outside =
            Vec2::new((local.x.abs() - hx).max(0.0), (local.y.abs() - hy).max(0.0)).length();
        let area = (o.size.0 * o.size.1).max(0.0);
        return Some((area, outside));
    }
    None
}

/// The thing at `p` (floor coordinates) within `tol_m`: a node first, then an opening, then
/// an object (its rotated footprint or polyline, padded to at least `tol_m` for thin
/// objects, F11), then a wall (its centre line ± half the thickness).
pub fn hit_test(floor: &Floor, p: glam::Vec2, tol_m: f32) -> Option<Hit> {
    use glam::Vec2;
    let node = floor
        .nodes
        .iter()
        .map(|(id, &q)| (id, Vec2::from(q).distance(p)))
        .filter(|(_, d)| *d <= tol_m)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((id, _)) = node {
        return Some(Hit::Node(id.clone()));
    }
    for w in &floor.walls {
        let (Some(&a), Some(&b)) = (floor.nodes.get(&w.from), floor.nodes.get(&w.to)) else {
            continue;
        };
        let (a, b) = (Vec2::from(a), Vec2::from(b));
        let dir = (b - a).normalize_or_zero();
        let along = (p - a).dot(dir);
        let across = (p - a).perp_dot(dir).abs();
        if across > w.thickness / 2.0 + tol_m {
            continue;
        }
        if let Some(o) = w
            .openings
            .iter()
            .find(|o| along >= o.offset && along <= o.offset + o.width)
        {
            return Some(Hit::Opening(w.id.clone(), o.id.clone()));
        }
    }
    // among hitting objects, prefer the smallest footprint (a strip or lamp on a sofa wins),
    // then closest to the actual shape, then topmost (last in file order)
    let mut best_obj: Option<(&crate::Object, f32, f32)> = None;
    for o in floor.objects.iter().rev() {
        let Some((area, outside)) = hit_object(o, p, tol_m) else {
            continue;
        };
        let better = match best_obj {
            None => true,
            Some((_, best_area, best_out)) => {
                (area < best_area - 1e-4)
                    || ((area - best_area).abs() <= 1e-4 && outside < best_out)
            }
        };
        if better {
            best_obj = Some((o, area, outside));
        }
    }
    if let Some((o, _, _)) = best_obj {
        return Some(Hit::Object(o.id.clone()));
    }
    floor
        .walls
        .iter()
        .filter_map(|w| {
            let a = Vec2::from(*floor.nodes.get(&w.from)?);
            let b = Vec2::from(*floor.nodes.get(&w.to)?);
            let d = dist_to_segment(p, a, b);
            (d <= w.thickness / 2.0 + tol_m).then_some((w, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(w, _)| Hit::Wall(w.id.clone()))
}
