//! Lightweight JSON + binary WebSocket endpoint (`/ws/web`) and pre-triangulated
//! geometry API (`/api/web/geometry`, `/api/web/presets`) for the Svelte 5 + WebGL2 web
//! client (ADR 0078).
//!
//! Native clients continue using `/ws` (binary postcard, `PROTOCOL_VERSION = 6`) untouched.
//! `/ws/web` speaks compact JSON text frames for structured messages and raw binary frames
//! for large payloads (artwork RGBA8, camera RGB8, floor-plan assets, backup bundles), and
//! filters `Snapshot` / `EntityDelta` to entities relevant to the current house, dashboards,
//! quick-access list, alerts and media players (with on-demand `subscribe_entities` /
//! `subscribe_all`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use floorlight_house::{
    Floor, House, ObjectKind, OpeningKind, Part, PartRole, PartSpace, Shape, Swing, build_geometry,
    from_ron_str, leaf_parts, object_parts, presets, rooms, shapes, to_ron_string, validate_house,
    wall_chains,
};
use floorlight_protocol::dash::Dashboards;
use floorlight_protocol::profile::{
    DeviceActionKind, DeviceDoKind, DeviceKey, FieldKey, Profile, ProfileEntry, ProfileView,
};
use floorlight_protocol::theme::ThemeSpec;
use floorlight_protocol::{
    Alert, AlertThresholds, AttrValue, Attributes, BackupEntry, BundleDiff, ClientMsg, Command,
    CommandId, CommandOutcome, ConnectionState, DeviceId, DeviceInfo, EntityDiff, EntityInfo,
    EntityRef, EntityState, HaEvent, HaLoginState, HubSettings, ListSource, Notice,
    OptimisticPatch, PROTOCOL_VERSION, Role, SaveOutcome, Secret, SeriesHistory, ServerMsg,
    SunState,
};
use futures_util::{SinkExt, StreamExt};
use glam::{Mat4, Quat, Vec2, Vec3};
use hyper_util::rt::TokioIo;
use serde::Serialize;
use serde_json::{Map, Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role as WsRole, WebSocketConfig};

use super::{
    HubEvent, HubHandle, MAX_FRAME_BYTES, MAX_SAVE_BYTES, RemoteOutlet, Transport, WRITE_TIMEOUT,
    liveness,
};
use crate::fanout::SESSION_QUEUE;

// ---------------------------------------------------------------------------
// Binary frame tags (Server -> Client & Client -> Server)
// ---------------------------------------------------------------------------

const BIN_SC_ARTWORK: u8 = 1;
const BIN_SC_CAMERA: u8 = 2;
const BIN_SC_ASSET: u8 = 3;
const BIN_SC_BUNDLE: u8 = 4;

const BIN_CS_PUT_ASSET: u8 = 1;
const BIN_CS_IMPORT_BUNDLE: u8 = 2;

/// Accepts an authenticated `/ws/web` upgrade and spawns `run_web_session`.
pub(super) fn accept_web_upgrade(
    mut req: Request,
    key: &HeaderValue,
    role: Role,
    device: DeviceId,
    transport: Transport,
    ingress_user: Option<String>,
    hub: HubHandle,
) -> Response {
    let accept = derive_accept_key(key.as_bytes());
    let upgrade = hyper::upgrade::on(&mut req);
    tokio::spawn(async move {
        match upgrade.await {
            Ok(io) => {
                let config = WebSocketConfig::default()
                    .max_message_size(Some(MAX_SAVE_BYTES))
                    .max_frame_size(Some(MAX_SAVE_BYTES));
                let ws = WebSocketStream::from_raw_socket(
                    TokioIo::new(io),
                    WsRole::Server,
                    Some(config),
                )
                .await;
                run_web_session(ws, role, device, transport, ingress_user, hub).await;
            }
            Err(e) => tracing::debug!(error = %e, "WebSocket /ws/web upgrade failed"),
        }
    });
    let mut res = Response::new(Body::empty());
    *res.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    let h = res.headers_mut();
    h.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
    h.insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
    if let Ok(v) = HeaderValue::from_str(&accept) {
        h.insert(header::SEC_WEBSOCKET_ACCEPT, v);
    }
    res
}

// ---------------------------------------------------------------------------
// Entity filter for `/ws/web` sessions
// ---------------------------------------------------------------------------

/// Tracks which entities a web session cares about so initial snapshots and live deltas
/// only carry relevant entities (cutting payload by 80–90% on typical HA instances).
#[derive(Default)]
struct EntityFilter {
    subscribed_all: bool,
    house: HashSet<EntityRef>,
    dashboards: HashSet<EntityRef>,
    quick: HashSet<EntityRef>,
    alerts: HashSet<EntityRef>,
    controls: HashSet<EntityRef>,
    extra: HashSet<EntityRef>,
    /// Full state cache of all entities seen from the hub in this session, so newly
    /// subscribed entities can be pushed immediately without a reconnect.
    all_states: HashMap<EntityRef, EntityState>,
    /// Entities already pushed to the browser.
    sent: HashSet<EntityRef>,
}

impl EntityFilter {
    fn is_always_relevant(e: &EntityRef) -> bool {
        matches!(e.domain(), "media_player" | "sun" | "vacuum" | "tts")
    }

    fn wants(&self, e: &EntityRef) -> bool {
        self.subscribed_all
            || Self::is_always_relevant(e)
            || self.house.contains(e)
            || self.dashboards.contains(e)
            || self.quick.contains(e)
            || self.alerts.contains(e)
            || self.controls.contains(e)
            || self.extra.contains(e)
    }

    fn set_house(&mut self, house: &House) {
        self.house.clear();
        for e in &house.triggers {
            self.house.insert(e.to_ref());
        }
        for p in &house.people {
            self.house.insert(p.entity.to_ref());
            if let Some(area) = &p.area {
                self.house.insert(area.to_ref());
            }
        }
        if let Some(energy) = &house.energy {
            for e in energy.entities() {
                self.house.insert(e.to_ref());
            }
        }
        for floor in &house.floors {
            for wall in &floor.walls {
                for op in &wall.openings {
                    for c in op.contacts() {
                        self.house.insert(c.to_ref());
                    }
                }
            }
            for room in &floor.rooms {
                if let Some(cl) = &room.climate {
                    for e in cl.entities() {
                        self.house.insert(e.to_ref());
                    }
                }
                if let Some(occ) = &room.occupancy {
                    self.house.insert(occ.to_ref());
                }
                if let Some(pwr) = &room.power {
                    self.house.insert(pwr.to_ref());
                }
                for sc in &room.scenes {
                    self.house.insert(sc.to_ref());
                }
            }
            for obj in &floor.objects {
                if let Some(e) = &obj.entity {
                    let r = e.to_ref();
                    // sibling remote.<id> for media players (Apple TV remote)
                    if r.domain() == "media_player"
                        && let Some((_, slug)) = r.id.as_str().split_once('.')
                    {
                        self.house
                            .insert(EntityRef::new(r.source, &format!("remote.{slug}")));
                    }
                    self.house.insert(r);
                }
                if let Some(r) = &obj.remote {
                    self.house.insert(r.to_ref());
                }
                if let Some(p) = &obj.power {
                    self.house.insert(p.to_ref());
                }
                if let Some(m) = &obj.motion {
                    self.house.insert(m.to_ref());
                }
                if let Some(st) = &obj.station {
                    for e in st.entities.iter().chain(&st.shown) {
                        self.house.insert(e.to_ref());
                    }
                }
                if let Some(ap) = &obj.appliance {
                    if let Some(p) = &ap.power {
                        self.house.insert(p.to_ref());
                    }
                    if let Some(r) = &ap.remaining {
                        self.house.insert(r.to_ref());
                    }
                }
                for (tx, ty) in &obj.targets {
                    self.house.insert(tx.to_ref());
                    self.house.insert(ty.to_ref());
                }
            }
            for m in &floor.measurements {
                if let Some(e) = &m.entity {
                    self.house.insert(e.to_ref());
                }
            }
        }
    }

    fn on_snapshot(
        &mut self,
        entities: Vec<(EntityRef, EntityState)>,
    ) -> Vec<(EntityRef, EntityState)> {
        self.all_states.clear();
        self.sent.clear();
        let mut filtered = Vec::new();
        for (id, st) in entities {
            let keep = self.wants(&id);
            if keep {
                self.sent.insert(id.clone());
                filtered.push((id.clone(), st.clone()));
            }
            self.all_states.insert(id, st);
        }
        filtered
    }

    fn on_delta(&mut self, diffs: Vec<EntityDiff>) -> Vec<EntityDiff> {
        let mut out = Vec::new();
        for d in diffs {
            match &d {
                EntityDiff::Add { id, state } => {
                    self.all_states.insert(id.clone(), state.clone());
                    if self.wants(id) {
                        self.sent.insert(id.clone());
                        out.push(d);
                    }
                }
                EntityDiff::Change {
                    id,
                    state,
                    set_attrs,
                    remove_attrs,
                    last_changed,
                    last_updated,
                } => {
                    if let Some(cur) = self.all_states.get_mut(id) {
                        if let Some(s) = state {
                            cur.state = s.clone();
                        }
                        for (k, v) in set_attrs {
                            match cur.attributes.binary_search_by(|(ek, _)| (**ek).cmp(k)) {
                                Ok(i) => cur.attributes[i].1 = v.clone(),
                                Err(i) => cur.attributes.insert(i, (k.clone(), v.clone())),
                            }
                        }
                        if !remove_attrs.is_empty() {
                            cur.attributes.retain(|(k, _)| !remove_attrs.contains(k));
                        }
                        if let Some(lc) = last_changed {
                            cur.last_changed = *lc;
                        }
                        if let Some(lu) = last_updated {
                            cur.last_updated = *lu;
                        }
                    }
                    if self.wants(id) {
                        if self.sent.contains(id) {
                            out.push(d);
                        } else if let Some(full) = self.all_states.get(id) {
                            self.sent.insert(id.clone());
                            out.push(EntityDiff::Add {
                                id: id.clone(),
                                state: full.clone(),
                            });
                        }
                    }
                }
                EntityDiff::Remove { id } => {
                    self.all_states.remove(id);
                    if self.sent.remove(id) {
                        out.push(d);
                    }
                }
            }
        }
        out
    }

    /// Collects newly-wanted entities that are already in `all_states` but have not yet
    /// been sent to the browser.
    fn flush_newly_wanted(&mut self) -> Vec<EntityDiff> {
        let mut diffs = Vec::new();
        for (id, st) in &self.all_states {
            if !self.sent.contains(id) && self.wants(id) {
                self.sent.insert(id.clone());
                diffs.push(EntityDiff::Add {
                    id: id.clone(),
                    state: st.clone(),
                });
            }
        }
        diffs
    }
}

