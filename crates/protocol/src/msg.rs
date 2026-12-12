//! Versioned hub/client messages and their postcard codec.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::entity::{Attributes, EntityDiff, EntityRef, EntityState};
use crate::profile::{
    DeviceActionKind, DeviceDoKind, DeviceKey, FieldKey, Profile, ProfileEntry, ProfileView,
};

/// Bumped on every incompatible change to [`ServerMsg`] or [`ClientMsg`].
pub const PROTOCOL_VERSION: u16 = 6;

/// The largest file a client uploads in one message (`ClientMsg::ImportBundle`): the
/// hub's 16 MiB message limit minus room for the frame itself (phase 6 review I1).
pub const MAX_UPLOAD_BYTES: usize = (16 << 20) - (64 << 10);

/// Client-chosen id that ties a [`ClientMsg::Command`] to its [`ServerMsg::CommandResult`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct CommandId(pub u32);

/// A request to change something in the home.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Command {
    CallService {
        domain: Box<str>,
        service: Box<str>,
        target: EntityRef,
        data: Attributes,
        /// What the client shows until the server confirms or rejects the command.
        optimistic: Option<OptimisticPatch>,
    },
}

impl Command {
    pub fn target(&self) -> &EntityRef {
        match self {
            Self::CallService { target, .. } => target,
        }
    }
}

/// The state a client assumes while a command is pending.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct OptimisticPatch {
    pub state: Option<Arc<str>>,
    pub set_attrs: Attributes,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum CommandOutcome {
    Ok,
    Err { code: Box<str>, message: Box<str> },
}

/// Connection state of the upstream (HA for the core, the hub for a remote client).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ConnectionState {
    Connecting,
    Connected,
    Reconnecting {
        attempt: u32,
        retry_in_ms: u32,
    },
    AuthFailed,
    Disconnected,
    /// A client role only: the hub presents another certificate than the one pinned at
    /// pairing (re-generated, or the user's renewed). Final: pair again (ADR 0037).
    CertificateChanged,
}

/// What a session may do on the hub. Ordered: `Viewer < Controller < Admin`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Role {
    /// Sees the house and its state; sends no commands.
    Viewer,
    /// Plus commands (switching lights, opening covers…).
    Controller,
    /// Plus house edits, settings, devices and credentials.
    Admin,
}

/// What became of a `SaveHouse`.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum SaveOutcome {
    /// Stored as revision `rev`.
    Saved { rev: u64 },
    /// Someone else saved first; the house is now at `current`.
    Conflict { current: u64 },
    /// The document is not a valid house.
    Invalid { message: Box<str> },
    /// The core host could not write it (disk, permissions).
    Failed { message: Box<str> },
}

/// A secret on the wire (the HA token in `SetHaCredentials`). Its `Debug` never prints it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(pub Box<str>);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

/// Hub-wide settings as admins see and edit them: `hub.toml` without the paths that never
/// leave the hub, and never the HA token (only whether one is stored).
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct HubSettings {
    pub ha_url: Option<Box<str>>,
    /// The theme mode: `"auto"` (default), `"dark"` or `"light"` (P5.3.1).
    pub theme: Option<Box<str>>,
    /// The dark and the light theme by name (`None`: Obsidian / Papier).
    #[serde(default)]
    pub theme_dark: Option<Box<str>>,
    #[serde(default)]
    pub theme_light: Option<Box<str>>,
    /// Takes effect after a restart.
    pub port: u16,
    /// Serve the web client.
    pub web: bool,
    /// Read-only: a Home Assistant token is stored on the core host.
    pub has_token: bool,
    /// Read-only: this connection may send `SetHaCredentials` (TLS, or the hub machine
    /// itself). Plain HTTP from elsewhere may not; the UI shows a hint (ADR 0009).
    pub credentials_allowed: bool,
    /// Read-only: the file stem of the house the hub serves, if it lies in the houses
    /// folder (P7.6.3). `SetHubSettings` ignores it; `ClientMsg::SelectHouse` switches.
    #[serde(default)]
    pub house: Option<Box<str>>,
    /// Read-only: the file stems of every house in the houses folder, sorted.
    #[serde(default)]
    pub houses: Vec<Box<str>>,
    /// The alert thresholds (`hub.toml` `[alerts]`, P8.5.1/P8.6.3, ADR 0043).
    #[serde(default)]
    pub alerts: AlertThresholds,
    /// The quick access default list (`hub.toml` `[quick]`, P8.11.2, ADR 0047).
    #[serde(default)]
    pub quick: Vec<EntityRef>,
    /// The hub runs as the Home Assistant add-on and reaches HA through the Supervisor:
    /// no URL, token or sign-in to show (P8.G.3). Read-only for clients.
    #[serde(default)]
    pub addon: bool,
    /// The TTS engine announcements speak with (`tts.*` entity, P10.5.3); `None`: the
    /// first one Home Assistant has.
    #[serde(default)]
    pub tts_engine: Option<Box<str>>,
    /// The language the announcements are spoken in, a code of the engine's list
    /// (`de-DE`, 1.2.1); `None`: each device's language, matched to the engine.
    #[serde(default)]
    pub tts_language: Option<Box<str>>,
    /// Read-only: Home Assistant's TTS engines and the languages each speaks (1.2.1);
    /// empty until HA answered. `SetHubSettings` ignores it.
    #[serde(default)]
    pub tts_voices: Vec<TtsVoice>,
}

/// A TTS engine and the language codes it speaks, as Home Assistant lists them (1.2.1).
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct TtsVoice {
    /// The `tts.*` entity.
    pub engine: Box<str>,
    /// BCP 47 codes as HA writes them (`de-DE`, `de`, `en-us`).
    pub languages: Vec<Box<str>>,
}

