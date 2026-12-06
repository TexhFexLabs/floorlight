//! Sans-io Home Assistant client: feed it socket events and ticks, act on its outputs.

use floorlight_protocol::{
    Command, CommandId, CommandOutcome, ConnectionState, EntityDiff, EntityInfo, EntityRef,
    SourceId,
};

use crate::backoff::Backoff;
use crate::compressed::decode_compressed;
use crate::wire::{self, HaCoreConfig, Incoming, parse_incoming};

/// A keepalive ping goes out this often while connected.
pub const PING_INTERVAL_MS: u64 = 30_000;
/// Unanswered pings after which the socket is considered dead.
const MAX_MISSED_PONGS: u32 = 2;
/// The auth handshake must finish this long after the socket opened.
pub const AUTH_TIMEOUT_MS: u64 = 10_000;
/// Session-local id of the `subscribe_entities` request.
const SUBSCRIBE_ID: u32 = 1;
/// Session-local id of the `get_config` request.
const GET_CONFIG_ID: u32 = 2;
/// Session-local id of the first `subscribe_events` request; one per subscribed type.
const EVENTS_ID: u32 = 3;
/// The HA event types the core subscribes to and forwards (P4.3.2).
pub const SUBSCRIBED_EVENTS: [&str; 2] = ["hydronode_incident", "hydronode_analysis"];

/// A Home Assistant access token. Never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(Box<str>);

impl Token {
    pub fn new(token: &str) -> Self {
        Self(token.into())
    }

    /// The raw token, for the `auth` message only.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(***)")
    }
}

#[derive(Debug, Clone)]
pub struct HaClientConfig {
    pub token: Token,
    pub source: SourceId,
    pub jitter_seed: u64,
}

/// Something that happened to the socket, the clock or the command queue.
#[derive(Debug)]
pub enum Input<'a> {
    Opened {
        now_ms: u64,
    },
    Text {
        text: &'a str,
        now_ms: u64,
    },
    Closed {
        now_ms: u64,
    },
    Tick {
        now_ms: u64,
    },
    Command {
        id: CommandId,
        cmd: &'a Command,
        now_ms: u64,
    },
    /// List the entity and device registry (for the entity picker).
    ListRegistry {
        req: u32,
        now_ms: u64,
    },
    /// The recorder's history of `entities` (P4.4.2); one request at a time.
    History {
        req: u32,
        entities: &'a [EntityRef],
        start_unix_s: i64,
        end_unix_s: i64,
        now_ms: u64,
    },
    /// The HA user list (`config/auth/list`, P8.13.1): who is an administrator, for the
    /// add-on's ingress roles (ADR 0048). One request at a time.
    AuthList {
        now_ms: u64,
    },
    /// The TTS engines and their languages (`tts/engine/list`, 1.2.1). One request at a
    /// time.
    TtsEngines {
        now_ms: u64,
    },
}

/// One TTS engine of `tts/engine/list` and the language codes it speaks, as HA writes
/// them (`de-DE`, `de`, `en-us`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TtsEngine {
    pub id: Box<str>,
    pub languages: Vec<Box<str>>,
}

/// The engines, or the HA error code.
pub type TtsEnginesResult = Result<Vec<TtsEngine>, Box<str>>;

/// The engines of a `tts/engine/list` result.
fn tts_engines(result: &serde_json::Value) -> Vec<TtsEngine> {
    result
        .get("providers")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let id = p.get("engine_id")?.as_str()?;
            let languages = p
                .get("supported_languages")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|l| l.as_str().map(Into::into))
                .collect();
            Some(TtsEngine {
                id: id.into(),
                languages,
            })
        })
        .collect()
}

/// One HA user of `config/auth/list`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HaUser {
    pub id: Box<str>,
    /// The owner or a member of `system-admin`.
    pub admin: bool,
}

/// The users without system users, or the HA error code.
pub type AuthListResult = Result<Vec<HaUser>, Box<str>>;

/// The users of a `config/auth/list` result; system-generated users are left out.
fn auth_users(result: &serde_json::Value) -> Vec<HaUser> {
    result
        .as_array()
        .into_iter()
        .flatten()
        .filter(|u| {
            !u.get("system_generated")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
        })
        .filter_map(|u| {
            let id = u.get("id")?.as_str()?;
            let owner = u
                .get("is_owner")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            let group = u
                .get("group_ids")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|g| g.iter().any(|g| g.as_str() == Some("system-admin")));
            Some(HaUser {
                id: id.into(),
                admin: owner || group,
            })
        })
        .collect()
}

/// A history answer: per entity its numeric points `(unix s, value)`, or the HA error.
pub type HistoryResult = Result<Vec<(EntityRef, Vec<(f64, f32)>)>, Box<str>>;

/// A history request without an answer fails after this long.
pub const HISTORY_TIMEOUT_MS: u64 = 30_000;

#[derive(Debug)]
struct HistoryReq {
    req: u32,
    ha_id: u32,
    started_ms: u64,
}

/// The numeric points of compressed history rows (`s`, `lu` or `lc`); other states are
/// skipped.
fn history_rows(result: &serde_json::Value, source: SourceId) -> Vec<(EntityRef, Vec<(f64, f32)>)> {
    let Some(map) = result.as_object() else {
        return Vec::new();
    };
    map.iter()
        .map(|(id, rows)| {
            let points = rows
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|r| {
                    let v = r.get("s")?.as_str()?.trim().parse::<f32>().ok()?;
                    let t = r.get("lu").or_else(|| r.get("lc"))?.as_f64()?;
                    (v.is_finite() && t.is_finite()).then_some((t, v))
                })
                .collect();
            (EntityRef::new(source, id), points)
        })
        .collect()
}

/// The entities from the registry, or the HA error code.
pub type RegistryResult = Result<Vec<EntityInfo>, Box<str>>;

/// What the caller must do after an input. Reuse one value and `clear()` it.
#[derive(Debug, Default)]
pub struct Outputs {
    /// Text frames to send, in order.
    pub send: Vec<String>,
    pub diffs: Vec<EntityDiff>,
    /// `diffs` hold the full entity set of a new session: replace everything with them.
    pub snapshot_complete: bool,
    pub results: Vec<(CommandId, CommandOutcome)>,
    /// A new connection state to publish.
    pub state: Option<ConnectionState>,
    /// Open a socket at this time.
    pub open_socket_at_ms: Option<u64>,
    /// Close the current socket; a `Closed` input is expected afterwards.
    pub close_socket: bool,
    pub core_config: Option<HaCoreConfig>,
    /// The answer to `Input::ListRegistry`: the entities, or the HA error code.
    pub entity_list: Option<(u32, RegistryResult)>,
    /// Subscribed HA events (P4.3.2).
    pub events: Vec<floorlight_protocol::HaEvent>,
    /// The answer to `Input::History` (P4.4.2).
    pub history: Option<(u32, HistoryResult)>,
    /// Home Assistant version reported by `auth_ok` (P8.3.3).
    pub ha_version: Option<Box<str>>,
    /// The answer to `Input::AuthList` (P8.13.1).
    pub auth_list: Option<AuthListResult>,
    /// The answer to `Input::TtsEngines` (1.2.1).
    pub tts_engines: Option<TtsEnginesResult>,
}