// ---------------------------------------------------------------------------
// JSON conversion helpers
// ---------------------------------------------------------------------------

fn attr_to_json(v: &AttrValue) -> Value {
    match v {
        AttrValue::Null => Value::Null,
        AttrValue::Bool(b) => Value::Bool(*b),
        AttrValue::Num(n) => serde_json::Number::from_f64(*n)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        AttrValue::Str(s) => Value::String(s.to_string()),
        AttrValue::List(l) => Value::Array(l.iter().map(attr_to_json).collect()),
        AttrValue::Map(m) => {
            let mut obj = Map::with_capacity(m.len());
            for (k, val) in m {
                obj.insert(k.to_string(), attr_to_json(val));
            }
            Value::Object(obj)
        }
    }
}

fn attrs_to_json(attrs: &Attributes) -> Value {
    let mut obj = Map::with_capacity(attrs.len());
    for (k, v) in attrs {
        obj.insert(k.to_string(), attr_to_json(v));
    }
    Value::Object(obj)
}

fn json_to_attr(v: &Value, depth: usize) -> Option<AttrValue> {
    if depth > floorlight_protocol::ATTR_MAX_DEPTH {
        return None;
    }
    Some(match v {
        Value::Null => AttrValue::Null,
        Value::Bool(b) => AttrValue::Bool(*b),
        Value::Number(n) => AttrValue::Num(n.as_f64()?),
        Value::String(s) => AttrValue::Str(s.as_str().into()),
        Value::Array(arr) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                out.push(json_to_attr(item, depth + 1)?);
            }
            AttrValue::List(out)
        }
        Value::Object(map) => {
            let mut out: Vec<(Box<str>, AttrValue)> = Vec::with_capacity(map.len());
            for (k, val) in map {
                out.push((k.as_str().into(), json_to_attr(val, depth + 1)?));
            }
            out.sort_by(|a, b| a.0.cmp(&b.0));
            AttrValue::Map(out)
        }
    })
}

fn json_to_attrs(v: &Value) -> Option<Attributes> {
    match v {
        Value::Null => Some(Vec::new()),
        Value::Object(map) => {
            let mut out: Attributes = Vec::with_capacity(map.len());
            for (k, val) in map {
                out.push((k.as_str().into(), json_to_attr(val, 1)?));
            }
            out.sort_by(|a, b| a.0.cmp(&b.0));
            Some(out)
        }
        _ => None,
    }
}

fn entity_state_to_json(st: &EntityState) -> Value {
    json!({
        "state": &*st.state,
        "attributes": attrs_to_json(&st.attributes),
        "last_changed": st.last_changed,
        "last_updated": st.last_updated,
    })
}

fn entity_diff_to_json(d: &EntityDiff) -> Value {
    match d {
        EntityDiff::Add { id, state } => json!({
            "op": "add",
            "id": id.to_stored(),
            "state": entity_state_to_json(state),
        }),
        EntityDiff::Change {
            id,
            state,
            set_attrs,
            remove_attrs,
            last_changed,
            last_updated,
        } => json!({
            "op": "change",
            "id": id.to_stored(),
            "state": state.as_deref(),
            "set_attrs": attrs_to_json(set_attrs),
            "remove_attrs": remove_attrs,
            "last_changed": last_changed,
            "last_updated": last_updated,
        }),
        EntityDiff::Remove { id } => json!({
            "op": "remove",
            "id": id.to_stored(),
        }),
    }
}

fn role_str(r: Role) -> &'static str {
    match r {
        Role::Viewer => "viewer",
        Role::Controller => "controller",
        Role::Admin => "admin",
    }
}

fn parse_role(s: &str) -> Option<Role> {
    match s {
        "viewer" | "Viewer" => Some(Role::Viewer),
        "controller" | "Controller" => Some(Role::Controller),
        "admin" | "Admin" => Some(Role::Admin),
        _ => None,
    }
}

fn device_info_to_json(d: &DeviceInfo) -> Value {
    json!({
        "id": d.id.0,
        "name": d.name,
        "role": role_str(d.role),
        "paired_ms": d.paired_ms,
        "last_seen_ms": d.last_seen_ms,
    })
}

fn conn_state_to_json(c: ConnectionState) -> Value {
    match c {
        ConnectionState::Connecting => json!({ "state": "connecting" }),
        ConnectionState::Connected => json!({ "state": "connected" }),
        ConnectionState::Reconnecting {
            attempt,
            retry_in_ms,
        } => json!({ "state": "reconnecting", "attempt": attempt, "retry_in_ms": retry_in_ms }),
        ConnectionState::AuthFailed => json!({ "state": "auth_failed" }),
        ConnectionState::Disconnected => json!({ "state": "disconnected" }),
        ConnectionState::CertificateChanged => json!({ "state": "certificate_changed" }),
    }
}

fn profile_to_json(p: &Profile) -> Value {
    let mut values = Map::new();
    for (k, v) in &p.values {
        values.insert(k.as_str().to_owned(), Value::String(v.to_string()));
    }
    let mut houses = Map::new();
    for (h, map) in &p.houses {
        let mut hm = Map::new();
        for (k, v) in map {
            hm.insert(k.as_str().to_owned(), Value::String(v.to_string()));
        }
        houses.insert(h.to_string(), Value::Object(hm));
    }
    let locks: Vec<&str> = p.locks.iter().map(|k| k.as_str()).collect();
    json!({ "values": values, "houses": houses, "locks": locks })
}

fn json_to_profile(v: &Value) -> Profile {
    let mut out = Profile::default();
    if let Some(vals) = v.get("values").and_then(Value::as_object) {
        for (k, val) in vals {
            if let (Some(fk), Some(s)) = (FieldKey::parse(k), val.as_str()) {
                out.values.insert(fk, s.into());
            }
        }
    }
    if let Some(houses) = v.get("houses").and_then(Value::as_object) {
        for (house, map) in houses {
            let Some(obj) = map.as_object() else { continue };
            let mut m = BTreeMap::new();
            for (k, val) in obj {
                if let (Some(fk), Some(s)) = (FieldKey::parse(k), val.as_str()) {
                    m.insert(fk, s.into());
                }
            }
            out.houses.insert(house.as_str().into(), m);
        }
    }
    if let Some(locks) = v.get("locks").and_then(Value::as_array) {
        for item in locks {
            if let Some(fk) = item.as_str().and_then(FieldKey::parse) {
                out.locks.insert(fk);
            }
        }
    }
    out
}

fn device_key_to_json(k: DeviceKey) -> Value {
    match k {
        DeviceKey::Paired(id) => json!({ "kind": "paired", "id": id.0 }),
        DeviceKey::Local => json!({ "kind": "local" }),
        DeviceKey::Browser(bytes) => {
            json!({ "kind": "browser", "id": crate::pairing::hex(&bytes) })
        }
    }
}

fn json_to_device_key(v: &Value) -> Option<DeviceKey> {
    let kind = v.get("kind")?.as_str()?;
    match kind {
        "local" => Some(DeviceKey::Local),
        "paired" => Some(DeviceKey::Paired(DeviceId(
            u32::try_from(v.get("id")?.as_u64()?).ok()?,
        ))),
        "browser" => {
            let hex = v.get("id")?.as_str()?;
            parse_hex16(hex).map(DeviceKey::Browser)
        }
        _ => None,
    }
}

fn parse_hex16(hex: &str) -> Option<[u8; 16]> {
    if hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn profile_view_to_json(v: &ProfileView) -> Value {
    json!({
        "own": profile_to_json(&v.own),
        "defaults": profile_to_json(&v.defaults),
        "rev": v.rev,
        "house": v.house,
    })
}

fn profile_entry_to_json(e: &ProfileEntry) -> Value {
    json!({
        "key": device_key_to_json(e.key),
        "name": e.name,
        "kind": match e.kind {
            floorlight_protocol::profile::DeviceKind::App => "app",
            floorlight_protocol::profile::DeviceKind::Browser => "browser",
            floorlight_protocol::profile::DeviceKind::HubDisplay => "hub_display",
        },
        "role": role_str(e.role),
        "online": e.online,
        "last_seen_ms": e.last_seen_ms,
        "first_user": e.first_user,
    })
}

fn notice_to_json(n: &Notice) -> Value {
    let mut args = Map::new();
    for (k, v) in &n.args {
        args.insert(k.to_string(), Value::String(v.to_string()));
    }
    json!({ "key": n.key, "args": args })
}

fn finding_to_json(f: &floorlight_house::Finding) -> Value {
    json!({
        "kind": f.kind.as_str(),
        "problem": f.kind.is_problem(),
        "floor": f.floor.as_str(),
        "walls": f.walls.iter().map(|w| w.as_str()).collect::<Vec<_>>(),
        "nodes": f.nodes.iter().map(|n| n.as_str()).collect::<Vec<_>>(),
        "rooms": f.rooms.iter().map(|r| r.as_str()).collect::<Vec<_>>(),
        "at": f.at,
    })
}

fn hub_settings_to_json(s: &HubSettings) -> Value {
    json!({
        "ha_url": s.ha_url,
        "theme": s.theme,
        "theme_dark": s.theme_dark,
        "theme_light": s.theme_light,
        "port": s.port,
        "web": s.web,
        "has_token": s.has_token,
        "credentials_allowed": s.credentials_allowed,
        "house": s.house,
        "houses": s.houses,
        "alerts": {
            "open_min": s.alerts.open_min,
            "unavailable_min": s.alerts.unavailable_min,
            "battery_pct": s.alerts.battery_pct,
        },
        "quick": s.quick.iter().map(EntityRef::to_stored).collect::<Vec<_>>(),
        "addon": s.addon,
        "tts_engine": s.tts_engine,
        "tts_language": s.tts_language,
        "tts_voices": s.tts_voices,
    })
}

fn json_to_hub_settings(v: &Value) -> Option<HubSettings> {
    let alerts_v = v.get("alerts");
    let alerts = AlertThresholds {
        open_min: alerts_v
            .and_then(|a| a.get("open_min"))
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(AlertThresholds::default().open_min),
        unavailable_min: alerts_v
            .and_then(|a| a.get("unavailable_min"))
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(AlertThresholds::default().unavailable_min),
        battery_pct: alerts_v
            .and_then(|a| a.get("battery_pct"))
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(AlertThresholds::default().battery_pct),
    };
    let quick = v
        .get("quick")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_str().and_then(EntityRef::from_stored))
                .collect()
        })
        .unwrap_or_default();
    Some(HubSettings {
        ha_url: v.get("ha_url").and_then(Value::as_str).map(Into::into),
        theme: v.get("theme").and_then(Value::as_str).map(Into::into),
        theme_dark: v.get("theme_dark").and_then(Value::as_str).map(Into::into),
        theme_light: v.get("theme_light").and_then(Value::as_str).map(Into::into),
        port: v
            .get("port")
            .and_then(Value::as_u64)
            .and_then(|n| u16::try_from(n).ok())
            .unwrap_or(super::HUB_PORT),
        web: v.get("web").and_then(Value::as_bool).unwrap_or(true),
        has_token: false,
        credentials_allowed: false,
        house: None,
        houses: Vec::new(),
        alerts,
        quick,
        addon: false,
        tts_engine: v.get("tts_engine").and_then(Value::as_str).map(Into::into),
        tts_language: v
            .get("tts_language")
            .and_then(Value::as_str)
            .map(Into::into),
        tts_voices: Vec::new(),
    })
}