/// When the core's alert rules fire (ADR 0043), editable by admins in Settings → Hub.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertThresholds {
    /// Minutes a door, window or garage may stay open.
    pub open_min: u32,
    /// Minutes a bound entity may stay unavailable.
    pub unavailable_min: u32,
    /// Battery percentage below which a battery alerts.
    pub battery_pct: u32,
}

impl Default for AlertThresholds {
    fn default() -> Self {
        Self {
            open_min: 10,
            unavailable_min: 2,
            battery_pct: 15,
        }
    }
}

impl AlertThresholds {
    /// Within the ranges Settings offers (1–1440 min, 1–100 %).
    pub fn is_valid(&self) -> bool {
        (1..=1440).contains(&self.open_min)
            && (1..=1440).contains(&self.unavailable_min)
            && (1..=100).contains(&self.battery_pct)
    }
}

/// A paired device on the hub.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DeviceId(pub u32);

/// The HA login flow's state for the settings (P6.2.1).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum HaLoginState {
    /// HA asks for a code from this MFA module.
    NeedMfa {
        module: Box<str>,
    },
    Done,
    /// `invalid-auth`, `invalid-code`, `network`, `busy`, `insecure-transport`, `expired`, …
    Failed {
        code: Box<str>,
    },
}

/// How a house backup came to be (P6.1.3).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum BackupKind {
    Rolling,
    Daily,
    Migration,
}

/// One backup of the house (P6.1.3).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct BackupEntry {
    pub name: Box<str>,
    /// Unix milliseconds.
    pub unix_ms: u64,
    pub kind: BackupKind,
    pub bytes: u64,
}

/// A message for the user as a Fluent key with its arguments (phase 6 review I5): the
/// client translates it. Paths and other server details stay in the server's log.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Notice {
    pub key: Box<str>,
    pub args: Vec<(Box<str>, Box<str>)>,
}

impl Notice {
    pub fn new(key: &str) -> Self {
        Self {
            key: key.into(),
            args: Vec::new(),
        }
    }

    /// Adds the argument `name` (`{ $name }` in the Fluent message).
    pub fn arg(mut self, name: &str, value: impl std::fmt::Display) -> Self {
        self.args.push((name.into(), value.to_string().into()));
        self
    }
}

/// What importing a bundle would change (P6.1.2), shown before it is applied.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct BundleDiff {
    /// House files the bundle adds (always as new files).
    pub houses_new: Vec<Box<str>>,
    pub themes_new: Vec<Box<str>>,
    /// Themes that exist already and are kept.
    pub themes_kept: Vec<Box<str>>,
    /// Changed settings, one per key: `"theme: auto → dark"`.
    pub config_changes: Vec<Box<str>>,
    pub has_credentials: bool,
    /// The app version that wrote the bundle.
    pub app_version: Box<str>,
}

/// A paired device as admins see it. Never carries its token.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub id: DeviceId,
    pub name: Box<str>,
    pub role: Role,
    /// Unix milliseconds.
    pub paired_ms: u64,
    /// Unix milliseconds of the last authenticated connection.
    pub last_seen_ms: u64,
}

/// `POST /pair` body (postcard) from a native client.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PairRequest {
    /// The 6-digit pairing code.
    pub code: Box<str>,
    /// A name for the device list ("Kitchen panel").
    pub name: Box<str>,
    /// `HMAC-SHA256(key = code, msg = the certificate fingerprint the client saw)`;
    /// native clients only (ADR 0037).
    pub fp_proof: Option<[u8; 32]>,
}

/// `POST /pair` answer (postcard).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PairResponse {
    /// The device token (64 hex characters); the hub keeps only its SHA-256.
    pub token: Box<str>,
    pub role: Role,
    pub device: DeviceId,
}

