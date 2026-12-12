//! Hub/client wire messages (serde + postcard) and the protocol version.

pub mod dash;
pub mod entity;
pub mod msg;
pub mod profile;
pub mod theme;

pub use entity::{
    ATTR_MAX_DEPTH, AttrValue, Attributes, EntityDiff, EntityId, EntityRef, EntityState, HaEvent,
    SourceId, attr, attr_map,
};
pub use msg::{
    ASSET_MAX_PX, ASSET_MAX_UPLOAD, Alert, AlertRule, AlertSeverity, AlertThresholds, BackupEntry,
    BackupKind, BundleDiff, CAMERA_MAX_PX, ClientMsg, Command, CommandId, CommandOutcome,
    ConnectionState, DecodeError, DeviceId, DeviceInfo, EntityInfo, HaLoginState, HubSettings,
    ListSource, MAX_UPLOAD_BYTES, Notice, OptimisticPatch, PROTOCOL_VERSION, PairRequest,
    PairResponse, Role, SaveOutcome, Secret, SeriesHistory, ServerMsg, SunState, TtsVoice,
    artwork_key, decode, encode,
};
pub use profile::{
    DeviceActionKind, DeviceDoKind, DeviceKey, DeviceKind, FieldKey, Profile, ProfileEntry,
    ProfileView, Source, Values, strip_builtin,
};