fn dashboards_to_json(d: &Dashboards) -> Value {
    let servers: Vec<Value> = d
        .servers
        .iter()
        .map(|s| {
            let tiles: Vec<Value> = s
                .tiles
                .iter()
                .map(|t| {
                    json!({
                        "metric": t.metric,
                        "label": t.label,
                        "entities": t.entities.iter().map(EntityRef::to_stored).collect::<Vec<_>>(),
                        "warn": t.warn,
                        "crit": t.crit,
                    })
                })
                .collect();
            json!({ "id": s.id, "name": s.name, "tiles": tiles })
        })
        .collect();
    json!({ "servers": servers })
}

fn json_to_dashboards(v: &Value) -> Option<Dashboards> {
    let arr = v.get("servers")?.as_array()?;
    let mut servers = Vec::with_capacity(arr.len());
    for sv in arr {
        let id = sv.get("id")?.as_str()?.into();
        let name = sv.get("name")?.as_str()?.into();
        let mut tiles = Vec::new();
        if let Some(tarr) = sv.get("tiles").and_then(Value::as_array) {
            for tv in tarr {
                let metric = serde_json::from_value(tv.get("metric")?.clone()).ok()?;
                let label = tv.get("label").and_then(Value::as_str).map(Into::into);
                let entities = tv
                    .get("entities")
                    .and_then(Value::as_array)
                    .map(|ea| {
                        ea.iter()
                            .filter_map(|x| x.as_str().and_then(EntityRef::from_stored))
                            .collect()
                    })
                    .unwrap_or_default();
                let warn = tv.get("warn").and_then(Value::as_f64).map(|x| x as f32);
                let crit = tv.get("crit").and_then(Value::as_f64).map(|x| x as f32);
                tiles.push(floorlight_protocol::dash::Tile {
                    metric,
                    label,
                    entities,
                    warn,
                    crit,
                });
            }
        }
        servers.push(floorlight_protocol::dash::ServerDash { id, name, tiles });
    }
    Some(Dashboards { servers })
}

fn history_to_json(series: &[SeriesHistory]) -> Value {
    let list: Vec<Value> = series
        .iter()
        .map(|s| {
            let buckets: Vec<Value> = s
                .buckets
                .iter()
                .map(|b| {
                    if b[1].is_finite() {
                        json!([round3(b[0]), round3(b[1]), round3(b[2])])
                    } else {
                        Value::Null
                    }
                })
                .collect();
            json!({
                "id": s.id.to_stored(),
                "end_minute": s.end_minute,
                "buckets": buckets,
            })
        })
        .collect();
    json!({ "type": "history", "series": list })
}

fn alert_to_json(a: &Alert) -> Value {
    json!({
        "key": a.key,
        "severity": match a.severity {
            floorlight_protocol::AlertSeverity::Notice => "notice",
            floorlight_protocol::AlertSeverity::Warning => "warning",
            floorlight_protocol::AlertSeverity::Critical => "critical",
        },
        "rule": match a.rule {
            floorlight_protocol::AlertRule::Open => "open",
            floorlight_protocol::AlertRule::Threshold => "threshold",
            floorlight_protocol::AlertRule::Unavailable => "unavailable",
            floorlight_protocol::AlertRule::Battery => "battery",
        },
        "entity": a.entity.to_stored(),
        "object": a.object,
        "server": a.server,
        "since_ms": a.since_ms,
        "value": a.value,
    })
}

fn entity_info_to_json(e: &EntityInfo) -> Value {
    json!({
        "id": e.id.to_stored(),
        "name": e.name,
        "device": e.device,
        "device_id": e.device_id,
        "platform": e.platform,
        "category": e.category,
        "hidden": e.hidden,
        "area": e.area,
    })
}

fn theme_spec_to_json(spec: &ThemeSpec) -> Value {
    serde_json::to_value(spec).unwrap_or(Value::Null)
}

fn sun_to_json(s: Option<SunState>) -> Value {
    match s {
        Some(sun) => json!({
            "azimuth_deg": sun.azimuth_deg,
            "elevation_deg": sun.elevation_deg,
            "day": sun.day,
        }),
        None => Value::Null,
    }
}

fn backup_to_json(b: &BackupEntry) -> Value {
    json!({
        "name": b.name,
        "unix_ms": b.unix_ms,
        "kind": match b.kind {
            floorlight_protocol::BackupKind::Rolling => "rolling",
            floorlight_protocol::BackupKind::Daily => "daily",
            floorlight_protocol::BackupKind::Migration => "migration",
        },
        "bytes": b.bytes,
    })
}

fn bundle_diff_to_json(d: &BundleDiff) -> Value {
    json!({
        "houses_new": d.houses_new,
        "themes_new": d.themes_new,
        "themes_kept": d.themes_kept,
        "config_changes": d.config_changes,
        "has_credentials": d.has_credentials,
        "app_version": d.app_version,
    })
}

fn ha_event_to_json(e: &HaEvent) -> Value {
    json!({
        "type": "ha_event",
        "event_type": e.event_type,
        "time_s": e.time_s,
        "data": attr_to_json(&e.data),
    })
}