/// Core/hub → client.
///
/// The layout of `Hello` is frozen (variant 0, fields unchanged) so that a version
/// mismatch stays decodable by every peer. New information goes into new variants.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum ServerMsg {
    Hello {
        version: u16,
        error: Option<Box<str>>,
    },
    /// Replaces the client's whole entity set (initial sync and every resync).
    Snapshot {
        entities: Vec<(EntityRef, EntityState)>,
    },
    EntityDelta(Vec<EntityDiff>),
    CommandResult {
        id: CommandId,
        outcome: CommandOutcome,
    },
    ConnectionState(ConnectionState),
    HouseRevision {
        rev: u64,
    },
    /// The answer to `ClientMsg::ListEntities`.
    EntityList {
        req: u32,
        source: ListSource,
        entities: Vec<EntityInfo>,
    },
    /// Sent after a successful `Hello` and before the first `Snapshot`.
    Welcome {
        role: Role,
        house_rev: u64,
        /// The connecting client's own paired device info on remote hub sessions (P8.3.3).
        device: Option<DeviceInfo>,
    },
    /// The current house document (RON), after `Welcome`, on `GetHouse` and on every new
    /// revision saved by another session.
    House {
        rev: u64,
        doc: Box<str>,
    },
    /// The answer to this session's `SaveHouse`.
    SaveResult {
        base_revision: u64,
        outcome: SaveOutcome,
    },
    /// The answer to `GetHubSettings` and `SetHubSettings` (admin).
    HubSettings(HubSettings),
    /// The answer to `SetHaCredentials`. `error` is a short code
    /// (`insecure-transport`, `invalid-url`, `write-failed`).
    CredentialsResult {
        ok: bool,
        error: Option<Box<str>>,
    },
    /// The answer to `ClientMsg::ListDevices` and `RevokeDevice` (admin).
    Devices(Vec<DeviceInfo>),
    /// A new pairing code (admin, `ClientMsg::IssueCode`).
    PairCode {
        code: Box<str>,
        role: Role,
        /// Unix milliseconds.
        expires_ms: u64,
        /// The hub certificate's SHA-256, shown next to the code (ADR 0037).
        fingerprint: Option<[u8; 32]>,
    },
    /// The hub is alive: sent to every remote session every 10 s. Browsers cannot see
    /// WebSocket pings, so they rely on this to notice a dead hub (review I6).
    Heartbeat,
    /// The answer to `ClientMsg::GetHistory` (P4.4.2), to the asking session only.
    History(Vec<SeriesHistory>),
    /// A forwarded Home Assistant event (P4.3.2), broadcast to every session.
    HaEvent(crate::HaEvent),
    /// The answer to `ClientMsg::GetArtwork` (P4.2.1): the entity's `entity_picture`,
    /// fitted into `size` (256 × 256), RGBA8 row by row. Empty `rgba`: not available.
    /// `key` is [`artwork_key`] of the picture URL the image belongs to.
    Artwork {
        entity: EntityRef,
        key: u64,
        size: (u16, u16),
        rgba: Vec<u8>,
    },
    /// The server dashboards (P4.4.3): after `House` on hello and to every session when an
    /// admin changes them.
    Dashboards(crate::dash::Dashboards),
    /// The live sun (P5.2.1), computed on the core host from HA's location. `None`: no
    /// location known. Broadcast when it moved ≥ 1° or day/night flipped; sent on hello
    /// after `House`/`Dashboards` and before `Snapshot`.
    Sun(Option<SunState>),
    /// The themes (P5.3.1): after `Dashboards` on hello and to every session when an admin
    /// changes them.
    Theme(Box<crate::theme::ThemeSpec>),
    /// The session's role may not send this request (phase 6 plan, Task 5.F.5): the
    /// request's stable name (`"list-entities"`, …), so the client can say why nothing
    /// arrives. Commands keep their `CommandResult` with code `forbidden`.
    Refused {
        what: Box<str>,
    },
    /// The hub's app version (P6.1.1), after `Welcome`: a client shows a mismatch.
    HubInfo {
        version: Box<str>,
    },
    /// The client role's own link to the hub (P6.1.1, decision D4); the native client
    /// sends it to its UI next to the `ConnectionState` it already sends, so settings can
    /// tell "hub unreachable" from "HA down".
    HubLink(ConnectionState),
    /// The answer to `ClientMsg::ImportTheme` (P6.1.1), to the asking session.
    ThemeImported {
        ok: bool,
        error: Option<Notice>,
    },
    /// An exported `.floorlight` bundle (P6.1.2), to the asking session.
    Bundle {
        name: Box<str>,
        bytes: Vec<u8>,
    },
    /// What importing the sent bundle would change (P6.1.2).
    BundlePreview(BundleDiff),
    /// The bundle was applied (or refused): one note per step, or the error.
    BundleApplied {
        ok: bool,
        notes: Vec<Notice>,
    },
    /// The house's backups, newest first (P6.1.3), to the asking session.
    Backups(Vec<BackupEntry>),
    /// Where an HA login (`ClientMsg::HaLogin`) stands (P6.2.1); `Failed` is also sent to
    /// every session when a refresh token was revoked (code `expired`).
    HaLoginState(HaLoginState),
    /// A backup restore (`ClientMsg::RestoreBackup`) was refused (phase 6 review I5), to
    /// the asking session.
    RestoreFailed(Notice),
    /// A house switch (`ClientMsg::SelectHouse`) was refused (P7.6.3), to the asking
    /// session; the served house is unchanged.
    HouseRefused(Notice),
    /// Home Assistant version and entity count from the core host (P8.3.3).
    HaInfo {
        version: Box<str>,
        entity_count: u32,
    },
    /// The current alerts (P8.5.1, ADR 0043), the whole list, sent only when it changed
    /// (and in the greeting while it is not empty). Most severe first.
    Alerts(Vec<Alert>),
    /// The hub's quick access list (P8.11.2, ADR 0047), to every role: after the welcome
    /// while it is not empty, and whenever an admin changes it.
    QuickList(Vec<EntityRef>),
    /// The answer to [`ClientMsg::GetDeviceControls`] (P8.G.5): the sound and setup
    /// entities of `of`'s HA device, sorted by name; empty when there are none or the
    /// registry is not available.
    DeviceControls {
        of: EntityRef,
        controls: Vec<EntityRef>,
    },
    /// A device's profile (phase 10, ADR 0054/0055): the session's own after `Welcome`
    /// and after every write to it, and the one an admin asked for with `GetProfile`.
    Profile {
        key: Option<DeviceKey>,
        /// `true` for the receiving session's own device (`key` is `None` for an HA panel
        /// session that has not identified).
        mine: bool,
        view: ProfileView,
    },
    /// The answer to `ClientMsg::ListProfiles` (admin): every known device.
    Profiles(Vec<ProfileEntry>),
    /// An admin asked this device to act (Settings → Devices).
    DeviceDo(DeviceDoKind),
    /// A `SetProfile` was based on an old revision: the hub's version won and was sent
    /// right before this message.
    ProfileConflict,
    /// The answer to [`ClientMsg::TestAnnounce`] once Home Assistant answered (1.2.1):
    /// `None` when HA played it, else HA's message.
    TestAnnounceResult {
        error: Option<Box<str>>,
    },
    /// The answer to [`ClientMsg::GetCameraSnapshot`] (protocol 6, ADR 0068): the camera's
    /// current picture fetched on the core host (`/api/camera_proxy`), fitted into
    /// [`CAMERA_MAX_PX`], RGB8 row by row. Empty `rgb` and size `(0, 0)`: not available.
    /// `taken_ms` is the core host's Unix time of the fetch.
    CameraSnapshot {
        entity: EntityRef,
        size: (u16, u16),
        rgb: Vec<u8>,
        taken_ms: u64,
    },
    /// The answer to [`ClientMsg::PutAsset`] (protocol 6): the stored image's id (SHA-256
    /// hex of its stored bytes) and size, or why it was refused.
    AssetStored {
        req: u32,
        result: Result<(Box<str>, (u32, u32)), Notice>,
    },
    /// The answer to [`ClientMsg::GetAsset`] (protocol 6): a stored image as 8-bit grey
    /// (luma), row by row; empty `luma` and size `(0, 0)` when the hub has no such asset.
    Asset {
        id: Box<str>,
        px: (u32, u32),
        luma: Vec<u8>,
    },
}

