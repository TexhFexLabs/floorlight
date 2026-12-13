//! House file schema v2 (SPEC §10.1, ADR 0067): types, migration, validation, RON
//! (de)serialisation.
//!
//! Storage is always in metres. Coordinates: x/y in the floor plane, z up.

use std::collections::{BTreeMap, HashSet};
use std::fmt;

use floorlight_protocol::{EntityRef, SourceId};
use serde::{Deserialize, Serialize};

/// The schema version this build writes. Schema 2 (1.3, ADR 0067) adds optional fields and
/// enum variants only; a schema-1 file reads as schema 2 unchanged.
pub const SCHEMA_VERSION: u32 = 2;

macro_rules! id_type {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub Box<str>);

        impl From<&str> for $name {
            fn from(s: &str) -> Self {
                Self(s.into())
            }
        }

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

id_type!(NodeId);
id_type!(WallId);
id_type!(OpeningId);
id_type!(RoomId);
id_type!(ObjectId);
id_type!(FloorId);

/// An entity reference in a house file: `Entity("light.kitchen")` for the primary Home
/// Assistant (source 0), `Entity("2:sensor.cpu")` for source 2 (another HA instance or a
/// data source from `hub.toml`; P7.8.2).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename = "Entity")]
pub struct Entity(pub Box<str>);

impl Entity {
    pub fn to_ref(&self) -> EntityRef {
        match self.0.split_once(':') {
            Some((n, id)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
                match n.parse::<u16>() {
                    Ok(source) => EntityRef::new(SourceId(source), id),
                    Err(_) => EntityRef::new(SourceId::default(), &self.0),
                }
            }
            _ => EntityRef::new(SourceId::default(), &self.0),
        }
    }