/// Encodes one outgoing `ServerMsg` into zero, one, or two WebSocket messages (updating the
/// session's [`EntityFilter`] along the way).
fn encode_web_server_msg(msg: ServerMsg, filter: &mut EntityFilter) -> Vec<Message> {
    let mut frames = Vec::with_capacity(2);
    let push_json = |frames: &mut Vec<Message>, v: Value| {
        if let Ok(text) = serde_json::to_string(&v) {
            frames.push(Message::Text(text.into()));
        }
    };

    match msg {
        ServerMsg::Hello { version, error } => {
            push_json(
                &mut frames,
                json!({ "type": "hello", "version": version, "error": error }),
            );
        }
        ServerMsg::Welcome {
            role,
            house_rev,
            device,
        } => {
            push_json(
                &mut frames,
                json!({
                    "type": "welcome",
                    "role": role_str(role),
                    "house_rev": house_rev,
                    "device": device.as_ref().map(device_info_to_json),
                }),
            );
        }
        ServerMsg::HubInfo { version } => {
            push_json(
                &mut frames,
                json!({ "type": "hub_info", "version": version }),
            );
        }
        ServerMsg::ConnectionState(cs) => {
            push_json(
                &mut frames,
                json!({ "type": "connection_state", "status": conn_state_to_json(cs) }),
            );
        }
        ServerMsg::HubLink(cs) => {
            push_json(
                &mut frames,
                json!({ "type": "hub_link", "status": conn_state_to_json(cs) }),
            );
        }
        ServerMsg::HaInfo {
            version,
            entity_count,
        } => {
            push_json(
                &mut frames,
                json!({ "type": "ha_info", "version": version, "entity_count": entity_count }),
            );
        }
        ServerMsg::House { rev, doc } => match from_ron_str(&doc) {
            Ok(house) => {
                filter.set_house(&house);
                let findings: Vec<Value> =
                    validate_house(&house).iter().map(finding_to_json).collect();
                let house_val = serde_json::to_value(&house).unwrap_or(Value::Null);
                push_json(
                    &mut frames,
                    json!({
                        "type": "house",
                        "rev": rev,
                        "house": house_val,
                        "findings": findings,
                    }),
                );
                let newly = filter.flush_newly_wanted();
                if !newly.is_empty() {
                    let changes: Vec<Value> = newly.iter().map(entity_diff_to_json).collect();
                    push_json(
                        &mut frames,
                        json!({ "type": "entity_delta", "changes": changes }),
                    );
                }
            }
            Err(e) => {
                push_json(
                    &mut frames,
                    json!({ "type": "house_error", "rev": rev, "message": e.to_string() }),
                );
            }
        },
        ServerMsg::HouseRevision { rev } => {
            push_json(&mut frames, json!({ "type": "house_revision", "rev": rev }));
        }
        ServerMsg::SaveResult {
            base_revision,
            outcome,
        } => {
            let out = match outcome {
                SaveOutcome::Saved { rev } => json!({ "status": "saved", "rev": rev }),
                SaveOutcome::Conflict { current } => {
                    json!({ "status": "conflict", "current": current })
                }
                SaveOutcome::Invalid { message } => {
                    json!({ "status": "invalid", "message": message })
                }
                SaveOutcome::Failed { message } => {
                    json!({ "status": "failed", "message": message })
                }
            };
            push_json(
                &mut frames,
                json!({ "type": "save_result", "base_revision": base_revision, "outcome": out }),
            );
        }
        ServerMsg::Snapshot { entities } => {
            let kept = filter.on_snapshot(entities);
            let mut map = Map::with_capacity(kept.len());
            for (id, st) in kept {
                map.insert(id.to_stored(), entity_state_to_json(&st));
            }
            push_json(
                &mut frames,
                json!({
                    "type": "snapshot",
                    "entities": map,
                    "total_count": filter.all_states.len(),
                }),
            );
        }
        ServerMsg::EntityDelta(diffs) => {
            let kept = filter.on_delta(diffs);
            if !kept.is_empty() {
                let changes: Vec<Value> = kept.iter().map(entity_diff_to_json).collect();
                push_json(
                    &mut frames,
                    json!({ "type": "entity_delta", "changes": changes }),
                );
            }
        }
        ServerMsg::CommandResult { id, outcome } => {
            let v = match outcome {
                CommandOutcome::Ok => json!({ "type": "command_result", "id": id.0, "ok": true }),
                CommandOutcome::Err { code, message } => json!({
                    "type": "command_result",
                    "id": id.0,
                    "ok": false,
                    "code": code,
                    "message": message,
                }),
            };
            push_json(&mut frames, v);
        }
        ServerMsg::EntityList {
            req,
            source,
            entities,
        } => {
            push_json(
                &mut frames,
                json!({
                    "type": "entity_list",
                    "req": req,
                    "source": match source {
                        ListSource::Registry => "registry",
                        ListSource::States => "states",
                    },
                    "entities": entities.iter().map(entity_info_to_json).collect::<Vec<_>>(),
                }),
            );
        }
        ServerMsg::HubSettings(s) => {
            push_json(
                &mut frames,
                json!({ "type": "hub_settings", "settings": hub_settings_to_json(&s) }),
            );
        }
        ServerMsg::CredentialsResult { ok, error } => {
            push_json(
                &mut frames,
                json!({ "type": "credentials_result", "ok": ok, "error": error }),
            );
        }
        ServerMsg::Devices(list) => {
            push_json(
                &mut frames,
                json!({
                    "type": "devices",
                    "devices": list.iter().map(device_info_to_json).collect::<Vec<_>>(),
                }),
            );
        }
        ServerMsg::PairCode {
            code,
            role,
            expires_ms,
            fingerprint,
        } => {
            push_json(
                &mut frames,
                json!({
                    "type": "pair_code",
                    "code": code,
                    "role": role_str(role),
                    "expires_ms": expires_ms,
                    "fingerprint": fingerprint.map(|fp| crate::pairing::hex(&fp)),
                }),
            );
        }
        ServerMsg::Heartbeat => {
            push_json(&mut frames, json!({ "type": "heartbeat" }));
        }
        ServerMsg::History(series) => {
            push_json(&mut frames, history_to_json(&series));
        }
        ServerMsg::HaEvent(ev) => {
            push_json(&mut frames, ha_event_to_json(&ev));
        }
        ServerMsg::Dashboards(dash) => {
            filter.dashboards = dash.entities().into_iter().collect();
            push_json(
                &mut frames,
                json!({ "type": "dashboards", "dashboards": dashboards_to_json(&dash) }),
            );
            let newly = filter.flush_newly_wanted();
            if !newly.is_empty() {
                let changes: Vec<Value> = newly.iter().map(entity_diff_to_json).collect();
                push_json(
                    &mut frames,
                    json!({ "type": "entity_delta", "changes": changes }),
                );
            }
        }
        ServerMsg::Sun(sun) => {
            push_json(
                &mut frames,
                json!({ "type": "sun", "sun": sun_to_json(sun) }),
            );
        }
        ServerMsg::Theme(spec) => {
            push_json(
                &mut frames,
                json!({ "type": "theme", "spec": theme_spec_to_json(&spec) }),
            );
        }
        ServerMsg::Refused { what } => {
            push_json(&mut frames, json!({ "type": "refused", "what": what }));
        }
        ServerMsg::ThemeImported { ok, error } => {
            push_json(
                &mut frames,
                json!({ "type": "theme_imported", "ok": ok, "error": error.as_ref().map(notice_to_json) }),
            );
        }
        ServerMsg::BundlePreview(diff) => {
            push_json(
                &mut frames,
                json!({ "type": "bundle_preview", "diff": bundle_diff_to_json(&diff) }),
            );
        }
        ServerMsg::BundleApplied { ok, notes } => {
            push_json(
                &mut frames,
                json!({
                    "type": "bundle_applied",
                    "ok": ok,
                    "notes": notes.iter().map(notice_to_json).collect::<Vec<_>>(),
                }),
            );
        }
        ServerMsg::Backups(list) => {
            push_json(
                &mut frames,
                json!({
                    "type": "backups",
                    "backups": list.iter().map(backup_to_json).collect::<Vec<_>>(),
                }),
            );
        }
        ServerMsg::HaLoginState(st) => {
            let state = match st {
                HaLoginState::NeedMfa { module } => {
                    json!({ "state": "need_mfa", "module": module })
                }
                HaLoginState::Done => json!({ "state": "done" }),
                HaLoginState::Failed { code } => json!({ "state": "failed", "code": code }),
            };
            push_json(
                &mut frames,
                json!({ "type": "ha_login_state", "status": state }),
            );
        }
        ServerMsg::RestoreFailed(n) => {
            push_json(
                &mut frames,
                json!({ "type": "restore_failed", "notice": notice_to_json(&n) }),
            );
        }
        ServerMsg::HouseRefused(n) => {
            push_json(
                &mut frames,
                json!({ "type": "house_refused", "notice": notice_to_json(&n) }),
            );
        }
        ServerMsg::Alerts(list) => {
            filter.alerts = list.iter().map(|a| a.entity.clone()).collect();
            push_json(
                &mut frames,
                json!({
                    "type": "alerts",
                    "alerts": list.iter().map(alert_to_json).collect::<Vec<_>>(),
                }),
            );
            let newly = filter.flush_newly_wanted();
            if !newly.is_empty() {
                let changes: Vec<Value> = newly.iter().map(entity_diff_to_json).collect();
                push_json(
                    &mut frames,
                    json!({ "type": "entity_delta", "changes": changes }),
                );
            }
        }
        ServerMsg::QuickList(list) => {
            filter.quick = list.iter().cloned().collect();
            push_json(
                &mut frames,
                json!({
                    "type": "quick_list",
                    "entities": list.iter().map(EntityRef::to_stored).collect::<Vec<_>>(),
                }),
            );
            let newly = filter.flush_newly_wanted();
            if !newly.is_empty() {
                let changes: Vec<Value> = newly.iter().map(entity_diff_to_json).collect();
                push_json(
                    &mut frames,
                    json!({ "type": "entity_delta", "changes": changes }),
                );
            }
        }
        ServerMsg::DeviceControls { of, controls } => {
            for c in &controls {
                filter.controls.insert(c.clone());
            }
            push_json(
                &mut frames,
                json!({
                    "type": "device_controls",
                    "of": of.to_stored(),
                    "controls": controls.iter().map(EntityRef::to_stored).collect::<Vec<_>>(),
                }),
            );
            let newly = filter.flush_newly_wanted();
            if !newly.is_empty() {
                let changes: Vec<Value> = newly.iter().map(entity_diff_to_json).collect();
                push_json(
                    &mut frames,
                    json!({ "type": "entity_delta", "changes": changes }),
                );
            }
        }
        ServerMsg::Profile { key, mine, view } => {
            push_json(
                &mut frames,
                json!({
                    "type": "profile",
                    "key": key.map(device_key_to_json),
                    "mine": mine,
                    "view": profile_view_to_json(&view),
                }),
            );
        }
        ServerMsg::Profiles(list) => {
            push_json(
                &mut frames,
                json!({
                    "type": "profiles",
                    "profiles": list.iter().map(profile_entry_to_json).collect::<Vec<_>>(),
                }),
            );
        }
        ServerMsg::DeviceDo(kind) => {
            push_json(
                &mut frames,
                json!({
                    "type": "device_do",
                    "kind": match kind {
                        DeviceDoKind::Reload => "reload",
                        DeviceDoKind::Identify => "identify",
                    },
                }),
            );
        }
        ServerMsg::ProfileConflict => {
            push_json(&mut frames, json!({ "type": "profile_conflict" }));
        }
        ServerMsg::TestAnnounceResult { error } => {
            push_json(
                &mut frames,
                json!({ "type": "test_announce_result", "error": error }),
            );
        }
        ServerMsg::AssetStored { req, result } => {
            let res = match result {
                Ok((id, px)) => json!({ "ok": true, "id": id, "px": [px.0, px.1] }),
                Err(n) => json!({ "ok": false, "error": notice_to_json(&n) }),
            };
            push_json(
                &mut frames,
                json!({ "type": "asset_stored", "req": req, "result": res }),
            );
        }
        // Binary frames for raw media / bundle bytes
        ServerMsg::Artwork {
            entity,
            key,
            size,
            rgba,
        } => {
            let ent = entity.to_stored();
            let ent_b = ent.as_bytes();
            let mut buf = Vec::with_capacity(1 + 8 + 2 + 2 + 2 + ent_b.len() + rgba.len());
            buf.push(BIN_SC_ARTWORK);
            buf.extend_from_slice(&key.to_be_bytes());
            buf.extend_from_slice(&size.0.to_be_bytes());
            buf.extend_from_slice(&size.1.to_be_bytes());
            buf.extend_from_slice(&(ent_b.len() as u16).to_be_bytes());
            buf.extend_from_slice(ent_b);
            buf.extend_from_slice(&rgba);
            frames.push(Message::Binary(buf.into()));
        }
        ServerMsg::CameraSnapshot {
            entity,
            size,
            rgb,
            taken_ms,
        } => {
            let ent = entity.to_stored();
            let ent_b = ent.as_bytes();
            let mut buf = Vec::with_capacity(1 + 8 + 2 + 2 + 2 + ent_b.len() + rgb.len());
            buf.push(BIN_SC_CAMERA);
            buf.extend_from_slice(&taken_ms.to_be_bytes());
            buf.extend_from_slice(&size.0.to_be_bytes());
            buf.extend_from_slice(&size.1.to_be_bytes());
            buf.extend_from_slice(&(ent_b.len() as u16).to_be_bytes());
            buf.extend_from_slice(ent_b);
            buf.extend_from_slice(&rgb);
            frames.push(Message::Binary(buf.into()));
        }
        ServerMsg::Asset { id, px, luma } => {
            let id_b = id.as_bytes();
            let mut buf = Vec::with_capacity(1 + 4 + 4 + 2 + id_b.len() + luma.len());
            buf.push(BIN_SC_ASSET);
            buf.extend_from_slice(&px.0.to_be_bytes());
            buf.extend_from_slice(&px.1.to_be_bytes());
            buf.extend_from_slice(&(id_b.len() as u16).to_be_bytes());
            buf.extend_from_slice(id_b);
            buf.extend_from_slice(&luma);
            frames.push(Message::Binary(buf.into()));
        }
        ServerMsg::Bundle { name, bytes } => {
            let name_b = name.as_bytes();
            let mut buf = Vec::with_capacity(1 + 2 + name_b.len() + bytes.len());
            buf.push(BIN_SC_BUNDLE);
            buf.extend_from_slice(&(name_b.len() as u16).to_be_bytes());
            buf.extend_from_slice(name_b);
            buf.extend_from_slice(&bytes);
            frames.push(Message::Binary(buf.into()));
        }
    }
    frames
}

/// What a client JSON frame turned into.
enum WebClientAction {
    /// Forward to the core hub loop.
    Hub(ClientMsg),
    /// Handle directly in the web session (e.g., entity subscriptions or live validation).
    Local(LocalWebCommand),
}