/// A camera snapshot's longest side, pixels (protocol 6).
pub const CAMERA_MAX_PX: u16 = 1024;

/// An uploaded asset (a floor-plan image, PNG or JPEG) may be this large (protocol 6).
pub const ASSET_MAX_UPLOAD: usize = 8 << 20;
/// A stored asset's longest side, pixels (the content texture limit, ADR 0035).
pub const ASSET_MAX_PX: u32 = 2048;

/// The domains a quick access chip may show (ADR 0047): toggles, runs and modes.
pub const QUICK_DOMAINS: [&str; 9] = [
    "switch",
    "light",
    "input_boolean",
    "fan",
    "scene",
    "script",
    "button",
    "select",
    "input_select",
];

/// At most this many quick access entries.
pub const QUICK_MAX: usize = 10;

/// Checks a quick access list: allowed domains only, at most [`QUICK_MAX`] entries.
pub fn check_quick(list: &[EntityRef]) -> Result<(), &'static str> {
    if list.len() > QUICK_MAX {
        return Err("quick access takes at most 10 entries");
    }
    if list.iter().any(|e| !QUICK_DOMAINS.contains(&e.domain())) {
        return Err("quick access takes toggles, scenes, scripts, buttons and selects only");
    }
    Ok(())
}

/// How serious an alert is (ADR 0043).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AlertSeverity {
    Notice,
    Warning,
    Critical,
}

/// Which rule raised an alert (ADR 0043).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AlertRule {
    /// A door, window or garage has been open longer than the threshold.
    Open,
    /// A dashboard tile crossed its warn or crit value.
    Threshold,
    /// A bound entity has been unavailable longer than the threshold.
    Unavailable,
    /// A bound battery is below the threshold.
    Battery,
}

/// One alert computed by the core host (P8.5.1, ADR 0043).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Alert {
    /// Stable while the condition lasts; a new episode (re-opened door, higher severity)
    /// gets a new key, so a hidden alert comes back.
    pub key: Box<str>,
    pub severity: AlertSeverity,
    pub rule: AlertRule,
    pub entity: EntityRef,
    /// The house object the entity belongs to, if any (a click flies there).
    pub object: Option<Box<str>>,
    /// The dashboard server of a threshold alert (a click opens its page).
    pub server: Option<Box<str>>,
    /// When the condition began, Unix milliseconds.
    pub since_ms: u64,
    /// The value behind a threshold or battery alert.
    pub value: Option<f32>,
}

/// Where the sun stands (P5.2.1): azimuth clockwise from geographic north, elevation above
/// the horizon (refraction corrected), and whether it is day (elevation ≥ −0.833°).
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct SunState {
    pub azimuth_deg: f32,
    pub elevation_deg: f32,
    pub day: bool,
}

/// Where an entity list came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ListSource {
    /// The HA entity and device registry (needs an admin token).
    Registry,
    /// The state list (fallback when the registry is not allowed).
    States,
}

/// An entity for the assignment picker.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct EntityInfo {
    pub id: EntityRef,
    /// Friendly name (or the entity id).
    pub name: Box<str>,
    /// The device name, if known.
    pub device: Option<Box<str>>,
    /// The HA device id (registry only; `None` on the state-list fallback). A station
    /// widget binds every entity of one device (P4.3.1).
    pub device_id: Option<Box<str>>,
    /// The integration (`sonos`, `alexa_devices`, …; registry only). The picker shows
    /// it, so a voice-assistant twin is not taken for the player (P8.G.4).
    #[serde(default)]
    pub platform: Option<Box<str>>,
    /// HA's `entity_category` (`config`, `diagnostic`; registry only, P8.G.5).
    #[serde(default)]
    pub category: Option<Box<str>>,
    /// Hidden in HA (`hidden_by`; registry only, P8.G.5).
    #[serde(default)]
    pub hidden: bool,
    /// HA area name (from the entity's own `area_id` or its device's; registry only, F12).
    #[serde(default)]
    pub area: Option<Box<str>>,
}

