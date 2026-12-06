//! What a mock Home Assistant contains and how it misbehaves.

use serde_json::{Map, Value};

/// A scripted Home Assistant.
#[derive(Debug, Clone)]
pub struct Scenario {
    /// The only accepted access token.
    pub token: String,
    pub ha_version: String,
    pub entities: Vec<MockEntity>,
    pub faults: Faults,
    pub noise: Option<NoiseTraffic>,
    /// The recorder's answer to `history/history_during_period`: per entity, points of
    /// (Unix seconds, state) (P4.4.2).
    pub history: Vec<(String, Vec<(f64, String)>)>,
    /// Users for `/auth/login_flow` (P6.2.1).
    pub users: Vec<MockUser>,
    /// Lifetime of access tokens the login flow issues (seconds).
    pub access_ttl_s: u64,
    /// `config/auth/list` (P8.13.2): `(user id, admin)`. Empty: the request is refused
    /// (like a token that may not read the user list).
    pub auth_list: Vec<(String, bool)>,
    /// `tts/engine/list` (1.2.1): `(engine entity, languages)`. A `media_player.play_media`
    /// with a `media-source://tts/<engine>` id whose `language` the engine does not list
    /// fails like Home Assistant ("Language de is not supported").
    pub tts_engines: Vec<(String, Vec<String>)>,
}

/// A Home Assistant user for the login flow (P6.2.1).
#[derive(Debug, Clone)]
pub struct MockUser {
    pub username: String,
    pub password: String,
    /// A TOTP-like code the MFA step asks for.
    pub mfa_code: Option<String>,
}

impl Default for Scenario {
    fn default() -> Self {
        Self {
            token: "mock-token".into(),
            ha_version: "2026.11.0".into(),
            entities: Vec::new(),
            faults: Faults::default(),
            noise: None,
            history: Vec::new(),
            users: Vec::new(),
            access_ttl_s: 1800,
            auth_list: Vec::new(),
            tts_engines: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct MockEntity {
    pub entity_id: String,
    pub state: String,
    pub attributes: Map<String, Value>,
}

impl MockEntity {
    pub fn new(entity_id: &str, state: &str) -> Self {
        Self {
            entity_id: entity_id.into(),
            state: state.into(),
            attributes: Map::new(),
        }
    }

    pub fn with_attr(mut self, key: &str, value: Value) -> Self {
        self.attributes.insert(key.into(), value);
        self
    }
}

/// Fault injection.
#[derive(Debug, Clone, Default)]
pub struct Faults {
    /// Reject every token.
    pub bad_auth: bool,
    /// Drop the TCP connection after sending this many frames.
    pub drop_after_frames: Option<u32>,
    /// Delay every `call_service` (its state change and its result) by this much.
    pub delay_ms: u64,
    /// Domains whose services fail with `home_assistant_error`.
    pub reject_services: Vec<String>,
    /// The entity and device registry answer `unauthorized` (a non-admin token).
    pub deny_registry: bool,
    /// The recorder history fails (P4.4.2).
    pub history_error: bool,
    /// The recorder history answers this late.
    pub history_delay_ms: u64,
}

/// Background state changes on entities floorlight does not bind to.
#[derive(Debug, Clone)]
pub struct NoiseTraffic {
    pub changes_per_sec: u32,
    /// e.g. `sensor.noise_`; entities `<prefix>0 … <prefix>{count-1}` are created.
    pub entity_prefix: String,
    pub entity_count: u32,
    /// One more entity whose numeric state walks up and down at this rate (changes per
    /// second): a visible sensor among the noise (P4.1.2 `idle-live`).
    pub live: Option<(String, u32)>,
}