enum LocalWebCommand {
    SubscribeAll,
    SubscribeEntities(Vec<EntityRef>),
    ValidateHouse(Value),
}

/// Decodes a JSON text frame from `/ws/web`. Returns `Err` for malformed or oversized frames.
fn decode_web_text_frame(text: &str) -> Result<WebClientAction, &'static str> {
    let v: Value = serde_json::from_str(text).map_err(|_| "invalid json")?;
    let ty = v
        .get("type")
        .and_then(Value::as_str)
        .ok_or("missing type")?;
    let is_large_ok = matches!(ty, "save_house" | "save_house_json" | "validate_house");
    if text.len() > MAX_FRAME_BYTES && !is_large_ok {
        return Err("frame too large");
    }
    let msg = match ty {
        "hello" => ClientMsg::Hello {
            version: v
                .get("version")
                .and_then(Value::as_u64)
                .and_then(|n| u16::try_from(n).ok())
                .unwrap_or(PROTOCOL_VERSION),
        },
        "subscribe_all" => return Ok(WebClientAction::Local(LocalWebCommand::SubscribeAll)),
        "subscribe_entities" => {
            let list = v
                .get("entities")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().and_then(EntityRef::from_stored))
                        .collect()
                })
                .unwrap_or_default();
            return Ok(WebClientAction::Local(LocalWebCommand::SubscribeEntities(
                list,
            )));
        }
        "validate_house" => {
            let house_v = v.get("house").cloned().unwrap_or(Value::Null);
            return Ok(WebClientAction::Local(LocalWebCommand::ValidateHouse(
                house_v,
            )));
        }
        "command" => {
            let id = CommandId(
                v.get("id")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or("missing command id")?,
            );
            let domain = v
                .get("domain")
                .and_then(Value::as_str)
                .ok_or("missing domain")?
                .into();
            let service = v
                .get("service")
                .and_then(Value::as_str)
                .ok_or("missing service")?
                .into();
            let target = v
                .get("target")
                .and_then(Value::as_str)
                .and_then(EntityRef::from_stored)
                .ok_or("invalid target")?;
            let data = match v.get("data") {
                None => Vec::new(),
                Some(dv) => json_to_attrs(dv).ok_or("invalid data")?,
            };
            let optimistic = v.get("optimistic").and_then(|o| {
                if o.is_null() {
                    return None;
                }
                let state = o.get("state").and_then(Value::as_str).map(Into::into);
                let set_attrs = o
                    .get("set_attrs")
                    .and_then(json_to_attrs)
                    .unwrap_or_default();
                Some(OptimisticPatch { state, set_attrs })
            });
            ClientMsg::Command {
                id,
                cmd: Command::CallService {
                    domain,
                    service,
                    target,
                    data,
                    optimistic,
                },
            }
        }
        "save_house" => ClientMsg::SaveHouse {
            base_revision: v
                .get("base_revision")
                .and_then(Value::as_u64)
                .ok_or("missing base_revision")?,
            doc: v
                .get("doc")
                .and_then(Value::as_str)
                .ok_or("missing doc")?
                .into(),
        },
        "save_house_json" => {
            let base_revision = v
                .get("base_revision")
                .and_then(Value::as_u64)
                .ok_or("missing base_revision")?;
            let house_val = v.get("house").cloned().ok_or("missing house")?;
            let house: House =
                serde_json::from_value(house_val).map_err(|_| "invalid house json")?;
            let doc = to_ron_string(&house).into_boxed_str();
            ClientMsg::SaveHouse { base_revision, doc }
        }
        "list_entities" => ClientMsg::ListEntities {
            req: v
                .get("req")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(1),
        },
        "get_house" => ClientMsg::GetHouse,
        "get_hub_settings" => ClientMsg::GetHubSettings,
        "set_hub_settings" => ClientMsg::SetHubSettings(
            json_to_hub_settings(v.get("settings").ok_or("missing settings")?)
                .ok_or("invalid settings")?,
        ),
        "set_ha_credentials" => ClientMsg::SetHaCredentials {
            url: v
                .get("url")
                .and_then(Value::as_str)
                .ok_or("missing url")?
                .into(),
            token: Secret(
                v.get("token")
                    .and_then(Value::as_str)
                    .ok_or("missing token")?
                    .into(),
            ),
        },
        "list_devices" => ClientMsg::ListDevices,
        "revoke_device" => ClientMsg::RevokeDevice {
            id: DeviceId(
                v.get("id")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or("missing device id")?,
            ),
        },
        "issue_code" => ClientMsg::IssueCode {
            role: v
                .get("role")
                .and_then(Value::as_str)
                .and_then(parse_role)
                .ok_or("invalid role")?,
        },
        "get_history" => {
            let entities = v
                .get("entities")
                .and_then(Value::as_array)
                .ok_or("missing entities")?
                .iter()
                .filter_map(|x| x.as_str().and_then(EntityRef::from_stored))
                .collect();
            ClientMsg::GetHistory { entities }
        }
        "get_artwork" => ClientMsg::GetArtwork {
            entity: v
                .get("entity")
                .and_then(Value::as_str)
                .and_then(EntityRef::from_stored)
                .ok_or("invalid entity")?,
        },
        "set_dashboards" => ClientMsg::SetDashboards(
            json_to_dashboards(v.get("dashboards").ok_or("missing dashboards")?)
                .ok_or("invalid dashboards")?,
        ),
        "import_theme" => ClientMsg::ImportTheme {
            file_name: v
                .get("file_name")
                .and_then(Value::as_str)
                .ok_or("missing file_name")?
                .into(),
            text: v
                .get("text")
                .and_then(Value::as_str)
                .ok_or("missing text")?
                .into(),
        },
        "export_bundle" => ClientMsg::ExportBundle {
            with_secrets: v
                .get("with_secrets")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        },
        "list_backups" => ClientMsg::ListBackups,
        "restore_backup" => ClientMsg::RestoreBackup {
            name: v
                .get("name")
                .and_then(Value::as_str)
                .ok_or("missing name")?
                .into(),
        },
        "ha_login" => ClientMsg::HaLogin {
            url: v
                .get("url")
                .and_then(Value::as_str)
                .ok_or("missing url")?
                .into(),
            username: v
                .get("username")
                .and_then(Value::as_str)
                .ok_or("missing username")?
                .into(),
            password: Secret(
                v.get("password")
                    .and_then(Value::as_str)
                    .ok_or("missing password")?
                    .into(),
            ),
        },
        "ha_login_mfa" => ClientMsg::HaLoginMfa {
            code: Secret(
                v.get("code")
                    .and_then(Value::as_str)
                    .ok_or("missing code")?
                    .into(),
            ),
        },
        "ha_login_cancel" => ClientMsg::HaLoginCancel,
        "select_house" => ClientMsg::SelectHouse {
            stem: v
                .get("stem")
                .and_then(Value::as_str)
                .ok_or("missing stem")?
                .into(),
        },
        "get_device_controls" => ClientMsg::GetDeviceControls {
            of: v
                .get("of")
                .and_then(Value::as_str)
                .and_then(EntityRef::from_stored)
                .ok_or("invalid entity")?,
        },
        "identify" => {
            let hex = v
                .get("browser")
                .and_then(Value::as_str)
                .ok_or("missing browser id")?;
            let browser = parse_hex16(hex).ok_or("invalid browser id")?;
            let agent = v
                .get("agent")
                .and_then(Value::as_str)
                .unwrap_or("Browser")
                .chars()
                .take(128)
                .collect::<String>()
                .into_boxed_str();
            ClientMsg::Identify { browser, agent }
        }
        "get_profile" => {
            let target = match v.get("target") {
                None | Some(Value::Null) => None,
                Some(t) => Some(json_to_device_key(t).ok_or("invalid target")?),
            };
            ClientMsg::GetProfile { target }
        }
        "set_profile" => {
            let target = match v.get("target") {
                None | Some(Value::Null) => None,
                Some(t) => Some(json_to_device_key(t).ok_or("invalid target")?),
            };
            let house = v
                .get("house")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into();
            let own = json_to_profile(v.get("own").ok_or("missing own")?);
            let base_rev = v.get("base_rev").and_then(Value::as_u64).unwrap_or(0);
            ClientMsg::SetProfile {
                target,
                house,
                own,
                base_rev,
            }
        }
        "set_defaults" => {
            ClientMsg::SetDefaults(json_to_profile(v.get("profile").ok_or("missing profile")?))
        }
        "set_locks" => {
            let target = json_to_device_key(v.get("target").ok_or("missing target")?)
                .ok_or("invalid target")?;
            let mut locks = BTreeSet::new();
            if let Some(arr) = v.get("locks").and_then(Value::as_array) {
                for item in arr {
                    if let Some(fk) = item.as_str().and_then(FieldKey::parse) {
                        locks.insert(fk);
                    }
                }
            }
            ClientMsg::SetLocks { target, locks }
        }
        "list_profiles" => ClientMsg::ListProfiles,
        "device_action" => {
            let target = json_to_device_key(v.get("target").ok_or("missing target")?)
                .ok_or("invalid target")?;
            let act = v.get("action").ok_or("missing action")?;
            let kind = act
                .get("kind")
                .and_then(Value::as_str)
                .ok_or("missing kind")?;
            let action = match kind {
                "reload" => DeviceActionKind::Reload,
                "identify" => DeviceActionKind::Identify,
                "reset" => DeviceActionKind::Reset,
                "remove" => DeviceActionKind::Remove,
                "rename" => DeviceActionKind::Rename(
                    act.get("name")
                        .and_then(Value::as_str)
                        .ok_or("missing name")?
                        .into(),
                ),
                "copy_from" => DeviceActionKind::CopyFrom(
                    json_to_device_key(act.get("from").ok_or("missing from")?)
                        .ok_or("invalid from")?,
                ),
                _ => return Err("unknown device action"),
            };
            ClientMsg::DeviceAction { target, action }
        }
        "test_announce" => ClientMsg::TestAnnounce,
        "get_camera_snapshot" => ClientMsg::GetCameraSnapshot {
            entity: v
                .get("entity")
                .and_then(Value::as_str)
                .and_then(EntityRef::from_stored)
                .ok_or("invalid entity")?,
        },
        "get_asset" => ClientMsg::GetAsset {
            id: v
                .get("id")
                .and_then(Value::as_str)
                .ok_or("missing id")?
                .into(),
        },
        _ => return Err("unknown message type"),
    };
    Ok(WebClientAction::Hub(msg))
}