    /// The house file spelling of `r`: no prefix for source 0.
    pub fn from_ref(r: &EntityRef) -> Self {
        if r.source == SourceId::default() {
            Self(r.id.as_str().into())
        } else {
            Self(format!("{}:{}", r.source.0, r.id.as_str()).into())
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Units {
    #[default]
    Metric,
    Imperial,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct House {
    pub schema: u32,
    pub name: String,
    /// Clockwise from +Y.
    pub north_deg: f32,
    /// Display only.
    #[serde(default)]
    pub units: Units,
    pub floors: Vec<Floor>,
    #[serde(default)]
    pub views: Vec<View>,
    /// Scenes, scripts and buttons shown in the trigger bar (P7.1.4).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub triggers: Vec<Entity>,
    /// People shown in their rooms (1.3, ADR 0067): a `person` or `device_tracker` and an
    /// optional area sensor (Bermuda, ESPresense: `sensor.*_area`) that names the room.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<Person>,
    /// Area sensor values → rooms, for values that are neither a room id nor a room name
    /// (1.3): `[("Wohnzimmer", "living")]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub area_map: Vec<(Box<str>, RoomId)>,
    /// The home's energy flow for the energy card (1.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub energy: Option<EnergyFlow>,
}

impl House {
    /// Whether a camera object on some floor shows `entity` (owner decision E2,
    /// 2026-12-13: a viewer only gets pictures of cameras placed in the house).
    pub fn places_camera(&self, entity: &EntityRef) -> bool {
        self.floors.iter().flat_map(|f| &f.objects).any(|o| {
            o.kind == ObjectKind::Camera && o.entity.as_ref().is_some_and(|e| e.to_ref() == *entity)
        })
    }
}

/// A person shown in the house (1.3, ADR 0067).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Person {
    /// A `person.*` or `device_tracker.*` entity: home, away or a zone.
    pub entity: Entity,
    /// A sensor whose state names the room the person is in (`sensor.phone_area`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<Entity>,
}

/// Power sensors of the home's energy flow (1.3, ADR 0067). Each is a `sensor` in W or kW.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct EnergyFlow {
    /// Grid power: positive while importing, negative while exporting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<Entity>,
    /// Solar production (≥ 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solar: Option<Entity>,
    /// Battery power: positive while discharging into the home, negative while charging.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battery: Option<Entity>,
    /// The home's consumption; `None` = grid + solar + battery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<Entity>,
}

impl EnergyFlow {
    /// Every bound sensor: grid, solar, battery, home.
    pub fn entities(&self) -> impl Iterator<Item = &Entity> {
        self.grid
            .iter()
            .chain(&self.solar)
            .chain(&self.battery)
            .chain(&self.home)
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Floor {
    pub id: FloorId,
    pub name: String,
    pub elevation: f32,
    /// Ceiling height; also the default wall height.
    pub height: f32,
    pub nodes: BTreeMap<NodeId, (f32, f32)>,
    #[serde(default)]
    pub walls: Vec<Wall>,
    #[serde(default)]
    pub rooms: Vec<Room>,
    #[serde(default)]
    pub objects: Vec<Object>,
    /// Reserved for the WiFi map.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub measurements: Vec<Measurement>,
    /// The roof over this floor's walls (P7.6.1); normally only on the top floor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roof: Option<Roof>,
    /// A floor-plan image under the editor's plan view (1.3, ADR 0067).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underlay: Option<Underlay>,
    /// Openings in this floor's slab: a stairwell, an atrium (1.3, ADR 0067).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub voids: Vec<FloorVoid>,
}

/// The largest underlay image side, pixels (the content texture limit, ADR 0035).
pub const UNDERLAY_MAX_PX: u32 = 2048;

/// A floor-plan image placed under a floor (1.3, ADR 0067). The image lives in the hub's
/// asset store; the house names it by the SHA-256 of its stored bytes.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Underlay {
    /// The asset id (64 hex characters).
    pub asset: Box<str>,
    /// The stored image's size in pixels (each side ≤ [`UNDERLAY_MAX_PX`]).
    pub px: (u32, u32),
    /// Floor coordinates of the image's top-left pixel corner, metres.
    pub origin: (f32, f32),
    /// Metres per image pixel (from the two-point calibration).
    pub m_per_px: f32,
    /// Degrees, counter-clockwise; the image turns around its origin.
    #[serde(default)]
    pub rotation_deg: f32,
    /// 0–1.
    pub opacity: f32,
    /// A locked underlay cannot be moved or calibrated by mistake.
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
}

impl Underlay {
    /// Whether the asset id is 64 hex characters and every number is in range.
    pub fn is_valid(&self) -> bool {
        let side = |v: u32| (1..=UNDERLAY_MAX_PX).contains(&v);
        self.asset.len() == 64
            && self.asset.bytes().all(|b| b.is_ascii_hexdigit())
            && side(self.px.0)
            && side(self.px.1)
            && finite(&[self.origin.0, self.origin.1, self.rotation_deg])
            && self.m_per_px.is_finite()
            && self.m_per_px > 0.0
            && (0.0..=1.0).contains(&self.opacity)
    }
}

/// A hole in a floor slab (1.3, ADR 0067): a polygon inside one room of the floor.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct FloorVoid {
    pub id: Box<str>,
    /// Floor coordinates, at least 3 points.
    pub points: Vec<(f32, f32)>,
}

/// A simple roof over a floor's wall footprint (P7.6.1, plan decision D14).
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Roof {
    pub kind: RoofKind,
    /// How far the roof reaches past the outer wall faces, metres (0–1.5).
    pub overhang: f32,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum RoofKind {
    /// A slab of this thickness (0.05–0.5 m) on top of the walls.
    Flat { thickness: f32 },
    /// Two slopes meeting at a ridge. `ridge_deg`: the ridge direction, counter-clockwise
    /// from +X; `pitch_deg`: the slope angle (5–60°).
    Gable { ridge_deg: f32, pitch_deg: f32 },
    /// Four slopes, one per side of the footprint's bounding rectangle, meeting at a ridge
    /// along its long axis (1.3, ADR 0067).
    Hip { pitch_deg: f32 },
    /// One slope rising towards `dir_deg` (counter-clockwise from +X) at `pitch_deg`
    /// (1.3, ADR 0067).
    Shed { dir_deg: f32, pitch_deg: f32 },
}

/// Valid roof pitch, degrees.
pub const ROOF_PITCH_DEG: (f32, f32) = (5.0, 60.0);
/// Valid roof overhang, metres.
pub const ROOF_OVERHANG_M: (f32, f32) = (0.0, 1.5);
/// Valid flat roof thickness, metres.
pub const ROOF_THICKNESS_M: (f32, f32) = (0.05, 0.5);

impl Roof {
    /// Whether every number is finite and in range.
    pub fn is_valid(&self) -> bool {
        let within = |v: f32, (lo, hi): (f32, f32)| v.is_finite() && (lo..=hi).contains(&v);
        within(self.overhang, ROOF_OVERHANG_M)
            && match self.kind {
                RoofKind::Flat { thickness } => within(thickness, ROOF_THICKNESS_M),
                RoofKind::Gable {
                    ridge_deg,
                    pitch_deg,
                } => ridge_deg.is_finite() && within(pitch_deg, ROOF_PITCH_DEG),
                RoofKind::Hip { pitch_deg } => within(pitch_deg, ROOF_PITCH_DEG),
                RoofKind::Shed { dir_deg, pitch_deg } => {
                    dir_deg.is_finite() && within(pitch_deg, ROOF_PITCH_DEG)
                }
            }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Wall {
    pub id: WallId,
    pub from: NodeId,
    pub to: NodeId,
    pub thickness: f32,
    /// `None` = the floor height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
    #[serde(default)]
    pub openings: Vec<Opening>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum OpeningKind {
    Door,
    Window,
    /// A double casement window (F7): a centre mullion and two sashes of half the width,
    /// hinged at the outer edges, opening left and right to the swing side.
    DoubleWindow,
}

impl OpeningKind {
    /// A window of any kind (sill, glazing, the window tool).
    pub fn is_window(self) -> bool {
        matches!(self, Self::Window | Self::DoubleWindow)
    }
}

/// Which wall end the hinge is on, seen along `from → to`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Hinge {
    #[default]
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Swing {
    #[default]
    Inward,
    Outward,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Opening {
    pub id: OpeningId,
    pub kind: OpeningKind,
    /// Distance from the wall's `from` node to the opening's near edge.
    pub offset: f32,
    pub width: f32,
    pub sill: f32,
    pub height: f32,
    #[serde(default)]
    pub hinge: Hinge,
    #[serde(default)]
    pub swing: Swing,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<Entity>,
    /// Optional second contact sensor for the right sash of a [`OpeningKind::DoubleWindow`]
    /// (F14). When `None`, `contact` opens both sashes; when `Some`, `contact` opens the
    /// left sash and `contact_right` opens the right sash independently.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact_right: Option<Entity>,
}

impl Opening {
    /// Every contact entity bound to this opening (primary/left first, then optional right).
    pub fn contacts(&self) -> impl Iterator<Item = &Entity> {
        self.contact.iter().chain(&self.contact_right)
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Room {
    pub id: RoomId,
    pub name: String,
    /// Corner nodes in order.
    pub boundary: Vec<NodeId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub climate: Option<RoomClimate>,
    /// A `binary_sensor` that says someone is in the room (Aqara FP2 zones; P7.3.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occupancy: Option<Entity>,
    /// An outdoor area (terrace, balcony; P9.1, ADR 0051): no roof or ceiling over it,
    /// its own floor colour, counted apart from the rooms. Needs no walls.
    #[serde(default, skip_serializing_if = "is_false")]
    pub outdoor: bool,
    /// Scenes, scripts and buttons of this room, in order (1.3 room control).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scenes: Vec<Entity>,
    /// A power sensor for the whole room; `None` = the sum of its objects' power (1.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<Entity>,
    /// The vacuum's segment (map room) id for "clean this room" (1.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vacuum_segment: Option<Box<str>>,
}

/// The domains a room's scene list takes (1.3): what runs with one tap.
pub const SCENE_DOMAINS: [&str; 4] = ["scene", "script", "button", "input_button"];

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, Default)]
pub struct RoomClimate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<Entity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub humidity: Option<Entity>,
    /// Carbon dioxide, ppm (P4.1.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub co2: Option<Entity>,
    /// Further numeric sensors shown on the room's badge, in order (P4.1.3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<Entity>,
}

impl RoomClimate {
    /// Every bound entity: temperature, humidity, CO₂, then the values.
    pub fn entities(&self) -> impl Iterator<Item = &Entity> {
        self.temperature
            .iter()
            .chain(&self.humidity)
            .chain(&self.co2)
            .chain(&self.values)
    }

    /// No sensor is bound.
    pub fn is_empty(&self) -> bool {
        self.entities().next().is_none()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum LampKind {
    Ceiling,
    Pendant,
    FloorLamp,
    TableLamp,
    Spot,
    LedStrip,
    Generic,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum SensorKind {
    Climate,
    Contact,
    Presence,
    Generic,
    /// A weather or environment station showing several values (P4.3.1).
    Station,
}

/// What a station object shows (P4.3.1).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, Default)]
pub struct StationBinding {
    /// The HA device id, when bound through the registry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<Box<str>>,
    /// Every entity of the device (or the manual list), for profiles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entities: Vec<Entity>,
    /// The values the widget shows, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shown: Vec<Entity>,
    /// A widget profile id (`"hydronode"`); `None` = the first that matches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<Box<str>>,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ObjectKind {
    Box,
    Cylinder,
    Preset(Box<str>),
    Lamp(LampKind),
    Sensor(SensorKind),
    Server,
    /// A camera (`camera.*`) with a field of view (`Object.fov`) and a snapshot panel (1.3).
    Camera,
    /// A household appliance with a running state and remaining time (1.3).
    Appliance(ApplianceKind),
    /// A robot vacuum (`vacuum.*`), placed at its dock (1.3).
    Vacuum,
    /// A straight staircase: steps fill the object's box, rising along its local +y (1.3).
    Stairs,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ApplianceKind {
    Washer,
    Dryer,
    Dishwasher,
    Oven,
}

/// How an appliance tells that it runs and how long it still needs (1.3).
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct ApplianceBinding {
    /// A power sensor: running while above `threshold_w`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<Entity>,
    /// Watts above which the appliance runs; `None` = 5 W.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold_w: Option<f32>,
    /// A sensor with the remaining time (minutes, a duration) or the end time (timestamp).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining: Option<Entity>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum OverlayVisibility {
    #[default]
    Always,
    WhenActive,
    Never,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, Default)]
pub struct OverlayPrefs {
    #[serde(default)]
    pub visibility: OverlayVisibility,
}

/// Sensor field of view, reserved for presence (phase 7+).
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Fov {
    pub h_deg: f32,
    pub range_m: f32,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Object {
    pub id: ObjectId,
    pub kind: ObjectKind,
    /// Centre of the base in floor coordinates (z relative to the floor elevation).
    pub pos: (f32, f32, f32),
    /// Degrees, counter-clockwise around +Z.
    pub yaw: f32,
    pub size: (f32, f32, f32),
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity: Option<Entity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlay: Option<OverlayPrefs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fov: Option<Fov>,
    /// Explicit device kind id (`"switch"`, `"onoff"`, …); `None` = the first kind that
    /// matches the entity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<Box<str>>,
    /// LED strip polyline in floor coordinates; z comes from `pos.2`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<(f32, f32)>,
    /// The remote of a media player (Apple TV, P4.2.3); `None` = the sibling
    /// `remote.<object id>` if HA has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<Entity>,
    /// A station's binding (P4.3.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub station: Option<StationBinding>,
    /// The dashboard server id linked to a server object (P4.4.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<Box<str>>,
    /// A presence radar's targets as (x, y) sensor pairs in millimetres, sensor frame:
    /// +y straight ahead, +x to the right (LD2450 via ESPHome; P7.3.1).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<(Entity, Entity)>,
    /// The appearance of a lamp, sensor or server: a catalogue id of the kind's group
    /// (P8.10.4, ADR 0046). `None` = the kind's default look.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Box<str>>,
    /// A power sensor shown as a badge and counted in the room total (1.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<Entity>,
    /// A motion `binary_sensor` that tints a camera's field of view (1.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion: Option<Entity>,
    /// An appliance's running and remaining-time sensors (1.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appliance: Option<ApplianceBinding>,
    /// `false`: the room's "All on" / "All off" leave this object alone (a fridge or
    /// server plug; owner decision E3, 2026-12-13). Not written while `true`, so schema 2
    /// files stay as they are.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub room_switch: bool,
}

/// A measurement point (reserved for the WiFi map).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Measurement {
    pub id: Box<str>,
    pub pos: (f32, f32, f32),
    /// A numeric sensor measured at this point (ESPHome `wifi_signal`, a lux sensor): a
    /// heatmap source (1.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity: Option<Entity>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct View {
    pub name: String,
    pub floor: FloorId,
    pub target: (f32, f32, f32),
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    /// The home view of its floor.
    #[serde(default, skip_serializing_if = "is_false")]
    pub home: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_true(b: &bool) -> bool {
    *b
}

fn yes() -> bool {
    true
}

impl Floor {
    pub fn wall_height(&self, wall: &Wall) -> f32 {
        wall.height.unwrap_or(self.height)
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum HouseError {
    Parse(String),
    UnsupportedSchema { found: u32 },
    Invalid { id: Box<str>, reason: Box<str> },
    Io(String),
}

impl fmt::Display for HouseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(e) => write!(f, "house file cannot be parsed: {e}"),
            Self::UnsupportedSchema { found } => write!(
                f,
                "house file has schema {found}, this version of floorlight reads schema 1 to {SCHEMA_VERSION}"
            ),
            Self::Invalid { id, reason } => write!(f, "house file is invalid at `{id}`: {reason}"),
            Self::Io(e) => write!(f, "house file I/O error: {e}"),
        }
    }
}

impl std::error::Error for HouseError {}

fn invalid(id: &str, reason: impl Into<Box<str>>) -> HouseError {
    HouseError::Invalid {
        id: id.into(),
        reason: reason.into(),
    }
}

/// Reads only the schema number.
#[derive(Deserialize)]
#[serde(rename = "House")]
struct SchemaProbe {
    #[serde(default, deserialize_with = "plain_u32")]
    schema: Option<u32>,
}

/// `schema: 1` (a plain number, not `Some(1)`) into `Some(1)`.
fn plain_u32<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    u32::deserialize(d).map(Some)
}

/// The schema number of a house document, without parsing the rest.
pub fn schema_of(s: &str) -> Result<u32, HouseError> {
    let probe: SchemaProbe = ron::from_str(s).map_err(|e| HouseError::Parse(e.to_string()))?;
    probe
        .schema
        .ok_or_else(|| HouseError::Parse("missing field `schema`".into()))
}

/// Whether schema `from + 1` reads every schema-`from` document as it is: it only added
/// optional fields and enum variants. Such a step needs no rewrite (ADR 0067).
fn is_superset_step(from: u32) -> bool {
    from == 1
}

/// Upgrades a document from schema `from` to `from + 1`. Called in a loop by
/// [`from_ron_str`] until the document reaches [`SCHEMA_VERSION`].
/// 1 → 2 is the identity (ADR 0067: schema 2 is a superset of schema 1).
pub fn migrate(from: u32, value: ron::Value) -> Result<ron::Value, HouseError> {
    if is_superset_step(from) {
        return Ok(value);
    }
    Err(HouseError::UnsupportedSchema { found: from })
}

/// Parses, migrates and validates a house document.
pub fn from_ron_str(s: &str) -> Result<House, HouseError> {
    let schema = schema_of(s)?;
    if schema == 0 || schema > SCHEMA_VERSION {
        return Err(HouseError::UnsupportedSchema { found: schema });
    }
    let house: House = if (schema..SCHEMA_VERSION).all(is_superset_step) {
        // the current schema, or only superset steps between: read the text as it is
        let mut house: House = ron::from_str(s).map_err(|e| HouseError::Parse(e.to_string()))?;
        house.schema = SCHEMA_VERSION;
        house
    } else {
        let mut value: ron::Value =
            ron::from_str(s).map_err(|e| HouseError::Parse(e.to_string()))?;
        for from in schema..SCHEMA_VERSION {
            value = migrate(from, value)?;
        }
        let mut house: House = value
            .into_rust()
            .map_err(|e| HouseError::Parse(e.to_string()))?;
        house.schema = SCHEMA_VERSION;
        house
    };
    validate(&house)?;
    Ok(house)
}

/// Serialises a house with stable formatting: same house, same bytes.
pub fn to_ron_string(h: &House) -> String {
    let cfg = ron::ser::PrettyConfig::new().struct_names(true);
    let mut s = ron::ser::to_string_pretty(h, cfg).expect("a House always serialises");
    s.push('\n');
    s
}

fn finite(v: &[f32]) -> bool {
    v.iter().all(|x| x.is_finite())
}

/// Checks references, ids and numbers. Geometry checks (opening ranges) happen in mesh
/// generation.
pub fn validate(h: &House) -> Result<(), HouseError> {
    if !finite(&[h.north_deg]) {
        return Err(invalid(&h.name, "north_deg is not a finite number"));
    }
    let mut floor_ids = HashSet::new();
    // object ids are unique in the whole house: the viewer binds objects by id
    let mut object_ids = HashSet::new();
    for f in &h.floors {
        if !floor_ids.insert(&f.id) {
            return Err(invalid(f.id.as_str(), "duplicate floor id"));
        }
        if !finite(&[f.elevation, f.height]) || f.height <= 0.0 {
            return Err(invalid(
                f.id.as_str(),
                "floor height must be a positive number",
            ));
        }
        if f.roof.is_some_and(|r| !r.is_valid()) {
            return Err(invalid(
                f.id.as_str(),
                "roof pitch must be 5–60°, overhang 0–1.5 m, thickness 0.05–0.5 m",
            ));
        }
        for (id, &(x, y)) in &f.nodes {
            if !finite(&[x, y]) {
                return Err(invalid(id.as_str(), "node coordinates must be finite"));
            }
        }
        let mut wall_ids = HashSet::new();
        let mut opening_ids = HashSet::new();
        for w in &f.walls {
            if !wall_ids.insert(&w.id) {
                return Err(invalid(w.id.as_str(), "duplicate wall id"));
            }
            let (Some(a), Some(b)) = (f.nodes.get(&w.from), f.nodes.get(&w.to)) else {
                return Err(invalid(
                    w.id.as_str(),
                    "wall references a node that does not exist",
                ));
            };
            if w.from == w.to || (a.0 - b.0).hypot(a.1 - b.1) < 1e-4 {
                return Err(invalid(w.id.as_str(), "wall has zero length (from == to)"));
            }
            if !finite(&[w.thickness]) || w.thickness <= 0.0 {
                return Err(invalid(w.id.as_str(), "wall thickness must be positive"));
            }
            if let Some(height) = w.height
                && (!height.is_finite() || height <= 0.0)
            {
                return Err(invalid(w.id.as_str(), "wall height must be positive"));
            }
            for o in &w.openings {
                if !opening_ids.insert(&o.id) {
                    return Err(invalid(o.id.as_str(), "duplicate opening id"));
                }
                if !finite(&[o.offset, o.width, o.sill, o.height])
                    || o.offset < 0.0
                    || o.width <= 0.0
                    || o.sill < 0.0
                    || o.height <= 0.0
                {
                    return Err(invalid(
                        o.id.as_str(),
                        "opening dimensions must be positive",
                    ));
                }
            }
        }
        let mut room_ids = HashSet::new();
        for r in &f.rooms {
            if !room_ids.insert(&r.id) {
                return Err(invalid(r.id.as_str(), "duplicate room id"));
            }
            if r.boundary.len() < 3 {
                return Err(invalid(
                    r.id.as_str(),
                    "room boundary needs at least 3 nodes",
                ));
            }
            if r.boundary.iter().any(|n| !f.nodes.contains_key(n)) {
                return Err(invalid(
                    r.id.as_str(),
                    "room boundary references a node that does not exist",
                ));
            }
            if r.scenes
                .iter()
                .any(|s| !SCENE_DOMAINS.contains(&s.to_ref().domain()))
            {
                return Err(invalid(
                    r.id.as_str(),
                    "room scenes take scenes, scripts and buttons only",
                ));
            }
        }
        if let Some(u) = &f.underlay
            && !u.is_valid()
        {
            return Err(invalid(
                f.id.as_str(),
                "underlay needs an asset id, a size of 1–2048 px, a positive scale and an opacity of 0–1",
            ));
        }
        let mut void_ids = HashSet::new();
        for v in &f.voids {
            if !void_ids.insert(&v.id) {
                return Err(invalid(&v.id, "duplicate void id"));
            }
            if v.points.len() < 3 || v.points.iter().any(|&(x, y)| !finite(&[x, y])) {
                return Err(invalid(
                    &v.id,
                    "a floor void needs at least 3 finite points",
                ));
            }
        }
        for o in &f.objects {
            if !object_ids.insert(&o.id) {
                return Err(invalid(o.id.as_str(), "duplicate object id"));
            }
            let (px, py, pz) = o.pos;
            let (sx, sy, sz) = o.size;
            if !finite(&[px, py, pz, o.yaw, sx, sy, sz]) || sx <= 0.0 || sy <= 0.0 || sz <= 0.0 {
                return Err(invalid(
                    o.id.as_str(),
                    "object position and size must be finite, size positive",
                ));
            }
            if let Some(t) = o.appliance.as_ref().and_then(|a| a.threshold_w)
                && (!t.is_finite() || t < 0.0)
            {
                return Err(invalid(
                    o.id.as_str(),
                    "appliance threshold must be 0 W or more",
                ));
            }
        }
    }
    for (_, room) in &h.area_map {
        if !h
            .floors
            .iter()
            .flat_map(|f| &f.rooms)
            .any(|r| r.id == *room)
        {
            return Err(invalid(
                room.as_str(),
                "area map names a room that does not exist",
            ));
        }
    }
    for p in &h.people {
        if !matches!(p.entity.to_ref().domain(), "person" | "device_tracker") {
            return Err(invalid(
                &p.entity.0,
                "a person is a person or device_tracker entity",
            ));
        }
    }
    let mut homes = HashSet::new();
    for v in &h.views {
        if v.home && !homes.insert(&v.floor) {
            return Err(invalid(&v.name, "a floor has more than one home view"));
        }
        if !floor_ids.contains(&v.floor) {
            return Err(invalid(
                &v.name,
                "view references a floor that does not exist",
            ));
        }
    }
    Ok(())
}