/// Client → core/hub. `Hello` is frozen like [`ServerMsg::Hello`].
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum ClientMsg {
    Hello {
        version: u16,
    },
    Command {
        id: CommandId,
        cmd: Command,
    },
    SaveHouse {
        base_revision: u64,
        doc: Box<str>,
    },
    /// Asks for every entity (registry first, state list as the fallback).
    ListEntities {
        req: u32,
    },
    /// Any role: the current house document.
    GetHouse,
    /// Admin: the hub-wide settings.
    GetHubSettings,
    /// Admin: changes the hub-wide settings (`has_token` is ignored).
    SetHubSettings(HubSettings),
    /// Admin: the HA URL and long-lived token, written to `credentials.toml` on the core
    /// host; the HA connection restarts. Refused over plain HTTP from other machines.
    SetHaCredentials {
        url: Box<str>,
        token: Secret,
    },
    /// Admin: the paired devices.
    ListDevices,
    /// Admin: revokes a device; its open sessions are closed at once.
    RevokeDevice {
        id: DeviceId,
    },
    /// Admin: a new pairing code for a device with `role`.
    IssueCode {
        role: Role,
    },
    /// Any role: the 24 h history of these entities (P4.4.2); the core host answers with
    /// what it has (unknown entities are left out).
    GetHistory {
        entities: Vec<EntityRef>,
    },
    /// Any role: the artwork of a media player (P4.2.1). The core host fetches it from
    /// HA; the client never sees the HA URL or token.
    GetArtwork {
        entity: EntityRef,
    },
    /// Admin: replaces the server dashboards (P4.4.3); written to `hub.toml` on the core
    /// host, then broadcast as `ServerMsg::Dashboards`.
    SetDashboards(crate::dash::Dashboards),
    /// A user theme file to add (P6.1.1, admin): its file name and TOML text; the core
    /// host validates it, writes `<config>/themes/<slug>.toml` and reloads the themes.
    ImportTheme {
        file_name: Box<str>,
        text: Box<str>,
    },
    /// Export a bundle (P6.1.2, admin). Credentials only if asked for and the session's
    /// transport may carry them.
    ExportBundle {
        with_secrets: bool,
    },
    /// A bundle to preview (`apply: false`) or apply (P6.1.2, admin), at most
    /// [`MAX_UPLOAD_BYTES`]; clients refuse larger files before they send.
    ImportBundle {
        bytes: Vec<u8>,
        with_secrets: bool,
        apply: bool,
    },
    /// List the house's backups (P6.1.3, admin).
    ListBackups,
    /// Restore a listed backup (P6.1.3, admin): the current house is backed up first and
    /// every session gets the restored one.
    RestoreBackup {
        name: Box<str>,
    },
    /// Sign in to HA with username and password (P6.2.1, admin, secure transport only).
    HaLogin {
        url: Box<str>,
        username: Box<str>,
        password: Secret,
    },
    /// The MFA code the login asked for.
    HaLoginMfa {
        code: Secret,
    },
    HaLoginCancel,
    /// Serve another house of the houses folder, by file stem (P7.6.3, admin). Every
    /// session gets the new house as a new revision; `hub.toml` remembers it.
    SelectHouse {
        stem: Box<str>,
    },
    /// The `config` `number`/`switch`/`select` entities of `of`'s HA device (a player's
    /// sound settings, P8.G.5). Every role may ask; changing them is a `Command`.
    GetDeviceControls {
        of: EntityRef,
    },
    /// An HA panel browser names itself right after `Hello` (phase 10, ADR 0055): its
    /// stable 128-bit id and its user agent. Other clients never send it.
    Identify {
        browser: [u8; 16],
        agent: Box<str>,
    },
    /// A device profile: `None` = this session's own device (any role); `Some` = another
    /// device (admin).
    GetProfile {
        target: Option<DeviceKey>,
    },
    /// Writes a device's own layer for `house` (per-house values are taken from
    /// `own.houses[house]`; `own.locks` is ignored). `base_rev` is the revision the edit
    /// was based on; an older one is a conflict. `None` = own device (any role).
    SetProfile {
        target: Option<DeviceKey>,
        house: Box<str>,
        own: Profile,
        base_rev: u64,
    },
    /// Admin: replaces the defaults for all devices (`locks` is ignored).
    SetDefaults(Profile),
    /// Admin: the locked fields of one device.
    SetLocks {
        target: DeviceKey,
        locks: std::collections::BTreeSet<FieldKey>,
    },
    /// Admin: every known device (`ServerMsg::Profiles`).
    ListProfiles,
    /// Admin: an action on one device.
    DeviceAction {
        target: DeviceKey,
        action: DeviceActionKind,
    },
    /// Any role: a test announcement on this device's speaker.
    TestAnnounce,
    /// A camera's current picture (protocol 6, ADR 0068), answered with
    /// [`ServerMsg::CameraSnapshot`]. Only `camera.*` entities; any role (it shows state).
    GetCameraSnapshot {
        entity: EntityRef,
    },
    /// Stores an image in the hub's asset store (protocol 6, admin): a floor-plan underlay
    /// (PNG or JPEG, ≤ [`ASSET_MAX_UPLOAD`]). The hub fits it into [`ASSET_MAX_PX`],
    /// keeps it as grey PNG and answers [`ServerMsg::AssetStored`] with `req`.
    PutAsset {
        req: u32,
        name: Box<str>,
        bytes: Vec<u8>,
    },
    /// A stored asset (any role: the house shows it), answered with [`ServerMsg::Asset`].
    GetAsset {
        id: Box<str>,
    },
}

/// One series of the 24 h history (P4.4.2): 1-minute buckets as `[min, avg, max]`, oldest
/// to newest, the last one being minute `end_minute` (Unix minutes). A NaN `avg` is empty.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct SeriesHistory {
    pub id: EntityRef,
    pub end_minute: u32,
    pub buckets: Vec<[f32; 3]>,
}

/// FNV-1a 64 of an `entity_picture` URL: both sides name an artwork by it.
pub fn artwork_key(url: &str) -> u64 {
    url.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// A message could not be decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeError(pub String);

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "protocol decode error: {}", self.0)
    }
}

impl std::error::Error for DecodeError {}

/// Encodes a message with postcard.
pub fn encode<T: Serialize>(msg: &T) -> Vec<u8> {
    postcard::to_allocvec(msg).expect("postcard serialisation into a Vec cannot fail")
}

/// Decodes a postcard message.
pub fn decode<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, DecodeError> {
    postcard::from_bytes(bytes).map_err(|e| DecodeError(e.to_string()))
}

#[cfg(test)]
mod tests {