/// Decodes a binary upload frame from `/ws/web` (`PutAsset` or `ImportBundle`).
fn decode_web_binary_frame(bytes: &[u8]) -> Result<ClientMsg, &'static str> {
    if bytes.is_empty() || bytes.len() > MAX_SAVE_BYTES {
        return Err("invalid binary frame length");
    }
    match bytes[0] {
        BIN_CS_PUT_ASSET => {
            if bytes.len() < 7 {
                return Err("truncated put_asset header");
            }
            let req = u32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
            let name_len = u16::from_be_bytes([bytes[5], bytes[6]]) as usize;
            if bytes.len() < 7 + name_len {
                return Err("truncated put_asset name");
            }
            let name = std::str::from_utf8(&bytes[7..7 + name_len])
                .map_err(|_| "invalid utf8 name")?
                .into();
            let payload = bytes[7 + name_len..].to_vec();
            Ok(ClientMsg::PutAsset {
                req,
                name,
                bytes: payload,
            })
        }
        BIN_CS_IMPORT_BUNDLE => {
            if bytes.len() < 2 {
                return Err("truncated import_bundle header");
            }
            let flags = bytes[1];
            let with_secrets = (flags & 1) != 0;
            let apply = (flags & 2) != 0;
            Ok(ClientMsg::ImportBundle {
                bytes: bytes[2..].to_vec(),
                with_secrets,
                apply,
            })
        }
        _ => Err("unknown binary upload tag"),
    }
}

/// Runs one `/ws/web` session until either side closes or times out.
async fn run_web_session<S>(
    ws: WebSocketStream<S>,
    role: Role,
    device: DeviceId,
    transport: Transport,
    ingress_user: Option<String>,
    hub: HubHandle,
) where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let (out_tx, mut out_rx) = mpsc::channel(SESSION_QUEUE);
    let (local_tx, mut local_rx) = mpsc::channel::<LocalWebCommand>(32);
    let (reply, id) = oneshot::channel();
    let open = HubEvent::Open {
        role,
        device,
        transport,
        ingress_user,
        outlet: RemoteOutlet(out_tx),
        reply,
    };
    if hub.tx.send(open).await.is_err() {
        return;
    }
    let Ok(session) = id.await else { return };
    let (mut sink, mut stream) = ws.split();
    let (heartbeat, read_timeout) = liveness();

    let writer = async {
        let mut filter = EntityFilter::default();
        let mut beat = tokio::time::interval(heartbeat);
        beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        beat.tick().await;
        let heartbeat_text: tokio_tungstenite::tungstenite::Utf8Bytes =
            "{\"type\":\"heartbeat\"}".into();
        loop {
            let frames: Vec<Message> = tokio::select! {
                msg = out_rx.recv() => match msg {
                    Some(msg) => encode_web_server_msg(msg, &mut filter),
                    None => break,
                },
                local = local_rx.recv() => match local {
                    Some(LocalWebCommand::SubscribeAll) => {
                        filter.subscribed_all = true;
                        let newly = filter.flush_newly_wanted();
                        if newly.is_empty() {
                            Vec::new()
                        } else {
                            let changes: Vec<Value> = newly.iter().map(entity_diff_to_json).collect();
                            vec![Message::Text(json!({ "type": "entity_delta", "changes": changes }).to_string().into())]
                        }
                    }
                    Some(LocalWebCommand::SubscribeEntities(list)) => {
                        for e in list {
                            filter.extra.insert(e);
                        }
                        let newly = filter.flush_newly_wanted();
                        if newly.is_empty() {
                            Vec::new()
                        } else {
                            let changes: Vec<Value> = newly.iter().map(entity_diff_to_json).collect();
                            vec![Message::Text(json!({ "type": "entity_delta", "changes": changes }).to_string().into())]
                        }
                    }
                    Some(LocalWebCommand::ValidateHouse(house_val)) => {
                        let resp = match serde_json::from_value::<House>(house_val) {
                            Ok(house) => match floorlight_house::validate(&house) {
                                Ok(()) => {
                                    let findings: Vec<Value> = validate_house(&house).iter().map(finding_to_json).collect();
                                    let geo_err = build_geometry(&house).err().map(|e| e.to_string());
                                    json!({ "type": "validation", "findings": findings, "error": geo_err })
                                }
                                Err(e) => json!({ "type": "validation", "findings": [], "error": e.to_string() }),
                            },
                            Err(e) => json!({ "type": "validation", "findings": [], "error": e.to_string() }),
                        };
                        vec![Message::Text(resp.to_string().into())]
                    }
                    None => Vec::new(),
                },
                _ = beat.tick() => vec![
                    Message::Ping(Default::default()),
                    Message::Text(heartbeat_text.clone()),
                ],
            };
            for frame in frames {
                match tokio::time::timeout(WRITE_TIMEOUT, sink.send(frame)).await {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => {
                        tracing::debug!(session = session.0, error = %e, "/ws/web send failed");
                        return;
                    }
                    Err(_) => {
                        tracing::info!(session = session.0, "/ws/web client stalled; closing");
                        return;
                    }
                }
            }
        }
        let _ = tokio::time::timeout(Duration::from_secs(1), sink.close()).await;
    };

    let reader = async {
        loop {
            let frame = match tokio::time::timeout(read_timeout, stream.next()).await {
                Ok(Some(frame)) => frame,
                Ok(None) => return,
                Err(_) => {
                    tracing::info!(session = session.0, "/ws/web client silent; closing");
                    return;
                }
            };
            let action = match frame {
                Ok(Message::Text(text)) => match decode_web_text_frame(&text) {
                    Ok(a) => a,
                    Err(reason) => {
                        tracing::info!(
                            session = session.0,
                            reason,
                            "bad /ws/web text frame; closing"
                        );
                        return;
                    }
                },
                Ok(Message::Binary(bytes)) => match decode_web_binary_frame(&bytes) {
                    Ok(msg) => WebClientAction::Hub(msg),
                    Err(reason) => {
                        tracing::info!(
                            session = session.0,
                            reason,
                            "bad /ws/web binary frame; closing"
                        );
                        return;
                    }
                },
                Ok(Message::Ping(_) | Message::Pong(_)) => continue,
                Ok(Message::Close(_)) => return,
                Ok(Message::Frame(_)) => continue,
                Err(e) => {
                    tracing::debug!(session = session.0, error = %e, "/ws/web receive failed");
                    return;
                }
            };
            match action {
                WebClientAction::Hub(msg) => {
                    if hub.tx.send(HubEvent::Msg { session, msg }).await.is_err() {
                        return;
                    }
                }
                WebClientAction::Local(cmd) => {
                    if local_tx.send(cmd).await.is_err() {
                        return;
                    }
                }
            }
        }
    };

    tokio::select! {
        () = writer => {}
        () = reader => {}
    }
    let _ = hub.tx.send(HubEvent::Closed { session }).await;
}

// ---------------------------------------------------------------------------
// Pre-triangulated 3D Geometry API (`/api/web/geometry` + `/api/web/presets`)
// ---------------------------------------------------------------------------

fn round4(v: f32) -> f32 {
    if v.is_finite() {
        (v * 10_000.0).round() / 10_000.0
    } else {
        0.0
    }
}

fn round3(v: f32) -> f32 {
    if v.is_finite() {
        (v * 1_000.0).round() / 1_000.0
    } else {
        0.0
    }
}

fn mat4_array(m: Mat4) -> [f32; 16] {
    m.to_cols_array().map(round4)
}

#[derive(Debug, Serialize)]
pub struct WebShapeMesh {
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub indices: Vec<u16>,
}

#[derive(Debug, Serialize)]
pub struct WebWallMesh {
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub wall_index: Vec<u32>,
    pub wall_rooms: Vec<u32>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Serialize)]
pub struct WebFloorSlab {
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub outdoor: Vec<u8>,
    pub floor_rooms: Vec<u32>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Serialize)]
pub struct WebSimpleMesh {
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Serialize)]
pub struct WebEdges {
    pub positions: Vec<f32>,
    pub tag: Vec<u32>,
    pub tag2: Vec<u32>,
    pub kind: Vec<u8>,
}

#[derive(Debug, Serialize)]
pub struct WebRoomMeta {
    pub id: String,
    pub name: String,
    pub outdoor: bool,
    pub index: u32,
    pub label: [f32; 2],
    pub bounds: [[f32; 2]; 2],
    pub polygon: Vec<[f32; 2]>,
}

#[derive(Debug, Serialize)]
pub struct WebPartInstance {
    pub shape_id: u16,
    /// 0 = Body, 1 = Emitter, 2 = Leaf, 3 = Moving.
    pub role: u8,
    /// 0 = Unit (world = object_pose * local), 1 = Floor (world = elev_translate * local).
    pub space: u8,
    pub local: [f32; 16],
    pub world: [f32; 16],
}

#[derive(Debug, Serialize)]
pub struct WebObjectParts {
    pub id: String,
    pub room_index: Option<u32>,
    pub object_pose: [f32; 16],
    pub parts: Vec<WebPartInstance>,
}

#[derive(Debug, Serialize)]
pub struct WebOpeningPivot {
    pub id: String,
    pub wall_index: u32,
    /// 0 = Door, 1 = Window, 2 = DoubleWindow.
    pub kind: u8,
    pub hinge_pos: [f32; 3],
    pub axis: [f32; 3],
    pub closed_dir: [f32; 3],
    pub inward: [f32; 3],
    pub width: f32,
    pub height: f32,
    pub sill: f32,
    /// 0 = Inward, 1 = Outward.
    pub swing: u8,
    pub contact: Option<String>,
    pub contact_right: Option<String>,
    pub leaf_parts: Vec<(u8, [f32; 16])>,
}

#[derive(Debug, Serialize)]
pub struct WebFloorGeometry {
    pub id: String,
    pub name: String,
    pub elevation: f32,
    pub height: f32,
    pub walls: WebWallMesh,
    pub floor: WebFloorSlab,
    pub ceiling: WebSimpleMesh,
    pub roof: WebSimpleMesh,
    pub edges: WebEdges,
    pub wall_chains: Vec<u32>,
    pub wall_centers: Vec<[f32; 2]>,
    pub wall_normals: Vec<[f32; 2]>,
    pub rooms: Vec<WebRoomMeta>,
    pub objects: Vec<WebObjectParts>,
    pub openings: Vec<WebOpeningPivot>,
}

#[derive(Debug, Serialize)]
pub struct WebBounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

#[derive(Debug, Serialize)]
pub struct WebGeometry {
    pub schema: u32,
    pub bounds: WebBounds,
    pub shapes: Vec<WebShapeMesh>,
    pub floors: Vec<WebFloorGeometry>,
}