impl Outputs {
    pub fn clear(&mut self) {
        self.send.clear();
        self.diffs.clear();
        self.snapshot_complete = false;
        self.results.clear();
        self.events.clear();
        self.history = None;
        self.ha_version = None;
        self.state = None;
        self.open_socket_at_ms = None;
        self.close_socket = false;
        self.core_config = None;
        self.entity_list = None;
        self.auth_list = None;
        self.tts_engines = None;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Waiting for a socket (first start or a reconnect).
    Down,
    /// Socket open, auth not done yet.
    Authenticating,
    Connected,
    /// The token was rejected. Stays here; no reconnect storm.
    AuthFailed,
}

/// An unanswered registry listing fails after this long.
pub const REGISTRY_TIMEOUT_MS: u64 = 10_000;

/// A registry listing in flight: entities, devices and areas must arrive.
#[derive(Debug)]
struct RegistryReq {
    req: u32,
    started_ms: u64,
    entities_id: u32,
    devices_id: u32,
    areas_id: u32,
    entities: Option<serde_json::Value>,
    devices: Option<serde_json::Value>,
    areas: Option<serde_json::Value>,
}

/// Entity infos from the HA entity, device and area registry lists.
fn registry_infos(
    entities: &serde_json::Value,
    devices: &serde_json::Value,
    areas: &serde_json::Value,
    source: SourceId,
) -> Vec<EntityInfo> {
    use std::collections::HashMap;
    let str_of = |v: &serde_json::Value, k: &str| {
        v.get(k)
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let area_names: HashMap<&str, &str> = areas
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let id = a.get("area_id")?.as_str()?;
            let name = a.get("name")?.as_str().filter(|s| !s.is_empty())?;
            Some((id, name))
        })
        .collect();
    let device_map: HashMap<&str, (Option<String>, Option<&str>)> = devices
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let id = d.get("id")?.as_str()?;
            let name = str_of(d, "name_by_user").or_else(|| str_of(d, "name"));
            let area_id = d
                .get("area_id")
                .and_then(|x| x.as_str())
                .filter(|s| !s.is_empty());
            Some((id, (name, area_id)))
        })
        .collect();
    entities
        .as_array()
        .map(|list| {
            list.iter()
                // disabled entities have no state; nothing to bind (review M10)
                .filter(|e| e.get("disabled_by").is_none_or(serde_json::Value::is_null))
                .filter_map(|e| {
                    let id = str_of(e, "entity_id")?;
                    let name = str_of(e, "name")
                        .or_else(|| str_of(e, "original_name"))
                        .unwrap_or_else(|| id.clone());
                    let device_id = str_of(e, "device_id");
                    let dev_entry = device_id.as_deref().and_then(|d| device_map.get(d));
                    let device = dev_entry.and_then(|(n, _)| n.clone());
                    let area_id = e
                        .get("area_id")
                        .and_then(|x| x.as_str())
                        .filter(|s| !s.is_empty())
                        .or_else(|| dev_entry.and_then(|(_, a)| *a));
                    let area = area_id.and_then(|a| area_names.get(a).copied());
                    Some(EntityInfo {
                        id: EntityRef::new(source, &id),
                        name: name.into(),
                        device: device.map(Into::into),
                        device_id: device_id.map(Into::into),
                        platform: str_of(e, "platform").map(Into::into),
                        category: str_of(e, "entity_category").map(Into::into),
                        hidden: e.get("hidden_by").is_some_and(|h| !h.is_null()),
                        area: area.map(Into::into),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The HA protocol state machine.
#[derive(Debug)]
pub struct HaClient {
    cfg: HaClientConfig,
    phase: Phase,
    backoff: Backoff,
    attempt: u32,
    next_id: u32,
    awaiting_snapshot: bool,
    in_flight: Vec<(u32, CommandId)>,
    registry: Option<RegistryReq>,
    history: Option<HistoryReq>,
    /// The HA id of the pending `config/auth/list`.
    auth_list: Option<u32>,
    /// The HA id of the pending `tts/engine/list`.
    tts_engines: Option<u32>,
    last_ping_ms: u64,
    missed_pongs: u32,
    opened_ms: u64,
    /// Version reported by the latest `auth_ok` (P8.3.3).
    ha_version: Option<Box<str>>,
}

impl HaClient {
    pub fn new(cfg: HaClientConfig) -> Self {
        let backoff = Backoff::new(cfg.jitter_seed);
        Self {
            cfg,
            phase: Phase::Down,
            backoff,
            attempt: 0,
            next_id: GET_CONFIG_ID + 1,
            awaiting_snapshot: false,
            in_flight: Vec::new(),
            registry: None,
            history: None,
            auth_list: None,
            tts_engines: None,
            last_ping_ms: 0,
            missed_pongs: 0,
            opened_ms: 0,
            ha_version: None,
        }
    }

    /// Home Assistant version reported by `auth_ok`, if any (P8.3.3).
    pub fn ha_version(&self) -> Option<&str> {
        self.ha_version.as_deref()
    }

    /// Requests the first socket.
    /// A new access token (a refresh, P6.2.1): used from the next `auth` on; the running
    /// session stays.
    pub fn set_token(&mut self, token: Token) {
        self.cfg.token = token;
    }

    pub fn start(&mut self, now_ms: u64, out: &mut Outputs) {
        self.phase = Phase::Down;
        out.open_socket_at_ms = Some(now_ms);
        out.state = Some(ConnectionState::Connecting);
    }

    pub fn is_connected(&self) -> bool {
        self.phase == Phase::Connected
    }

    pub fn handle(&mut self, input: Input<'_>, out: &mut Outputs) {
        match input {
            Input::Opened { now_ms } => {
                if self.phase != Phase::AuthFailed {
                    self.phase = Phase::Authenticating;
                    self.opened_ms = now_ms;
                    out.state = Some(ConnectionState::Connecting);
                }
            }
            Input::Text { text, now_ms } => match parse_incoming(text) {
                Ok(msg) => self.on_message(msg, now_ms, out),
                Err(e) => {
                    tracing::warn!(error = %e, "unparsable frame from Home Assistant ignored")
                }
            },
            Input::Closed { now_ms } => self.on_closed(now_ms, out),
            Input::Tick { now_ms } => self.on_tick(now_ms, out),
            Input::Command { id, cmd, .. } => self.on_command(id, cmd, out),
            Input::ListRegistry { req, now_ms } => self.on_list_registry(req, now_ms, out),
            Input::History {
                req,
                entities,
                start_unix_s,
                end_unix_s,
                now_ms,
            } => self.on_history(req, entities, start_unix_s, end_unix_s, now_ms, out),
            Input::AuthList { now_ms: _ } => {
                if self.phase != Phase::Connected {
                    out.auth_list = Some(Err("not_connected".into()));
                } else {
                    let id = self.alloc_id();
                    out.send.push(wire::auth_list(id));
                    self.auth_list = Some(id);
                }
            }
            Input::TtsEngines { now_ms: _ } => {
                if self.phase != Phase::Connected {
                    out.tts_engines = Some(Err("not_connected".into()));
                } else {
                    let id = self.alloc_id();
                    out.send.push(wire::list(id, "tts/engine/list"));
                    self.tts_engines = Some(id);
                }
            }
        }
    }

    fn on_message(&mut self, msg: Incoming, now_ms: u64, out: &mut Outputs) {
        match msg {
            Incoming::AuthRequired { .. } => {
                if self.phase == Phase::Authenticating {
                    out.send.push(wire::auth(self.cfg.token.expose()));
                }
            }
            Incoming::AuthOk { ha_version } => {
                self.phase = Phase::Connected;
                self.backoff.reset();
                self.attempt = 0;
                self.next_id = EVENTS_ID + SUBSCRIBED_EVENTS.len() as u32;
                self.awaiting_snapshot = true;
                self.last_ping_ms = now_ms;
                self.missed_pongs = 0;
                if !ha_version.is_empty() {
                    self.ha_version = Some(ha_version.clone());
                    out.ha_version = Some(ha_version);
                }
                out.send.push(wire::subscribe_entities(SUBSCRIBE_ID));
                out.send.push(wire::get_config(GET_CONFIG_ID));
                for (i, t) in SUBSCRIBED_EVENTS.iter().enumerate() {
                    out.send
                        .push(wire::subscribe_events(EVENTS_ID + i as u32, t));
                }
                out.state = Some(ConnectionState::Connected);
            }
            Incoming::AuthInvalid { message } => {
                tracing::error!(%message, "Home Assistant rejected the access token");
                self.phase = Phase::AuthFailed;
                out.state = Some(ConnectionState::AuthFailed);
                out.close_socket = true;
            }
            Incoming::Event { id, event }
                if id == SUBSCRIBE_ID && self.phase == Phase::Connected =>
            {
                decode_compressed(&event, self.cfg.source, &mut out.diffs);
                if self.awaiting_snapshot {
                    self.awaiting_snapshot = false;
                    out.snapshot_complete = true;
                }
            }
            Incoming::Event { id, event }
                if (EVENTS_ID..EVENTS_ID + SUBSCRIBED_EVENTS.len() as u32).contains(&id)
                    && self.phase == Phase::Connected =>
            {
                let event_type = event.get("event_type").and_then(|t| t.as_str());
                if let Some(t) = event_type.filter(|t| SUBSCRIBED_EVENTS.contains(t)) {
                    out.events.push(floorlight_protocol::HaEvent {
                        event_type: t.into(),
                        time_s: event
                            .get("time_fired")
                            .and_then(|t| t.as_str())
                            .and_then(wire::parse_iso8601)
                            .unwrap_or(0.0),
                        data: event
                            .get("data")
                            .map_or(floorlight_protocol::AttrValue::Null, wire::json_to_attr),
                    });
                }
            }
            Incoming::Event { .. } | Incoming::Other => {}
            Incoming::Result {
                id,
                success,
                result,
                error,
            } => {
                if self.tts_engines == Some(id) {
                    self.tts_engines = None;
                    out.tts_engines = Some(if success {
                        Ok(tts_engines(
                            result.as_ref().unwrap_or(&serde_json::Value::Null),
                        ))
                    } else {
                        Err(error.map_or_else(|| "unknown".into(), |e| e.code))
                    });
                } else if self.auth_list == Some(id) {
                    self.auth_list = None;
                    out.auth_list = Some(if success {
                        Ok(auth_users(
                            result.as_ref().unwrap_or(&serde_json::Value::Null),
                        ))
                    } else {
                        Err(error.map_or_else(|| "unknown".into(), |e| e.code))
                    });
                } else if let Some(h) = self.history.as_ref().filter(|h| h.ha_id == id) {
                    let r = if success {
                        Ok(history_rows(
                            result.as_ref().unwrap_or(&serde_json::Value::Null),
                            self.cfg.source,
                        ))
                    } else {
                        Err(error.map_or_else(|| "unknown".into(), |e| e.code))
                    };
                    out.history = Some((h.req, r));
                    self.history = None;
                } else if (EVENTS_ID..EVENTS_ID + SUBSCRIBED_EVENTS.len() as u32).contains(&id) {
                    if !success {
                        tracing::warn!(?error, "subscribe_events failed");
                    }
                } else if id == GET_CONFIG_ID {
                    out.core_config = result.as_ref().and_then(HaCoreConfig::from_result);
                } else if id == SUBSCRIBE_ID {
                    if !success {
                        tracing::error!(?error, "subscribe_entities failed");
                    }
                } else if let Some(r) = self
                    .registry
                    .as_mut()
                    .filter(|r| r.entities_id == id || r.devices_id == id || r.areas_id == id)
                {
                    if !success && r.areas_id == id {
                        // area names are optional: keep entities and devices even if HA refuses areas
                        r.areas = Some(serde_json::Value::Array(Vec::new()));
                    } else if !success {
                        let code = error.map_or_else(|| "unknown".into(), |e| e.code);
                        out.entity_list = Some((r.req, Err(code)));
                        self.registry = None;
                        return;
                    } else {
                        let v = result.unwrap_or(serde_json::Value::Null);
                        if r.entities_id == id {
                            r.entities = Some(v);
                        } else if r.devices_id == id {
                            r.devices = Some(v);
                        } else {
                            r.areas = Some(v);
                        }
                    }
                    if let (Some(e), Some(d), Some(a)) = (&r.entities, &r.devices, &r.areas) {
                        out.entity_list =
                            Some((r.req, Ok(registry_infos(e, d, a, self.cfg.source))));
                        self.registry = None;
                    }
                } else if let Some(i) = self.in_flight.iter().position(|(ha, _)| *ha == id) {
                    let (_, cmd) = self.in_flight.swap_remove(i);
                    let outcome = if success {
                        CommandOutcome::Ok
                    } else {
                        let e = error.unwrap_or(wire::HaError {
                            code: "unknown".into(),
                            message: "".into(),
                        });
                        CommandOutcome::Err {
                            code: e.code,
                            message: e.message,
                        }
                    };
                    out.results.push((cmd, outcome));
                }
            }
            Incoming::Pong { .. } => self.missed_pongs = 0,
        }
    }

    fn on_closed(&mut self, now_ms: u64, out: &mut Outputs) {
        if let Some(h) = self.history.take() {
            out.history = Some((h.req, Err("disconnected".into())));
        }
        if self.auth_list.take().is_some() {
            out.auth_list = Some(Err("disconnected".into()));
        }
        if self.tts_engines.take().is_some() {
            out.tts_engines = Some(Err("disconnected".into()));
        }
        // ids restart after the next `auth_ok`; a registry request left here would take
        // the replies meant for new commands
        if let Some(r) = self.registry.take() {
            out.entity_list = Some((r.req, Err("disconnected".into())));
        }
        for (_, cmd) in self.in_flight.drain(..) {
            out.results.push((
                cmd,
                CommandOutcome::Err {
                    code: "disconnected".into(),
                    message: "connection to Home Assistant lost".into(),
                },
            ));
        }
        if self.phase == Phase::AuthFailed {
            return;
        }
        self.phase = Phase::Down;
        self.attempt = self.attempt.saturating_add(1);
        let delay = self.backoff.next_delay_ms();
        out.open_socket_at_ms = Some(now_ms + delay);
        out.state = Some(ConnectionState::Reconnecting {
            attempt: self.attempt,
            retry_in_ms: u32::try_from(delay).unwrap_or(u32::MAX),
        });
    }

    fn on_history(
        &mut self,
        req: u32,
        entities: &[EntityRef],
        start_unix_s: i64,
        end_unix_s: i64,
        now_ms: u64,
        out: &mut Outputs,
    ) {
        if self.phase != Phase::Connected {
            out.history = Some((req, Err("not_connected".into())));
            return;
        }
        if let Some(old) = self.history.take() {
            out.history = Some((old.req, Err("superseded".into())));
        }
        let ha_id = self.alloc_id();
        let ids: Vec<&str> = entities.iter().map(|e| e.id.as_str()).collect();
        out.send.push(wire::history_during_period(
            ha_id,
            &ids,
            &crate::time::iso8601_utc(start_unix_s),
            &crate::time::iso8601_utc(end_unix_s),
        ));
        self.history = Some(HistoryReq {
            req,
            ha_id,
            started_ms: now_ms,
        });
    }

    fn on_tick(&mut self, now_ms: u64, out: &mut Outputs) {
        if let Some(h) = &self.history
            && now_ms.saturating_sub(h.started_ms) >= HISTORY_TIMEOUT_MS
        {
            out.history = Some((h.req, Err("timeout".into())));
            self.history = None;
        }
        if let Some(r) = &self.registry
            && now_ms.saturating_sub(r.started_ms) >= REGISTRY_TIMEOUT_MS
        {
            out.entity_list = Some((r.req, Err("timeout".into())));
            self.registry = None;
        }
        if self.phase == Phase::Authenticating
            && now_ms.saturating_sub(self.opened_ms) >= AUTH_TIMEOUT_MS
        {
            tracing::warn!("Home Assistant did not complete the auth handshake; reconnecting");
            out.close_socket = true;
            return;
        }
        if self.phase != Phase::Connected
            || now_ms.saturating_sub(self.last_ping_ms) < PING_INTERVAL_MS
        {
            return;
        }
        if self.missed_pongs >= MAX_MISSED_PONGS {
            tracing::warn!("Home Assistant stopped answering pings; reconnecting");
            out.close_socket = true;
            return;
        }
        self.last_ping_ms = now_ms;
        self.missed_pongs += 1;
        let id = self.alloc_id();
        out.send.push(wire::ping(id));
    }

    fn on_command(&mut self, id: CommandId, cmd: &Command, out: &mut Outputs) {
        if self.phase != Phase::Connected {
            out.results.push((
                id,
                CommandOutcome::Err {
                    code: "not_connected".into(),
                    message: "not connected to Home Assistant".into(),
                },
            ));
            return;
        }
        let Command::CallService {
            domain,
            service,
            target,
            data,
            ..
        } = cmd;
        let ha_id = self.alloc_id();
        out.send.push(wire::call_service(
            ha_id,
            domain,
            service,
            target.id.as_str(),
            data,
        ));
        self.in_flight.push((ha_id, id));
    }

    fn on_list_registry(&mut self, req: u32, now_ms: u64, out: &mut Outputs) {
        if self.phase != Phase::Connected {
            out.entity_list = Some((req, Err("not_connected".into())));
            return;
        }
        let (entities_id, devices_id, areas_id) =
            (self.alloc_id(), self.alloc_id(), self.alloc_id());
        out.send
            .push(wire::list(entities_id, "config/entity_registry/list"));
        out.send
            .push(wire::list(devices_id, "config/device_registry/list"));
        out.send
            .push(wire::list(areas_id, "config/area_registry/list"));
        self.registry = Some(RegistryReq {
            req,
            started_ms: now_ms,
            entities_id,
            devices_id,
            areas_id,
            entities: None,
            devices: None,
            areas: None,
        });
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }
}

#[cfg(test)]
mod tests {
    use floorlight_protocol::{
        Command, CommandId, CommandOutcome, ConnectionState, EntityDiff, EntityRef, SourceId,
    };
    use serde_json::{Value, json};

    use super::*;

    fn client() -> HaClient {
        HaClient::new(HaClientConfig {
            token: Token::new("secret-token"),
            source: SourceId(0),
            jitter_seed: 42,
        })
    }

    fn sent(out: &Outputs) -> Vec<Value> {
        out.send
            .iter()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect()
    }

    fn text(c: &mut HaClient, v: Value, now_ms: u64) -> Outputs {
        let mut out = Outputs::default();
        let s = v.to_string();
        c.handle(Input::Text { text: &s, now_ms }, &mut out);
        out
    }

    fn input(c: &mut HaClient, i: Input<'_>) -> Outputs {
        let mut out = Outputs::default();
        c.handle(i, &mut out);
        out
    }

    /// Drives a fresh client to `Connected` at time `now`.
    fn connected(now: u64) -> HaClient {
        let mut c = client();
        let mut out = Outputs::default();
        c.start(now, &mut out);
        input(&mut c, Input::Opened { now_ms: now });
        text(
            &mut c,
            json!({"type":"auth_required","ha_version":"2026.11.0"}),
            now,
        );
        text(
            &mut c,
            json!({"type":"auth_ok","ha_version":"2026.11.0"}),
            now,
        );
        c
    }

    fn toggle_cmd() -> Command {
        Command::CallService {
            domain: "light".into(),
            service: "turn_on".into(),
            target: EntityRef::new(SourceId(0), "light.demo"),
            data: vec![],
            optimistic: None,
        }
    }

    #[test]
    fn token_debug_is_redacted() {
        assert_eq!(format!("{:?}", Token::new("abc")), "Token(***)");
    }

    /// Phase 6 plan, Task 6.2.1: a refreshed access token is used for the next `auth`.
    #[test]
    fn set_token_is_used_on_the_next_auth() {
        let mut c = client();
        c.set_token(Token::new("fresh-token"));
        let mut out = Outputs::default();
        c.start(100, &mut out);
        input(&mut c, Input::Opened { now_ms: 110 });
        let out = text(
            &mut c,
            json!({"type":"auth_required","ha_version":"2026.11.0"}),
            120,
        );
        assert_eq!(
            sent(&out),
            vec![json!({"type":"auth","access_token":"fresh-token"})]
        );
    }

    #[test]
    fn happy_path_auth_subscribe_config() {
        let mut c = client();
        let mut out = Outputs::default();
        c.start(100, &mut out);
        assert_eq!(out.open_socket_at_ms, Some(100));
        assert_eq!(out.state, Some(ConnectionState::Connecting));

        let out = input(&mut c, Input::Opened { now_ms: 110 });
        assert!(out.send.is_empty());

        let out = text(
            &mut c,
            json!({"type":"auth_required","ha_version":"2026.11.0"}),
            120,
        );
        assert_eq!(
            sent(&out),
            vec![json!({"type":"auth","access_token":"secret-token"})]
        );

        let out = text(
            &mut c,
            json!({"type":"auth_ok","ha_version":"2026.11.0"}),
            130,
        );
        assert_eq!(
            sent(&out),
            vec![
                json!({"id":1,"type":"subscribe_entities"}),
                json!({"id":2,"type":"get_config"}),
                json!({"id":3,"type":"subscribe_events","event_type":"hydronode_incident"}),
                json!({"id":4,"type":"subscribe_events","event_type":"hydronode_analysis"})
            ]
        );
        assert_eq!(out.state, Some(ConnectionState::Connected));

        let out = text(
            &mut c,
            json!({"id":2,"type":"result","success":true,"result":{"latitude":1.0,"longitude":2.0,"time_zone":"UTC","version":"x"}}),
            140,
        );
        assert_eq!(out.core_config.as_ref().unwrap().latitude, 1.0);
    }

    #[test]
    fn first_event_marks_snapshot_complete() {
        let mut c = connected(0);
        let out = text(
            &mut c,
            json!({"id":1,"type":"event","event":{"a":{"light.demo":{"s":"off","a":{},"lc":1.0}}}}),
            10,
        );
        assert!(out.snapshot_complete);
        assert!(matches!(&out.diffs[..], [EntityDiff::Add { .. }]));
        let out = text(
            &mut c,
            json!({"id":1,"type":"event","event":{"c":{"light.demo":{"+":{"s":"on","lc":2.0}}}}}),
            20,
        );
        assert!(!out.snapshot_complete);
        assert_eq!(out.diffs.len(), 1);
    }

    #[test]
    fn events_for_other_subscriptions_are_ignored() {
        let mut c = connected(0);
        let out = text(
            &mut c,
            json!({"id":77,"type":"event","event":{"a":{"light.x":{"s":"on","lc":1.0}}}}),
            10,
        );
        assert!(out.diffs.is_empty());
        assert!(!out.snapshot_complete);
    }

    #[test]
    fn auth_invalid_no_reconnect() {
        let mut c = client();
        let mut out = Outputs::default();
        c.start(0, &mut out);
        input(&mut c, Input::Opened { now_ms: 0 });
        text(&mut c, json!({"type":"auth_required"}), 0);
        let out = text(&mut c, json!({"type":"auth_invalid","message":"bad"}), 0);
        assert_eq!(out.state, Some(ConnectionState::AuthFailed));
        assert!(out.close_socket);
        let out = input(&mut c, Input::Closed { now_ms: 10 });
        assert_eq!(out.open_socket_at_ms, None);
        assert_eq!(out.state, None, "AuthFailed is reported once");
        let out = input(&mut c, Input::Tick { now_ms: 100_000 });
        assert_eq!(out.open_socket_at_ms, None);
        assert!(out.send.is_empty());
    }

    #[test]
    fn close_triggers_backoff_1s_2s_4s_capped_30s() {
        let mut c = client();
        let mut out = Outputs::default();
        c.start(0, &mut out);
        let mut now = 0;
        for (attempt, nominal) in [1000u64, 2000, 4000, 8000, 16000, 30000, 30000]
            .into_iter()
            .enumerate()
        {
            input(&mut c, Input::Opened { now_ms: now });
            let out = input(&mut c, Input::Closed { now_ms: now });
            let at = out.open_socket_at_ms.unwrap();
            let delay = at - now;
            assert!(
                (nominal * 8 / 10..=nominal * 12 / 10).contains(&delay),
                "attempt {attempt}: {delay}"
            );
            assert_eq!(
                out.state,
                Some(ConnectionState::Reconnecting {
                    attempt: attempt as u32 + 1,
                    retry_in_ms: delay as u32
                })
            );
            now = at;
        }
    }

    #[test]
    fn backoff_resets_after_auth_ok() {
        let mut c = client();
        let mut out = Outputs::default();
        c.start(0, &mut out);
        for _ in 0..4 {
            input(&mut c, Input::Opened { now_ms: 0 });
            input(&mut c, Input::Closed { now_ms: 0 });
        }
        input(&mut c, Input::Opened { now_ms: 0 });
        text(&mut c, json!({"type":"auth_required"}), 0);
        text(&mut c, json!({"type":"auth_ok"}), 0);
        let out = input(&mut c, Input::Closed { now_ms: 1000 });
        assert!(out.open_socket_at_ms.unwrap() - 1000 <= 1200);
        assert!(matches!(
            out.state,
            Some(ConnectionState::Reconnecting { attempt: 1, .. })
        ));
    }

    #[test]
    fn resubscribe_after_reconnect_starts_new_snapshot() {
        let mut c = connected(0);
        text(&mut c, json!({"id":1,"type":"event","event":{"a":{}}}), 1);
        input(&mut c, Input::Closed { now_ms: 2 });
        input(&mut c, Input::Opened { now_ms: 2000 });
        text(&mut c, json!({"type":"auth_required"}), 2000);
        let out = text(&mut c, json!({"type":"auth_ok"}), 2000);
        assert_eq!(
            sent(&out)[0],
            json!({"id":1,"type":"subscribe_entities"}),
            "ids restart per session"
        );
        let out = text(
            &mut c,
            json!({"id":1,"type":"event","event":{"a":{"light.demo":{"s":"on","lc":1.0}}}}),
            2001,
        );
        assert!(out.snapshot_complete);
    }

    #[test]
    fn command_sends_call_service_and_maps_result() {
        let mut c = connected(0);
        let cmd = toggle_cmd();
        let out = input(
            &mut c,
            Input::Command {
                id: CommandId(9),
                cmd: &cmd,
                now_ms: 5,
            },
        );
        let msg = &sent(&out)[0];
        assert_eq!(msg["type"], "call_service");
        assert_eq!(msg["target"]["entity_id"], "light.demo");
        let ha_id = msg["id"].as_u64().unwrap();
        assert!(ha_id > 2, "ids are monotonic within the session");
        let out = text(
            &mut c,
            json!({"id":ha_id,"type":"result","success":true,"result":{}}),
            6,
        );
        assert_eq!(out.results, vec![(CommandId(9), CommandOutcome::Ok)]);
        let out = input(
            &mut c,
            Input::Command {
                id: CommandId(10),
                cmd: &cmd,
                now_ms: 7,
            },
        );
        assert!(sent(&out)[0]["id"].as_u64().unwrap() > ha_id);
    }

    /// P8.13.1 (ADR 0048): the HA user list for the ingress roles; admins are the owner
    /// and members of `system-admin`, system users are left out.
    #[test]
    fn auth_list_maps_admins() {
        let mut c = connected(0);
        let out = input(&mut c, Input::AuthList { now_ms: 5 });
        let msg = &sent(&out)[0];
        assert_eq!(msg["type"], "config/auth/list");
        let id = msg["id"].as_u64().unwrap();
        let out = text(
            &mut c,
            json!({"id":id,"type":"result","success":true,"result":[
                {"id":"a1","name":"Felix","is_owner":true,"system_generated":false,"group_ids":["system-admin"]},
                {"id":"u2","name":"Kid","is_owner":false,"system_generated":false,"group_ids":["system-users"]},
                {"id":"a3","name":"Other admin","is_owner":false,"system_generated":false,"group_ids":["system-admin"]},
                {"id":"s4","name":"Supervisor","is_owner":false,"system_generated":true,"group_ids":["system-admin"]}
            ]}),
            6,
        );
        let users = out.auth_list.clone().unwrap().unwrap();
        assert_eq!(
            users,
            vec![
                HaUser {
                    id: "a1".into(),
                    admin: true
                },
                HaUser {
                    id: "u2".into(),
                    admin: false
                },
                HaUser {
                    id: "a3".into(),
                    admin: true
                },
            ]
        );
        // refused (the token may not read the list): the error code
        let out = input(&mut c, Input::AuthList { now_ms: 7 });
        let id = sent(&out)[0]["id"].as_u64().unwrap();
        let out = text(
            &mut c,
            json!({"id":id,"type":"result","success":false,"error":{"code":"unauthorized","message":"no"}}),
            8,
        );
        assert_eq!(out.auth_list, Some(Err("unauthorized".into())));
        // not connected: answered at once
        let mut down = client();
        let out = input(&mut down, Input::AuthList { now_ms: 0 });
        assert_eq!(out.auth_list, Some(Err("not_connected".into())));
    }

    /// 1.2.1: the TTS engines and the languages each speaks (`tts/engine/list`), so the
    /// announcements send a language the engine knows (HA Cloud wants `de-DE`, not `de`).
    #[test]
    fn tts_engine_list_maps_languages() {
        let mut c = connected(0);
        let out = input(&mut c, Input::TtsEngines { now_ms: 5 });
        let msg = &sent(&out)[0];
        assert_eq!(msg["type"], "tts/engine/list");
        let id = msg["id"].as_u64().unwrap();
        let out = text(
            &mut c,
            json!({"id":id,"type":"result","success":true,"result":{"providers":[
                {"engine_id":"tts.home_assistant_cloud","supported_languages":["de-DE","en-US"]},
                {"engine_id":"tts.google_translate_en_com","supported_languages":["de","en"]},
                {"engine_id":"tts.broken"}
            ]}}),
            6,
        );
        let engines = out.tts_engines.clone().unwrap().unwrap();
        assert_eq!(
            engines,
            vec![
                TtsEngine {
                    id: "tts.home_assistant_cloud".into(),
                    languages: vec!["de-DE".into(), "en-US".into()],
                },
                TtsEngine {
                    id: "tts.google_translate_en_com".into(),
                    languages: vec!["de".into(), "en".into()],
                },
                TtsEngine {
                    id: "tts.broken".into(),
                    languages: vec![],
                },
            ]
        );
        // refused: the error code
        let out = input(&mut c, Input::TtsEngines { now_ms: 7 });
        let id = sent(&out)[0]["id"].as_u64().unwrap();
        let out = text(
            &mut c,
            json!({"id":id,"type":"result","success":false,"error":{"code":"unknown_command","message":"no"}}),
            8,
        );
        assert_eq!(out.tts_engines, Some(Err("unknown_command".into())));
        // not connected: answered at once
        let mut down = client();
        let out = input(&mut down, Input::TtsEngines { now_ms: 0 });
        assert_eq!(out.tts_engines, Some(Err("not_connected".into())));
    }

    #[test]
    fn command_error_result() {
        let mut c = connected(0);
        let cmd = toggle_cmd();
        let out = input(
            &mut c,
            Input::Command {
                id: CommandId(1),
                cmd: &cmd,
                now_ms: 5,
            },
        );
        let ha_id = sent(&out)[0]["id"].as_u64().unwrap();
        let out = text(
            &mut c,
            json!({"id":ha_id,"type":"result","success":false,"error":{"code":"home_assistant_error","message":"no"}}),
            6,
        );
        assert_eq!(
            out.results,
            vec![(
                CommandId(1),
                CommandOutcome::Err {
                    code: "home_assistant_error".into(),
                    message: "no".into()
                }
            )]
        );
    }

    fn registry_req(c: &mut HaClient) -> (u32, u32, u32) {
        let out = input(c, Input::ListRegistry { req: 7, now_ms: 10 });
        let msgs = sent(&out);
        let id_of = |t: &str| {
            msgs.iter()
                .find(|m| m["type"] == t)
                .and_then(|m| m["id"].as_u64())
                .unwrap_or_else(|| panic!("{t} not sent: {msgs:?}")) as u32
        };
        (
            id_of("config/entity_registry/list"),
            id_of("config/device_registry/list"),
            id_of("config/area_registry/list"),
        )
    }

    #[test]
    fn registry_listing_names_entities_devices_and_areas() {
        let mut c = connected(0);
        let (ents, devs, areas) = registry_req(&mut c);
        let out = text(
            &mut c,
            json!({"id":areas,"type":"result","success":true,"result":[
                {"area_id":"living","name":"Wohnzimmer"},
                {"area_id":"bed","name":"Schlafzimmer"}
            ]}),
            15,
        );
        assert!(out.entity_list.is_none(), "waits for all three lists");
        let out = text(
            &mut c,
            json!({"id":devs,"type":"result","success":true,"result":[
                {"id":"dev1","name":"Hue bridge","name_by_user":"Living hue","area_id":"living"}
            ]}),
            20,
        );
        assert!(out.entity_list.is_none(), "waits for entities list");
        let out = text(
            &mut c,
            json!({"id":ents,"type":"result","success":true,"result":[
                {"entity_id":"light.a","name":null,"original_name":"Ceiling","device_id":"dev1","area_id":null,"platform":"hue"},
                {"entity_id":"switch.b","name":"Coffee","original_name":"Plug","device_id":"dev1","area_id":"bed",
                 "platform":"sonos","entity_category":"config","hidden_by":"user"}
            ]}),
            30,
        );
        let (req, Ok(list)) = out.entity_list.expect("a list") else {
            panic!("registry error")
        };
        assert_eq!(req, 7);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id.id.as_str(), "light.a");
        assert_eq!(&*list[0].name, "Ceiling");
        assert_eq!(list[0].device.as_deref(), Some("Living hue"));
        // inherits its device's area when its own area_id is null
        assert_eq!(list[0].area.as_deref(), Some("Wohnzimmer"));
        assert_eq!(&*list[1].name, "Coffee");
        assert_eq!(list[1].device.as_deref(), Some("Living hue"));
        // entity's own area_id overrides its device's area
        assert_eq!(list[1].area.as_deref(), Some("Schlafzimmer"));
        // P8.G.4/P8.G.5: the integration, the category and hidden entities
        assert_eq!(list[0].platform.as_deref(), Some("hue"));
        assert_eq!(list[0].category, None);
        assert!(!list[0].hidden);
        assert_eq!(list[1].platform.as_deref(), Some("sonos"));
        assert_eq!(list[1].category.as_deref(), Some("config"));
        assert!(list[1].hidden);
    }

    /// P4.3.2: the HydroNode events are subscribed on every new session and decoded.
    #[test]
    fn subscribes_to_hydronode_events_after_reconnect() {
        let mut c = connected(0);
        input(&mut c, Input::Closed { now_ms: 10 });
        let out = input(&mut c, Input::Tick { now_ms: 5_000 });
        let _ = out;
        input(&mut c, Input::Opened { now_ms: 5_000 });
        text(
            &mut c,
            json!({"type":"auth_required","ha_version":"2026.11.0"}),
            5_001,
        );
        let out = text(&mut c, json!({"type":"auth_ok","ha_version":"x"}), 5_002);
        let types: Vec<String> = sent(&out)
            .iter()
            .filter(|m| m["type"] == "subscribe_events")
            .map(|m| m["event_type"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(types, SUBSCRIBED_EVENTS);
        let out = text(
            &mut c,
            json!({"id":4,"type":"event","event":{
                "event_type":"hydronode_analysis",
                "time_fired":"2026-11-29T12:00:00.500+00:00",
                "data":{"stationId":"s1","severity":"high","summary":"Dry"}
            }}),
            5_100,
        );
        assert_eq!(out.events.len(), 1);
        let e = &out.events[0];
        assert_eq!(&*e.event_type, "hydronode_analysis");
        assert!((e.time_s - 1_795_953_600.5).abs() < 1e-3, "{}", e.time_s);
        assert!(matches!(
            floorlight_protocol::attr_map(&e.data, "summary"),
            Some(floorlight_protocol::AttrValue::Str(s)) if &**s == "Dry"
        ));
        // other subscriptions' events are ignored
        let out = text(
            &mut c,
            json!({"id":99,"type":"event","event":{"event_type":"x","data":{}}}),
            5_200,
        );
        assert!(out.events.is_empty());
    }

    /// P4.4.2: one compressed history request, parsed into numeric points.
    #[test]
    fn history_request_and_compressed_rows() {
        let mut c = connected(0);
        let ids = [
            EntityRef::new(SourceId(0), "sensor.a"),
            EntityRef::new(SourceId(0), "sensor.b"),
        ];
        let out = input(
            &mut c,
            Input::History {
                req: 9,
                entities: &ids,
                start_unix_s: 1_795_867_200,
                end_unix_s: 1_795_953_600,
                now_ms: 10,
            },
        );
        let sent = sent(&out);
        assert_eq!(sent.len(), 1);
        let m = &sent[0];
        assert_eq!(m["type"], "history/history_during_period");
        assert_eq!(m["start_time"], "2026-11-28T12:00:00+00:00");
        assert_eq!(m["end_time"], "2026-11-29T12:00:00+00:00");
        assert_eq!(m["entity_ids"], json!(["sensor.a", "sensor.b"]));
        assert_eq!(m["minimal_response"], true);
        assert_eq!(m["no_attributes"], true);
        let id = m["id"].as_u64().unwrap();
        let out = text(
            &mut c,
            json!({"id": id, "type":"result","success":true,"result":{
                "sensor.a":[{"s":"21.5","lu":1795867260.0},{"s":"unavailable","lu":1795867320.0},{"s":"22","lu":1795867380.5}],
                "sensor.b":[]
            }}),
            20,
        );
        let (req, Ok(rows)) = out.history.expect("an answer") else {
            panic!("error")
        };
        assert_eq!(req, 9);
        let a = rows
            .iter()
            .find(|(e, _)| e.id.as_str() == "sensor.a")
            .unwrap();
        assert_eq!(a.1, vec![(1_795_867_260.0, 21.5), (1_795_867_380.5, 22.0)]);
        // a timeout
        input(
            &mut c,
            Input::History {
                req: 10,
                entities: &ids,
                start_unix_s: 0,
                end_unix_s: 1,
                now_ms: 100,
            },
        );
        let out = input(
            &mut c,
            Input::Tick {
                now_ms: 100 + HISTORY_TIMEOUT_MS,
            },
        );
        assert_eq!(out.history, Some((10, Err("timeout".into()))));
    }

    /// P4.3.1: a station binds to a device, so the list carries the device id.
    #[test]
    fn registry_carries_device_ids() {
        let mut c = connected(0);
        let (ents, devs, areas) = registry_req(&mut c);
        text(
            &mut c,
            json!({"id":areas,"type":"result","success":true,"result":[]}),
            15,
        );
        text(
            &mut c,
            json!({"id":devs,"type":"result","success":true,"result":[
                {"id":"dev1","name":"Station","name_by_user":null}
            ]}),
            20,
        );
        let out = text(
            &mut c,
            json!({"id":ents,"type":"result","success":true,"result":[
                {"entity_id":"sensor.t","name":"Temp","device_id":"dev1"},
                {"entity_id":"sensor.loose","name":"Loose","device_id":null}
            ]}),
            30,
        );
        let (_, Ok(list)) = out.entity_list.expect("a list") else {
            panic!("registry error")
        };
        assert_eq!(list[0].device_id.as_deref(), Some("dev1"));
        assert_eq!(list[0].device.as_deref(), Some("Station"));
        assert_eq!(list[1].device_id, None);
    }

    #[test]
    fn registry_denied_is_an_error() {
        let mut c = connected(0);
        let (ents, _, _) = registry_req(&mut c);
        let out = text(
            &mut c,
            json!({"id":ents,"type":"result","success":false,"error":{"code":"unauthorized","message":"Unauthorized"}}),
            20,
        );
        assert_eq!(out.entity_list, Some((7, Err("unauthorized".into()))));
    }

    /// Area registry denial degrades cleanly to no areas instead of dropping the entity list.
    #[test]
    fn area_registry_failure_still_returns_entities() {
        let mut c = connected(0);
        let (ents, devs, areas) = registry_req(&mut c);
        text(
            &mut c,
            json!({"id":areas,"type":"result","success":false,"error":{"code":"unknown_command","message":"no"}}),
            15,
        );
        text(
            &mut c,
            json!({"id":devs,"type":"result","success":true,"result":[]}),
            20,
        );
        let out = text(
            &mut c,
            json!({"id":ents,"type":"result","success":true,"result":[
                {"entity_id":"light.a","name":"Lamp"}
            ]}),
            25,
        );
        let (_, Ok(list)) = out.entity_list.expect("entity list") else {
            panic!("should still succeed")
        };
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].area, None);
    }

    /// Phase 2 review M10: an unanswered registry request ends with an error after 10 s.
    #[test]
    fn registry_times_out() {
        let mut c = connected(0);
        registry_req(&mut c);
        let out = input(
            &mut c,
            Input::Tick {
                now_ms: 10 + REGISTRY_TIMEOUT_MS - 1,
            },
        );
        assert!(out.entity_list.is_none());
        let out = input(
            &mut c,
            Input::Tick {
                now_ms: 10 + REGISTRY_TIMEOUT_MS,
            },
        );
        assert_eq!(out.entity_list, Some((7, Err("timeout".into()))));
    }

    /// Phase 2 review M10: disabled entities are not offered.
    #[test]
    fn disabled_entities_are_not_listed() {
        let mut c = connected(0);
        let (ents, devs, areas) = registry_req(&mut c);
        text(
            &mut c,
            json!({"id":areas,"type":"result","success":true,"result":[]}),
            1,
        );
        text(
            &mut c,
            json!({"id":devs,"type":"result","success":true,"result":[]}),
            1,
        );
        let out = text(
            &mut c,
            json!({"id":ents,"type":"result","success":true,"result":[
                {"entity_id":"light.a","name":"A","disabled_by":null},
                {"entity_id":"light.b","name":"B","disabled_by":"user"}
            ]}),
            2,
        );
        let (_, Ok(list)) = out.entity_list.unwrap() else {
            panic!()
        };
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id.id.as_str(), "light.a");
    }

    #[test]
    fn registry_while_disconnected_errors_at_once() {
        let mut c = client();
        let out = input(&mut c, Input::ListRegistry { req: 3, now_ms: 0 });
        assert_eq!(out.entity_list, Some((3, Err("not_connected".into()))));
    }

    #[test]
    fn command_while_disconnected_errors() {
        let mut c = client();
        let cmd = toggle_cmd();
        let out = input(
            &mut c,
            Input::Command {
                id: CommandId(3),
                cmd: &cmd,
                now_ms: 0,
            },
        );
        assert!(out.send.is_empty());
        assert!(
            matches!(&out.results[..], [(CommandId(3), CommandOutcome::Err { code, .. })] if &**code == "not_connected")
        );
    }

    #[test]
    fn pending_commands_fail_on_close() {
        let mut c = connected(0);
        let cmd = toggle_cmd();
        input(
            &mut c,
            Input::Command {
                id: CommandId(1),
                cmd: &cmd,
                now_ms: 1,
            },
        );
        input(
            &mut c,
            Input::Command {
                id: CommandId(2),
                cmd: &cmd,
                now_ms: 1,
            },
        );
        let out = input(&mut c, Input::Closed { now_ms: 2 });
        let mut ids: Vec<u32> = out.results.iter().map(|(id, _)| id.0).collect();
        ids.sort_unstable();
        assert_eq!(ids, [1, 2]);
        assert!(out.results.iter().all(
            |(_, o)| matches!(o, CommandOutcome::Err { code, .. } if &**code == "disconnected")
        ));
    }

    /// Quality Q-HUB-1: a registry request pending at a disconnect fails, and after the
    /// reconnect a reply to a reused id reaches its command.
    #[test]
    fn disconnect_fails_a_pending_registry_request() {
        let mut c = connected(0);
        let (ents, _, _) = registry_req(&mut c);
        let out = input(&mut c, Input::Closed { now_ms: 20 });
        assert_eq!(out.entity_list, Some((7, Err("disconnected".into()))));

        input(&mut c, Input::Opened { now_ms: 10_000 });
        text(&mut c, json!({"type":"auth_required"}), 10_000);
        text(
            &mut c,
            json!({"type":"auth_ok","ha_version":"2026.11.0"}),
            10_000,
        );
        let cmd = toggle_cmd();
        let out = input(
            &mut c,
            Input::Command {
                id: CommandId(9),
                cmd: &cmd,
                now_ms: 10_001,
            },
        );
        let ha_id = sent(&out)[0]["id"].as_u64().expect("command id") as u32;
        assert_eq!(ha_id, ents, "the test needs a reused id");
        let out = text(
            &mut c,
            json!({"id":ha_id,"type":"result","success":true,"result":null}),
            10_002,
        );
        assert_eq!(out.results, vec![(CommandId(9), CommandOutcome::Ok)]);
        assert!(out.entity_list.is_none());
    }

    #[test]
    fn pings_every_30s_and_two_missed_pongs_close_socket() {
        let mut c = connected(0);
        assert!(
            input(&mut c, Input::Tick { now_ms: 29_999 })
                .send
                .is_empty()
        );
        let out = input(&mut c, Input::Tick { now_ms: 30_000 });
        let ping = &sent(&out)[0];
        assert_eq!(ping["type"], "ping");
        let out = input(&mut c, Input::Tick { now_ms: 60_000 });
        assert_eq!(sent(&out)[0]["type"], "ping");
        assert!(!out.close_socket);
        let out = input(&mut c, Input::Tick { now_ms: 90_000 });
        assert!(out.close_socket);
    }

    /// Review M2: a socket that never completes the handshake is closed after 10 s.
    #[test]
    fn stuck_authentication_times_out() {
        let mut c = client();
        let mut out = Outputs::default();
        c.start(0, &mut out);
        input(&mut c, Input::Opened { now_ms: 1_000 });
        assert!(!input(&mut c, Input::Tick { now_ms: 10_999 }).close_socket);
        assert!(input(&mut c, Input::Tick { now_ms: 11_000 }).close_socket);
        // a completed handshake is not affected
        let mut c = connected(0);
        assert!(!input(&mut c, Input::Tick { now_ms: 20_000 }).close_socket);
    }

    #[test]
    fn pong_keeps_connection_alive() {
        let mut c = connected(0);
        for k in 1..=5u64 {
            let out = input(&mut c, Input::Tick { now_ms: k * 30_000 });
            let id = sent(&out)[0]["id"].as_u64().unwrap();
            let out = text(&mut c, json!({"id":id,"type":"pong"}), k * 30_000 + 5);
            assert!(!out.close_socket);
        }
    }

    #[test]
    fn tick_before_reconnect_time_does_not_reopen() {
        let mut c = connected(0);
        let out = input(&mut c, Input::Closed { now_ms: 0 });
        let at = out.open_socket_at_ms.unwrap();
        // The I/O layer owns the timer; ticks must not re-request opening.
        assert_eq!(
            input(&mut c, Input::Tick { now_ms: at - 1 }).open_socket_at_ms,
            None
        );
    }

    #[test]
    fn garbage_frame_is_ignored() {
        let mut c = connected(0);
        let mut out = Outputs::default();
        c.handle(
            Input::Text {
                text: "{not json",
                now_ms: 1,
            },
            &mut out,
        );
        assert!(out.send.is_empty() && out.diffs.is_empty() && out.state.is_none());
    }

    #[test]
    fn outputs_clear_resets_everything() {
        let mut c = connected(0);
        let mut out = Outputs::default();
        c.handle(Input::Tick { now_ms: 30_000 }, &mut out);
        out.clear();
        assert!(
            out.send.is_empty()
                && out.state.is_none()
                && !out.close_socket
                && out.open_socket_at_ms.is_none()
        );
    }
}