    #[test]
    fn artwork_key_is_fnv1a() {
        // the published FNV-1a 64 test vectors
        assert_eq!(artwork_key(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(artwork_key("a"), 0xaf63_dc4c_8601_ec8c);
        assert_ne!(artwork_key("/api/x?t=1"), artwork_key("/api/x?t=2"));
    }

    #[test]
    fn artwork_messages_roundtrip() {
        let e = EntityRef::new(crate::SourceId(0), "media_player.tv");
        let m = ServerMsg::Artwork {
            entity: e.clone(),
            key: 7,
            size: (2, 1),
            rgba: vec![1; 8],
        };
        assert_eq!(decode::<ServerMsg>(&encode(&m)).unwrap(), m);
        let c = ClientMsg::GetArtwork { entity: e };
        assert_eq!(decode::<ClientMsg>(&encode(&c)).unwrap(), c);
    }
    use super::*;
    use crate::entity::{AttrValue, EntityDiff, EntityRef, EntityState, SourceId};

    fn r() -> EntityRef {
        EntityRef::new(SourceId(0), "light.demo")
    }

    fn state() -> EntityState {
        EntityState {
            state: "on".into(),
            attributes: vec![
                ("brightness".into(), AttrValue::Num(128.0)),
                (
                    "rgb_color".into(),
                    AttrValue::List(vec![AttrValue::Num(255.0), AttrValue::Num(0.0)]),
                ),
                (
                    "x".into(),
                    AttrValue::Map(vec![("k".into(), AttrValue::Bool(true))]),
                ),
                ("y".into(), AttrValue::Str("s".into())),
                ("z".into(), AttrValue::Null),
            ],
            last_changed: 1.5,
            last_updated: 2.5,
        }
    }

    fn command() -> Command {
        Command::CallService {
            domain: "light".into(),
            service: "turn_on".into(),
            target: r(),
            data: vec![("brightness".into(), AttrValue::Num(10.0))],
            optimistic: Some(OptimisticPatch {
                state: Some("on".into()),
                set_attrs: vec![],
            }),
        }
    }

    fn palette(name: &str, dark: bool) -> crate::theme::ThemePalette {
        crate::theme::ThemePalette {
            name: name.into(),
            dark,
            background: [0.1, 0.2, 0.3, 1.0],
            wall: [0.4; 4],
            floor: [0.5; 4],
            block: [0.6; 4],
            edge: [0.7; 4],
            accent: [0.8; 4],
            text: [0.9; 4],
            panel: [0.0; 4],
            warn: [1.0; 4],
            extra: vec![("lawn".into(), [0.2, 0.4, 0.1, 1.0])],
            ..Default::default()
        }
    }

    fn server_msgs() -> Vec<ServerMsg> {
        vec![
            ServerMsg::Sun(Some(SunState {
                azimuth_deg: 149.36,
                elevation_deg: 58.16,
                day: true,
            })),
            ServerMsg::Sun(None),
            ServerMsg::Theme(Box::new(crate::theme::ThemeSpec {
                palettes: vec![palette("Neon", true), palette("Sand", false)],
                default_mode: crate::theme::ThemeMode::Auto,
                default_dark: "Neon".into(),
                default_light: "Sand".into(),
            })),
            ServerMsg::Hello {
                version: PROTOCOL_VERSION,
                error: None,
            },
            ServerMsg::Hello {
                version: 9,
                error: Some("unsupported".into()),
            },
            ServerMsg::Snapshot {
                entities: vec![(r(), state())],
            },
            ServerMsg::EntityDelta(vec![
                EntityDiff::Add {
                    id: r(),
                    state: state(),
                },
                EntityDiff::Change {
                    id: r(),
                    state: Some("off".into()),
                    set_attrs: vec![],
                    remove_attrs: vec!["brightness".into()],
                    last_changed: Some(3.0),
                    last_updated: None,
                },
                EntityDiff::Remove { id: r() },
            ]),
            ServerMsg::CommandResult {
                id: CommandId(7),
                outcome: CommandOutcome::Ok,
            },
            ServerMsg::CommandResult {
                id: CommandId(8),
                outcome: CommandOutcome::Err {
                    code: "home_assistant_error".into(),
                    message: "nope".into(),
                },
            },
            ServerMsg::ConnectionState(ConnectionState::Connecting),
            ServerMsg::ConnectionState(ConnectionState::Connected),
            ServerMsg::ConnectionState(ConnectionState::Reconnecting {
                attempt: 3,
                retry_in_ms: 4000,
            }),
            ServerMsg::ConnectionState(ConnectionState::AuthFailed),
            ServerMsg::ConnectionState(ConnectionState::Disconnected),
            ServerMsg::ConnectionState(ConnectionState::CertificateChanged),
            ServerMsg::HouseRevision { rev: u64::MAX },
            ServerMsg::Welcome {
                role: Role::Controller,
                house_rev: 3,
                device: None,
            },
            ServerMsg::House {
                rev: 2,
                doc: "(schema: 1)".into(),
            },
            ServerMsg::SaveResult {
                base_revision: 1,
                outcome: SaveOutcome::Saved { rev: 2 },
            },
            ServerMsg::SaveResult {
                base_revision: 1,
                outcome: SaveOutcome::Conflict { current: 3 },
            },
            ServerMsg::SaveResult {
                base_revision: 1,
                outcome: SaveOutcome::Invalid {
                    message: "bad".into(),
                },
            },
            ServerMsg::SaveResult {
                base_revision: 1,
                outcome: SaveOutcome::Failed {
                    message: "disk".into(),
                },
            },
            ServerMsg::HubSettings(HubSettings {
                addon: false,
                tts_engine: None,
                tts_language: None,
                tts_voices: Vec::new(),
                quick: Vec::new(),
                ha_url: Some("ws://ha:8123/api/websocket".into()),
                theme: None,
                theme_dark: None,
                theme_light: Some("Paper".into()),
                port: 7420,
                web: true,
                has_token: true,
                credentials_allowed: false,
                house: Some("home".into()),
                houses: vec!["flat".into(), "home".into()],
                alerts: Default::default(),
            }),
            ServerMsg::HouseRefused(Notice::new("house-unknown").arg("name", "attic")),
            ServerMsg::CredentialsResult {
                ok: false,
                error: Some("insecure-transport".into()),
            },
            ServerMsg::Devices(vec![DeviceInfo {
                id: DeviceId(2),
                name: "Kitchen".into(),
                role: Role::Viewer,
                paired_ms: 1,
                last_seen_ms: 2,
            }]),
            ServerMsg::PairCode {
                code: "012345".into(),
                role: Role::Admin,
                expires_ms: 9,
                fingerprint: Some([1; 32]),
            },
        ]
    }

    fn client_msgs() -> Vec<ClientMsg> {
        vec![
            ClientMsg::Hello {
                version: PROTOCOL_VERSION,
            },
            ClientMsg::Command {
                id: CommandId(1),
                cmd: command(),
            },
            ClientMsg::SaveHouse {
                base_revision: 4,
                doc: "(schema: 1)".into(),
            },
            ClientMsg::GetHouse,
            ClientMsg::GetHubSettings,
            ClientMsg::SetHubSettings(HubSettings {
                addon: false,
                tts_engine: None,
                tts_language: None,
                tts_voices: Vec::new(),
                quick: Vec::new(),
                ha_url: None,
                theme: Some("dark".into()),
                theme_dark: Some("Night".into()),
                theme_light: None,
                port: 1,
                web: false,
                has_token: false,
                credentials_allowed: true,
                house: None,
                houses: vec![],
                alerts: Default::default(),
            }),
            ClientMsg::SelectHouse {
                stem: "flat".into(),
            },
            ClientMsg::SetHaCredentials {
                url: "wss://ha/api/websocket".into(),
                token: Secret("t".into()),
            },
            ClientMsg::ListDevices,
            ClientMsg::RevokeDevice { id: DeviceId(3) },
            ClientMsg::IssueCode {
                role: Role::Controller,
            },
        ]
    }

    #[test]
    fn roundtrip_all_variants() {
        for m in server_msgs() {
            let bytes = encode(&m);
            assert_eq!(decode::<ServerMsg>(&bytes).unwrap(), m);
        }
        for m in client_msgs() {
            let bytes = encode(&m);
            assert_eq!(decode::<ClientMsg>(&bytes).unwrap(), m);
        }
    }

    #[test]
    fn secrets_are_not_printed() {
        let m = ClientMsg::SetHaCredentials {
            url: "ws://ha".into(),
            token: Secret("tok-SENTINEL".into()),
        };
        assert!(!format!("{m:?}").contains("SENTINEL"));
    }

    #[test]
    fn pairing_bodies_roundtrip() {
        let req = PairRequest {
            code: "123456".into(),
            name: "Mac".into(),
            fp_proof: Some([7; 32]),
        };
        assert_eq!(decode::<PairRequest>(&encode(&req)).unwrap(), req);
        let res = PairResponse {
            token: "ab".repeat(32).into(),
            role: Role::Admin,
            device: DeviceId(1),
        };
        assert_eq!(decode::<PairResponse>(&encode(&res)).unwrap(), res);
    }

    #[test]
    fn garbage_is_a_decode_error() {
        assert!(decode::<ServerMsg>(&[0xff, 0xff, 0xff]).is_err());
        assert!(decode::<ClientMsg>(&[]).is_err());
    }

    /// D4: the version handshake must stay decodable by every past and future peer.
    #[test]
    fn hello_layout_is_frozen() {
        assert_eq!(
            encode(&ServerMsg::Hello {
                version: 1,
                error: None
            }),
            [0, 1, 0]
        );
        assert_eq!(encode(&ClientMsg::Hello { version: 1 }), [0, 1]);
    }

    #[test]
    fn roles_are_ordered() {
        assert!(Role::Viewer < Role::Controller && Role::Controller < Role::Admin);
    }

    #[test]
    /// 2 since phase 8 (owner, 2026-12-02): the redesign changed `Welcome`, `HaInfo`,
    /// the hub settings and more; a 1.0.0-rc client and hub must refuse each other.
    /// 3 since 1.1.0 (P9.2, ADR 0051): `ThemePalette` gained `outdoor_floor`, so a 1.0
    /// client would misread the themes of a 1.1 hub.
    /// 4 since 1.2.0 (phase 10, ADR 0055): device profiles and per-device themes.
    /// 5 since 1.2.1 (ADR 0055 addendum 1): the hub settings carry the announcement
    /// voice's language and the engines' languages; `TestAnnounceResult`.
    fn version_is_6() {
        assert_eq!(PROTOCOL_VERSION, 6);
    }

    /// ADR 0068: protocol 6 only appends. The 1.2 variants keep their postcard index (the
    /// first byte), so `Hello` and every older message decode as before.
    #[test]
    fn camera_snapshot_messages_roundtrip() {
        let e = EntityRef::new(crate::SourceId(0), "camera.door");
        let m = ServerMsg::CameraSnapshot {
            entity: e.clone(),
            size: (2, 1),
            rgb: vec![9; 6],
            taken_ms: 1_800_000_000_000,
        };
        assert_eq!(decode::<ServerMsg>(&encode(&m)).unwrap(), m);
        let c = ClientMsg::GetCameraSnapshot { entity: e };
        assert_eq!(decode::<ClientMsg>(&encode(&c)).unwrap(), c);
        // appended after the 1.2 messages
        assert_eq!(encode(&m)[0], 41);
        assert_eq!(encode(&c)[0], 32);
    }

    #[test]
    fn asset_messages_roundtrip() {
        let put = ClientMsg::PutAsset {
            req: 3,
            name: "plan.png".into(),
            bytes: vec![1, 2, 3],
        };
        assert_eq!(decode::<ClientMsg>(&encode(&put)).unwrap(), put);
        let get = ClientMsg::GetAsset { id: "ab".into() };
        assert_eq!(decode::<ClientMsg>(&encode(&get)).unwrap(), get);
        for m in [
            ServerMsg::AssetStored {
                req: 3,
                result: Ok(("ab".into(), (2, 1))),
            },
            ServerMsg::AssetStored {
                req: 4,
                result: Err(Notice::new("asset-too-large")),
            },
            ServerMsg::Asset {
                id: "ab".into(),
                px: (2, 1),
                luma: vec![7, 8],
            },
        ] {
            assert_eq!(decode::<ServerMsg>(&encode(&m)).unwrap(), m);
        }
    }

    #[test]
    fn protocol_6_keeps_the_1_2_variant_indices() {
        assert_eq!(encode(&ServerMsg::Heartbeat)[0], 14);
        assert_eq!(
            encode(&ServerMsg::TestAnnounceResult { error: None })[0],
            40
        );
        assert_eq!(encode(&ClientMsg::GetHouse)[0], 4);
        assert_eq!(encode(&ClientMsg::TestAnnounce)[0], 31);
    }

    /// 1.2.1: the voice language, the engines' languages and the test result round-trip.
    #[test]
    fn voice_settings_round_trip() {
        let s = HubSettings {
            tts_engine: Some("tts.home_assistant_cloud".into()),
            tts_language: Some("de-AT".into()),
            tts_voices: vec![TtsVoice {
                engine: "tts.home_assistant_cloud".into(),
                languages: vec!["de-AT".into(), "de-DE".into()],
            }],
            ..HubSettings::default()
        };
        let m = ServerMsg::HubSettings(s);
        assert_eq!(decode::<ServerMsg>(&encode(&m)).unwrap(), m);
        for m in [
            ServerMsg::TestAnnounceResult { error: None },
            ServerMsg::TestAnnounceResult {
                error: Some("Language de is not supported".into()),
            },
        ] {
            assert_eq!(decode::<ServerMsg>(&encode(&m)).unwrap(), m);
        }
    }

    /// Phase 10: every new message survives postcard.
    #[test]
    fn new_messages_round_trip() {
        use crate::profile::DeviceKind;
        let mut own = Profile::default();
        own.values.insert(FieldKey::ThemeDark, "Neon".into());
        own.locks.insert(FieldKey::ThemeMode);
        let view = ProfileView {
            own: own.clone(),
            defaults: Profile::default(),
            rev: 9,
            house: "home".into(),
        };
        let browser = DeviceKey::Browser([7; 16]);
        let client = [
            ClientMsg::Identify {
                browser: [7; 16],
                agent: "Safari iPad".into(),
            },
            ClientMsg::GetProfile { target: None },
            ClientMsg::GetProfile {
                target: Some(DeviceKey::Paired(DeviceId(3))),
            },
            ClientMsg::SetProfile {
                target: None,
                house: "home".into(),
                own: own.clone(),
                base_rev: 9,
            },
            ClientMsg::SetDefaults(own.clone()),
            ClientMsg::SetLocks {
                target: browser,
                locks: own.locks.clone(),
            },
            ClientMsg::ListProfiles,
            ClientMsg::DeviceAction {
                target: DeviceKey::Local,
                action: DeviceActionKind::CopyFrom(browser),
            },
            ClientMsg::DeviceAction {
                target: browser,
                action: DeviceActionKind::Rename("Flur".into()),
            },
            ClientMsg::TestAnnounce,
        ];
        for m in client {
            assert_eq!(decode::<ClientMsg>(&encode(&m)).unwrap(), m);
        }
        let server = [
            ServerMsg::Profile {
                key: Some(browser),
                mine: true,
                view,
            },
            ServerMsg::Profiles(vec![ProfileEntry {
                key: browser,
                name: "Safari iPad".into(),
                kind: DeviceKind::Browser,
                role: Role::Controller,
                online: true,
                last_seen_ms: 1_700_000_000_000,
                first_user: Some("Kim".into()),
            }]),
            ServerMsg::DeviceDo(DeviceDoKind::Identify),
            ServerMsg::ProfileConflict,
        ];
        for m in server {
            assert_eq!(decode::<ServerMsg>(&encode(&m)).unwrap(), m);
        }
    }

    /// P8.3.3: `HaInfo` and `Welcome` with `device` round-trip through postcard.
    #[test]
    fn postcard_roundtrip_new_messages() {
        let msgs = [
            ServerMsg::Welcome {
                role: Role::Admin,
                house_rev: 7,
                device: Some(DeviceInfo {
                    id: DeviceId(4),
                    name: "Wanddisplay Flur".into(),
                    role: Role::Admin,
                    paired_ms: 1_700_000_000_000,
                    last_seen_ms: 1_700_000_500_000,
                }),
            },
            ServerMsg::HaInfo {
                version: "2026.11.0".into(),
                entity_count: 214,
            },
            ServerMsg::Alerts(vec![Alert {
                key: "open:binary_sensor.door:1700000000000".into(),
                severity: AlertSeverity::Notice,
                rule: AlertRule::Open,
                entity: EntityRef::new(crate::SourceId(0), "binary_sensor.door"),
                object: Some("door".into()),
                server: None,
                since_ms: 1_700_000_000_000,
                value: None,
            }]),
        ];
        for msg in msgs {
            let bytes = encode(&msg);
            assert_eq!(decode::<ServerMsg>(&bytes).unwrap(), msg);
        }
    }

    fn quick_refs(ids: &[&str]) -> Vec<EntityRef> {
        ids.iter()
            .map(|i| EntityRef::new(crate::SourceId(0), i))
            .collect()
    }

    /// P8.11.2 (ADR 0047): toggles, runs and modes only.
    #[test]
    fn quick_rejects_unsupported_domain() {
        assert!(check_quick(&quick_refs(&["light.a", "scene.b", "input_select.mode"])).is_ok());
        assert!(check_quick(&quick_refs(&["sensor.t"])).is_err());
        assert!(check_quick(&quick_refs(&["media_player.tv"])).is_err());
    }

    #[test]
    fn quick_max_10() {
        let ten: Vec<String> = (0..10).map(|i| format!("switch.s{i}")).collect();
        let ten: Vec<&str> = ten.iter().map(String::as_str).collect();
        assert!(check_quick(&quick_refs(&ten)).is_ok());
        let mut eleven = ten.clone();
        eleven.push("switch.extra");
        assert!(check_quick(&quick_refs(&eleven)).is_err());
        // the list reaches the wire and back
        let msg = ServerMsg::QuickList(quick_refs(&ten));
        assert_eq!(decode::<ServerMsg>(&encode(&msg)).unwrap(), msg);
    }
}