/// Builds unit cube (0), unit cylinder (1), and all shape-kit meshes (2..) once per geometry build.
fn build_shape_atlas() -> (Vec<WebShapeMesh>, Vec<&'static shapes::ShapeDef>) {
    let mut atlas = Vec::new();
    // 0: Unit cube [-0.5..0.5]^3
    let mut cube = shapes::MeshData::default();
    shapes::build(
        &shapes::ShapeDef::RoundedBox { r: 0.0, seg: 0 },
        shapes::Lod::High,
        &mut cube,
    );
    atlas.push(shape_mesh_from_data(&cube));

    // 1: Unit cylinder radius 0.5, z -0.5..0.5, 24 segments
    const CYL_PROFILE: &[[f32; 2]] = &[[0.5, -0.5], [0.5, 0.5]];
    let mut cyl = shapes::MeshData::default();
    shapes::build(
        &shapes::ShapeDef::Lathe {
            profile: CYL_PROFILE,
            seg: 24,
        },
        shapes::Lod::High,
        &mut cyl,
    );
    atlas.push(shape_mesh_from_data(&cyl));

    let kit = presets::kit_shapes();
    let mut tmp = shapes::MeshData::default();
    for def in &kit {
        tmp.clear();
        shapes::build(def, shapes::Lod::High, &mut tmp);
        atlas.push(shape_mesh_from_data(&tmp));
    }
    (atlas, kit)
}

fn shape_mesh_from_data(data: &shapes::MeshData) -> WebShapeMesh {
    let mut positions = Vec::with_capacity(data.vertices.len() * 3);
    let mut normals = Vec::with_capacity(data.vertices.len() * 3);
    for v in &data.vertices {
        positions.extend_from_slice(&[round4(v[0]), round4(v[1]), round4(v[2])]);
        normals.extend_from_slice(&[round4(v[3]), round4(v[4]), round4(v[5])]);
    }
    WebShapeMesh {
        positions,
        normals,
        indices: data.indices.clone(),
    }
}

fn shape_id_for(shape: Shape, kit: &[&'static shapes::ShapeDef]) -> u16 {
    match shape {
        Shape::Cube => 0,
        Shape::Cylinder => 1,
        Shape::Kit(def) => kit
            .iter()
            .position(|k| *k == def)
            .map(|i| (i + 2) as u16)
            .unwrap_or(0),
    }
}

fn flatten_vec3(src: &[[f32; 3]]) -> Vec<f32> {
    let mut out = Vec::with_capacity(src.len() * 3);
    for p in src {
        out.extend_from_slice(&[round4(p[0]), round4(p[1]), round4(p[2])]);
    }
    out
}

fn build_floor_web(
    floor: &Floor,
    geo: &floorlight_house::FloorGeometry,
    pivots: &[floorlight_house::OpeningPivot],
    kit: &[&'static shapes::ShapeDef],
    bounds_min: &mut Vec3,
    bounds_max: &mut Vec3,
) -> WebFloorGeometry {
    for p in geo
        .walls
        .mesh
        .positions
        .iter()
        .chain(&geo.meshes.floor.positions)
        .chain(&geo.meshes.roof.positions)
    {
        let v = Vec3::from(*p);
        *bounds_min = bounds_min.min(v);
        *bounds_max = bounds_max.max(v);
    }

    let walls = WebWallMesh {
        positions: flatten_vec3(&geo.walls.mesh.positions),
        normals: flatten_vec3(&geo.walls.mesh.normals),
        wall_index: geo.walls.mesh.wall_index.clone(),
        wall_rooms: geo.wall_rooms.clone(),
        indices: geo.walls.mesh.indices.clone(),
    };

    let outdoor: Vec<u8> = geo
        .meshes
        .floor
        .wall_index
        .iter()
        .map(|&t| u8::from(t == floorlight_house::OUTDOOR_TAG))
        .collect();
    let floor_slab = WebFloorSlab {
        positions: flatten_vec3(&geo.meshes.floor.positions),
        normals: flatten_vec3(&geo.meshes.floor.normals),
        outdoor,
        floor_rooms: geo.floor_rooms.clone(),
        indices: geo.meshes.floor.indices.clone(),
    };

    let ceiling = WebSimpleMesh {
        positions: flatten_vec3(&geo.meshes.ceiling_shadow_only.positions),
        normals: flatten_vec3(&geo.meshes.ceiling_shadow_only.normals),
        indices: geo.meshes.ceiling_shadow_only.indices.clone(),
    };

    let roof = WebSimpleMesh {
        positions: flatten_vec3(&geo.meshes.roof.positions),
        normals: flatten_vec3(&geo.meshes.roof.normals),
        indices: geo.meshes.roof.indices.clone(),
    };

    let mut edge_pos = Vec::with_capacity(geo.edges.len() * 6);
    for [a, b] in &geo.edges {
        edge_pos.extend_from_slice(&[
            round4(a.x),
            round4(a.y),
            round4(a.z),
            round4(b.x),
            round4(b.y),
            round4(b.z),
        ]);
    }
    let edges = WebEdges {
        positions: edge_pos,
        tag: geo.edge_tags.clone(),
        tag2: geo.edge_tags2.clone(),
        kind: geo.edge_kinds.clone(),
    };

    let chains = wall_chains(floor);
    let mut wall_centers = Vec::with_capacity(floor.walls.len());
    let mut wall_normals = Vec::with_capacity(floor.walls.len());
    for w in &floor.walls {
        if let (Some(&a), Some(&b)) = (floor.nodes.get(&w.from), floor.nodes.get(&w.to)) {
            let (va, vb) = (Vec2::from(a), Vec2::from(b));
            let mid = (va + vb) * 0.5;
            let n = (vb - va).normalize_or_zero().perp();
            wall_centers.push([round4(mid.x), round4(mid.y)]);
            wall_normals.push([round4(n.x), round4(n.y)]);
        } else {
            wall_centers.push([0.0, 0.0]);
            wall_normals.push([0.0, 1.0]);
        }
    }

    let mut room_metas = Vec::with_capacity(floor.rooms.len());
    for (idx, r) in floor.rooms.iter().enumerate() {
        let poly: Vec<[f32; 2]> = r
            .boundary
            .iter()
            .filter_map(|nid| floor.nodes.get(nid))
            .map(|&(x, y)| [round4(x), round4(y)])
            .collect();
        let label = rooms::label_point(floor, r)
            .map(|p| [round4(p.x), round4(p.y)])
            .unwrap_or_else(|| poly.first().copied().unwrap_or([0.0, 0.0]));
        let (lo, hi) = rooms::room_bounds(floor, r)
            .map(|(a, b)| ([round4(a.x), round4(a.y)], [round4(b.x), round4(b.y)]))
            .unwrap_or(([0.0, 0.0], [0.0, 0.0]));
        room_metas.push(WebRoomMeta {
            id: r.id.as_str().to_owned(),
            name: r.name.clone(),
            outdoor: r.outdoor,
            index: idx as u32,
            label,
            bounds: [lo, hi],
            polygon: poly,
        });
    }

    // Object parts & matrices
    let elev_mat = Mat4::from_translation(Vec3::new(0.0, 0.0, floor.elevation));
    let mut part_buf: Vec<Part> = Vec::with_capacity(16);
    let mut objects = Vec::with_capacity(floor.objects.len());
    for obj in &floor.objects {
        part_buf.clear();
        object_parts(obj, &mut part_buf);
        let obj_pose = Mat4::from_scale_rotation_translation(
            Vec3::new(obj.size.0, obj.size.1, obj.size.2),
            Quat::from_rotation_z(obj.yaw.to_radians()),
            Vec3::new(obj.pos.0, obj.pos.1, floor.elevation + obj.pos.2),
        );
        let room_index = rooms::room_at(floor, Vec2::new(obj.pos.0, obj.pos.1)).and_then(|r| {
            floor
                .rooms
                .iter()
                .position(|cand| cand.id == r.id)
                .map(|i| i as u32)
        });
        let parts = part_buf
            .iter()
            .map(|p| {
                let world = match p.space {
                    PartSpace::Unit => obj_pose * p.local,
                    PartSpace::Floor => elev_mat * p.local,
                };
                WebPartInstance {
                    shape_id: shape_id_for(p.shape, kit),
                    role: match p.role {
                        PartRole::Body => 0,
                        PartRole::Emitter => 1,
                        PartRole::Leaf => 2,
                        PartRole::Moving => 3,
                    },
                    space: match p.space {
                        PartSpace::Unit => 0,
                        PartSpace::Floor => 1,
                    },
                    local: mat4_array(p.local),
                    world: mat4_array(world),
                }
            })
            .collect();
        objects.push(WebObjectParts {
            id: obj.id.as_str().to_owned(),
            room_index,
            object_pose: mat4_array(obj_pose),
            parts,
        });
    }

    // Opening pivots (with wall index & contacts)
    let mut opening_meta: HashMap<&str, (u32, Option<String>, Option<String>)> = HashMap::new();
    for (wi, w) in floor.walls.iter().enumerate() {
        for op in &w.openings {
            opening_meta.insert(
                op.id.as_str(),
                (
                    wi as u32,
                    op.contact.as_ref().map(|c| c.to_ref().to_stored()),
                    op.contact_right.as_ref().map(|c| c.to_ref().to_stored()),
                ),
            );
        }
    }
    let openings: Vec<WebOpeningPivot> = pivots
        .iter()
        .filter_map(|p| {
            let (wall_index, contact, contact_right) = opening_meta.get(p.id.as_str())?;
            let leaves: Vec<(u8, [f32; 16])> = leaf_parts(p.kind)
                .into_iter()
                .map(|(sash, m)| (sash, mat4_array(m)))
                .collect();
            Some(WebOpeningPivot {
                id: p.id.as_str().to_owned(),
                wall_index: *wall_index,
                kind: match p.kind {
                    OpeningKind::Door => 0,
                    OpeningKind::Window => 1,
                    OpeningKind::DoubleWindow => 2,
                },
                hinge_pos: [
                    round4(p.hinge_pos.x),
                    round4(p.hinge_pos.y),
                    round4(p.hinge_pos.z),
                ],
                axis: [round4(p.axis.x), round4(p.axis.y), round4(p.axis.z)],
                closed_dir: [
                    round4(p.closed_dir.x),
                    round4(p.closed_dir.y),
                    round4(p.closed_dir.z),
                ],
                inward: [round4(p.inward.x), round4(p.inward.y), round4(p.inward.z)],
                width: round4(p.width),
                height: round4(p.height),
                sill: round4(p.sill),
                swing: match p.swing {
                    Swing::Inward => 0,
                    Swing::Outward => 1,
                },
                contact: contact.clone(),
                contact_right: contact_right.clone(),
                leaf_parts: leaves,
            })
        })
        .collect();

    WebFloorGeometry {
        id: floor.id.as_str().to_owned(),
        name: floor.name.clone(),
        elevation: round4(floor.elevation),
        height: round4(floor.height),
        walls,
        floor: floor_slab,
        ceiling,
        roof,
        edges,
        wall_chains: chains,
        wall_centers,
        wall_normals,
        rooms: room_metas,
        objects,
        openings,
    }
}

/// Builds the complete [`WebGeometry`] payload from a parsed [`House`].
pub fn build_web_geometry_from_house(house: &House) -> Result<WebGeometry, String> {
    let house_geo = build_geometry(house).map_err(|e| e.to_string())?;
    let (atlas, kit) = build_shape_atlas();
    let mut bounds_min = Vec3::splat(f32::MAX);
    let mut bounds_max = Vec3::splat(f32::MIN);
    let mut floors = Vec::with_capacity(house.floors.len());

    // Opening pivots are emitted in floor order; filter each floor's pivots by opening id.
    for (floor, geo) in house.floors.iter().zip(&house_geo.floors) {
        floors.push(build_floor_web(
            floor,
            geo,
            &house_geo.pivots,
            &kit,
            &mut bounds_min,
            &mut bounds_max,
        ));
    }

    if !bounds_min.x.is_finite() || bounds_min.x > bounds_max.x {
        bounds_min = Vec3::ZERO;
        bounds_max = Vec3::new(10.0, 10.0, 3.0);
    }

    Ok(WebGeometry {
        schema: house.schema,
        bounds: WebBounds {
            min: [
                round4(bounds_min.x),
                round4(bounds_min.y),
                round4(bounds_min.z),
            ],
            max: [
                round4(bounds_max.x),
                round4(bounds_max.y),
                round4(bounds_max.z),
            ],
        },
        shapes: atlas,
        floors,
    })
}

/// Parses a RON house document and builds its [`WebGeometry`].
pub fn build_web_geometry(doc: &str) -> Result<WebGeometry, String> {
    let house = from_ron_str(doc).map_err(|e| e.to_string())?;
    build_web_geometry_from_house(&house)
}

/// JSON response for `GET /api/web/geometry` (shared between direct and ingress servers).
pub(super) async fn geometry_get_response(hub: &HubHandle, query: Option<&str>) -> Response {
    let Some(doc) = hub.get_house().await else {
        return (StatusCode::NOT_FOUND, "this hub has no house").into_response();
    };
    let geo = match build_web_geometry(&doc) {
        Ok(g) => g,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };
    let body = match serde_json::to_vec(&geo) {
        Ok(b) => b,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    };
    let has_rev = query
        .unwrap_or_default()
        .split('&')
        .any(|kv| kv.starts_with("rev="));
    let cache = if has_rev {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (header::CACHE_CONTROL, cache),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        body,
    )
        .into_response()
}

/// JSON response for `POST /api/web/geometry` (live editor preview from JSON `House`).
pub(super) fn geometry_post_response(body: &[u8]) -> Response {
    let house: House = match serde_json::from_slice(body) {
        Ok(h) => h,
        Err(e) => return (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    };
    if let Err(e) = floorlight_house::validate(&house) {
        return (StatusCode::BAD_REQUEST, e.to_string()).into_response();
    }
    let geo = match build_web_geometry_from_house(&house) {
        Ok(g) => g,
        Err(e) => return (StatusCode::BAD_REQUEST, e).into_response(),
    };
    let bytes = match serde_json::to_vec(&geo) {
        Ok(b) => b,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response()
}

/// JSON response for `GET /api/web/presets`: object catalogue + look lists for the editor.
pub(super) fn presets_response() -> Response {
    let catalogue: Vec<Value> = presets::catalogue()
        .map(|p| {
            json!({
                "id": p.id,
                "group": p.group.key(),
                "default_size": [p.default_size.0, p.default_size.1, p.default_size.2],
            })
        })
        .collect();
    let looks = json!({
        "lamp": presets::looks_for(&ObjectKind::Lamp(floorlight_house::LampKind::Ceiling)),
        "sensor": presets::looks_for(&ObjectKind::Sensor(floorlight_house::SensorKind::Climate)),
        "server": presets::looks_for(&ObjectKind::Server),
    });
    let body = json!({ "catalogue": catalogue, "looks": looks }).to_string();
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        body,
    )
        .into_response()
}

/// Checks cookie or bearer authentication on direct port `7420` (with same-origin check
/// whenever an `Origin` header is present).
pub(super) async fn authenticate_web_http(
    hub: &HubHandle,
    headers: &HeaderMap,
    secure: bool,
) -> Result<(DeviceId, Role), (StatusCode, &'static str)> {
    if let Some(origin) = headers.get(header::ORIGIN)
        && !super::same_origin(origin, headers.get(header::HOST), secure)
    {
        return Err((StatusCode::FORBIDDEN, "foreign origin"));
    }
    let token = super::http::cookie_token(headers)
        .or_else(|| super::bearer(headers))
        .map(str::to_owned)
        .ok_or((StatusCode::UNAUTHORIZED, "pair this device first"))?;
    hub.authenticate(token)
        .await
        .ok_or((StatusCode::UNAUTHORIZED, "unknown or revoked device"))
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use floorlight_protocol::SourceId;

    const MINIMAL_HOUSE: &str = include_str!("../../../../examples/houses/minimal.ron");

    #[test]
    fn builds_geometry_from_minimal_house() {
        let geo = build_web_geometry(MINIMAL_HOUSE).expect("minimal house builds");
        assert_eq!(geo.schema, floorlight_house::SCHEMA_VERSION);
        assert!(
            !geo.shapes.is_empty(),
            "shape atlas has cube + cylinder + kit"
        );
        assert_eq!(geo.floors.len(), 1);
        let f = &geo.floors[0];
        assert!(!f.walls.positions.is_empty());
        assert!(!f.walls.indices.is_empty());
        assert!(!f.floor.positions.is_empty());
        assert!(!f.edges.positions.is_empty());
        assert_eq!(f.wall_chains.len(), f.wall_centers.len());
        assert!(!f.rooms.is_empty());
        // JSON serialisation round-trip
        let json_bytes = serde_json::to_vec(&geo).expect("serialises to JSON");
        assert!(json_bytes.len() > 200);
    }

    #[test]
    fn entity_filter_reduces_snapshot_and_flushes_on_subscribe() {
        let house = from_ron_str(MINIMAL_HOUSE).unwrap();
        let mut filter = EntityFilter::default();
        filter.set_house(&house);

        let st = |val: &str| EntityState {
            state: val.into(),
            attributes: vec![("brightness".into(), AttrValue::Num(200.0))],
            last_changed: 1.0,
            last_updated: 2.0,
        };
        let bound_media = EntityRef::new(SourceId(0), "media_player.living");
        let random_sensor = EntityRef::new(SourceId(0), "sensor.unused_xyz");
        let kept = filter.on_snapshot(vec![
            (bound_media.clone(), st("playing")),
            (random_sensor.clone(), st("42")),
        ]);
        assert_eq!(kept.len(), 1, "unused sensor filtered out");
        assert_eq!(kept[0].0, bound_media);

        // Subscribe on demand pushes the cached entity immediately
        filter.extra.insert(random_sensor.clone());
        let newly = filter.flush_newly_wanted();
        assert_eq!(newly.len(), 1);
        assert_eq!(newly[0].id(), &random_sensor);
    }

    #[test]
    fn decodes_web_client_commands_and_binary_uploads() {
        let cmd_json = r#"{"type":"command","id":7,"domain":"light","service":"turn_on","target":"light.desk","data":{"brightness":180,"rgb_color":[255,200,100]}}"#;
        let WebClientAction::Hub(ClientMsg::Command { id, cmd }) =
            decode_web_text_frame(cmd_json).unwrap()
        else {
            panic!("expected Command");
        };
        assert_eq!(id, CommandId(7));
        let Command::CallService {
            domain,
            service,
            target,
            data,
            ..
        } = cmd;
        assert_eq!(&*domain, "light");
        assert_eq!(&*service, "turn_on");
        assert_eq!(target.to_stored(), "light.desk");
        assert_eq!(
            floorlight_protocol::attr(&data, "brightness"),
            Some(&AttrValue::Num(180.0))
        );

        // PutAsset binary frame
        let mut bin = vec![BIN_CS_PUT_ASSET];
        bin.extend_from_slice(&42u32.to_be_bytes());
        bin.extend_from_slice(&8u16.to_be_bytes());
        bin.extend_from_slice(b"plan.png");
        bin.extend_from_slice(b"\x89PNG");
        let ClientMsg::PutAsset { req, name, bytes } = decode_web_binary_frame(&bin).unwrap()
        else {
            panic!("expected PutAsset");
        };
        assert_eq!(req, 42);
        assert_eq!(&*name, "plan.png");
        assert_eq!(bytes, b"\x89PNG");
    }

    #[test]
    fn encodes_server_binary_artwork_frame() {
        let mut filter = EntityFilter::default();
        let frames = encode_web_server_msg(
            ServerMsg::Artwork {
                entity: EntityRef::new(SourceId(0), "media_player.sonos"),
                key: 0x1234_5678_9abc_def0,
                size: (2, 2),
                rgba: vec![1, 2, 3, 4],
            },
            &mut filter,
        );
        assert_eq!(frames.len(), 1);
        let Message::Binary(buf) = &frames[0] else {
            panic!("expected binary frame");
        };
        assert_eq!(buf[0], BIN_SC_ARTWORK);
        assert_eq!(
            u64::from_be_bytes(buf[1..9].try_into().unwrap()),
            0x1234_5678_9abc_def0
        );
        assert_eq!(u16::from_be_bytes(buf[9..11].try_into().unwrap()), 2);
        assert_eq!(u16::from_be_bytes(buf[11..13].try_into().unwrap()), 2);
    }

    #[test]
    fn save_house_json_converts_to_valid_ron() {
        let house = from_ron_str(MINIMAL_HOUSE).unwrap();
        let payload = json!({
            "type": "save_house_json",
            "base_revision": 3,
            "house": house,
        })
        .to_string();
        let WebClientAction::Hub(ClientMsg::SaveHouse { base_revision, doc }) =
            decode_web_text_frame(&payload).unwrap()
        else {
            panic!("expected SaveHouse");
        };
        assert_eq!(base_revision, 3);
        let reparsed = from_ron_str(&doc).expect("emitted RON parses cleanly");
        assert_eq!(reparsed.name, house.name);
    }
}
