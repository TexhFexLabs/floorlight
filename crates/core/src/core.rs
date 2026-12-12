//! The authoritative core: owns the entity cache fed by the upstream (Home Assistant)
//! and turns upstream events into [`ServerMsg`]s for the connected clients.
//!
//! Sans-io: the I/O thread converts its upstream client's outputs into [`HaEvents`] and
//! sends whatever lands in the output buffer. `core` deliberately does not depend on `ha`.

use floorlight_protocol::{
    AttrValue, ClientMsg, Command, CommandId, CommandOutcome, ConnectionState, EntityDiff,
    EntityInfo, ListSource, PROTOCOL_VERSION, ServerMsg, attr,
};

use crate::cache::{EntityCache, EntityKey};

/// A client request the core forwards upstream.
#[derive(Clone, Debug, PartialEq)]
pub enum Upstream {
    Command(CommandId, Command),
    ListEntities(u32),
}

/// The `ListEntities` request id the core uses for its own registry fetch (P8.G.5); a
/// hub numbers client requests from 1 up, so they never meet it.
pub const INTERNAL_LIST_REQ: u32 = u32::MAX;

/// The sound and setup entities of `of`'s HA device in a registry list (P8.G.5):
/// `config` `number`/`switch`/`select`, not hidden, sorted by name.
pub fn device_controls(
    registry: &[EntityInfo],
    of: &floorlight_protocol::EntityRef,
) -> Vec<floorlight_protocol::EntityRef> {
    let Some(dev) = registry
        .iter()
        .find(|e| e.id == *of)
        .and_then(|e| e.device_id.as_deref())
    else {
        return Vec::new();
    };
    let mut v: Vec<&EntityInfo> = registry
        .iter()
        .filter(|e| {
            e.device_id.as_deref() == Some(dev)
                && e.category.as_deref() == Some("config")
                && !e.hidden
                && matches!(e.id.domain(), "number" | "switch" | "select")
        })
        .collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v.into_iter().map(|e| e.id.clone()).collect()
}

/// What the upstream client produced for one input, at protocol level.
#[derive(Debug, Clone, Copy)]
pub struct HaEvents<'a> {
    pub diffs: &'a [EntityDiff],
    /// `diffs` are the complete entity set of a new upstream session.
    pub snapshot_complete: bool,
    pub results: &'a [(CommandId, CommandOutcome)],
    pub state: Option<ConnectionState>,
    /// HA events (P4.3.2); only [`FORWARDED_EVENTS`] reach the clients.
    pub events: &'a [floorlight_protocol::HaEvent],
    /// HA's location from a new `get_config` answer (P5.2.1): resets the sun; call
    /// [`Core::tick`] afterwards to send it.
    pub location: Option<crate::sun::Location>,
}

/// The HA event types the core forwards to its clients (the HydroNode profile, P4.3.2).
pub const FORWARDED_EVENTS: [&str; 2] = ["hydronode_incident", "hydronode_analysis"];

/// The core state shared by every client.
#[derive(Debug)]
pub struct Core {
    cache: EntityCache,
    connection: ConnectionState,
    /// Scratch for snapshot building, reused between calls.
    snapshot: Vec<(
        floorlight_protocol::EntityRef,
        floorlight_protocol::EntityState,
    )>,
    changed: Vec<EntityKey>,
    sun: crate::sun::SunTracker,
    /// Display names of the extra sources (P7.8.2), for the picker list.
    source_names: Vec<(floorlight_protocol::SourceId, Box<str>)>,
    /// Home Assistant version from `auth_ok` (P8.3.3).
    ha_version: Option<Box<str>>,
    /// The `(version, entity_count)` last sent in `ServerMsg::HaInfo`.
    last_ha_info: Option<(Box<str>, u32)>,
    /// Alerts (P8.5.1, ADR 0043) and what their rules watch.
    alerts: crate::alerts::Alerts,
    alert_bindings: crate::alerts::AlertBindings,
    /// The last HA registry list (P8.G.5), and players waiting for it.
    registry: Option<Vec<EntityInfo>>,
    controls_waiting: Vec<floorlight_protocol::EntityRef>,
}

impl Default for Core {
    fn default() -> Self {
        Self::new()
    }
}

impl Core {
    pub fn new() -> Self {
        Self {
            cache: EntityCache::new(),
            connection: ConnectionState::Connecting,
            snapshot: Vec::new(),
            changed: Vec::new(),
            sun: crate::sun::SunTracker::new(),
            source_names: Vec::new(),
            ha_version: None,
            last_ha_info: None,
            alerts: crate::alerts::Alerts::new(crate::alerts::AlertConfig::default()),
            alert_bindings: crate::alerts::AlertBindings::default(),
            registry: None,
            controls_waiting: Vec::new(),
        }
    }

    /// What the alert rules watch (rebuilt by the host when the house or the dashboards
    /// change); re-evaluates at once.
    pub fn set_alert_bindings(
        &mut self,
        b: crate::alerts::AlertBindings,
        unix_ms: u64,
        out: &mut Vec<ServerMsg>,
    ) {
        self.alert_bindings = b;
        self.evaluate_alerts(unix_ms, out);
    }

    /// New thresholds (`hub.toml` `[alerts]`) and bindings together; re-evaluates once.
    pub fn configure_alerts(
        &mut self,
        cfg: crate::alerts::AlertConfig,
        b: crate::alerts::AlertBindings,
        unix_ms: u64,
        out: &mut Vec<ServerMsg>,
    ) {
        self.alerts.set_config(cfg);
        self.set_alert_bindings(b, unix_ms, out);
    }

    /// Re-evaluates the alert rules (after entity changes and every
    /// [`crate::alerts::ALERT_TICK_MS`]); appends `ServerMsg::Alerts` only when the list
    /// changed.
    pub fn evaluate_alerts(&mut self, unix_ms: u64, out: &mut Vec<ServerMsg>) {
        if self
            .alerts
            .evaluate(&self.cache, &self.alert_bindings, unix_ms)
        {
            out.push(ServerMsg::Alerts(self.alerts.list().to_vec()));
        }
    }

    /// The current alerts, most severe first.
    pub fn alerts(&self) -> &[floorlight_protocol::Alert] {
        self.alerts.list()
    }

    /// Records the HA version reported by `auth_ok` (P8.3.3) and broadcasts `HaInfo`.
    pub fn set_ha_version(&mut self, version: &str, out: &mut Vec<ServerMsg>) {
        if version.is_empty() {
            return;
        }
        self.ha_version = Some(version.into());
        self.emit_ha_info(out);
    }

    fn emit_ha_info(&mut self, out: &mut Vec<ServerMsg>) {
        let Some(version) = &self.ha_version else {
            return;
        };
        let count = u32::try_from(self.cache.len()).unwrap_or(u32::MAX);
        if self
            .last_ha_info
            .as_ref()
            .is_some_and(|(v, c)| v == version && *c == count)
        {
            return;
        }
        self.last_ha_info = Some((version.clone(), count));
        out.push(ServerMsg::HaInfo {
            version: version.clone(),
            entity_count: count,
        });
    }

    /// Recomputes the sun (call every [`crate::sun::SUN_TICK_MS`] and right after a new
    /// location); appends `ServerMsg::Sun` when the clients must hear about it. No
    /// allocation besides the message.
    pub fn tick(&mut self, unix_ms: u64, out: &mut Vec<ServerMsg>) {
        if let Some(s) = self.sun.update(unix_ms) {
            out.push(ServerMsg::Sun(s));
        }
    }

    /// Names the extra sources (P7.8.2) for the picker list.
    pub fn set_source_names(&mut self, names: Vec<(floorlight_protocol::SourceId, Box<str>)>) {
        self.source_names = names;
    }

    /// The sun the clients were last told about.
    pub fn sun(&self) -> Option<floorlight_protocol::SunState> {
        self.sun.last_sent()
    }

    pub fn connection(&self) -> ConnectionState {
        self.connection
    }

    pub fn entity_count(&self) -> usize {
        self.cache.len()
    }

    /// Applies upstream events and appends the messages every client must receive.
    ///
    /// Order: the connection state first (a non-connected state makes replicas revert their
    /// pending commands), then entities, then command results.
    pub fn on_ha(&mut self, ev: HaEvents<'_>, out: &mut Vec<ServerMsg>) {
        if let Some(state) = ev.state
            && state != self.connection
        {
            self.connection = state;
            out.push(ServerMsg::ConnectionState(state));
        }
        if let Some(loc) = ev.location {
            self.sun.set_location(Some(loc));
        }
        if ev.snapshot_complete {
            self.snapshot.clear();
            for d in ev.diffs {
                if let EntityDiff::Add { id, state } = d {
                    self.snapshot.push((id.clone(), state.clone()));
                }
            }
            // other sources keep their entities (P7.8.2)
            for (_, id, state) in self.cache.iter() {
                if id.source != floorlight_protocol::SourceId::default() {
                    self.snapshot.push((id.clone(), state.clone()));
                }
            }
            self.changed.clear();
            self.cache.replace_all(&self.snapshot, &mut self.changed);
            out.push(ServerMsg::Snapshot {
                entities: std::mem::take(&mut self.snapshot),
            });
        } else if !ev.diffs.is_empty() {
            let applied: Vec<EntityDiff> = ev
                .diffs
                .iter()
                .filter(|d| self.cache.apply(d).is_some())
                .cloned()
                .collect();
            if !applied.is_empty() {
                out.push(ServerMsg::EntityDelta(applied));
            }
        }
        for e in ev.events {
            if FORWARDED_EVENTS.contains(&&*e.event_type) {
                out.push(ServerMsg::HaEvent(e.clone()));
            }
        }
        for (id, outcome) in ev.results {
            out.push(ServerMsg::CommandResult {
                id: *id,
                outcome: outcome.clone(),
            });
        }
        self.emit_ha_info(out);
    }

    /// Applies what another upstream source produced (a second HA instance or a poll data
    /// source; P7.8.2). Only `source`'s entities change. A complete snapshot becomes a
    /// delta (adds plus removes of that source's vanished entities), so clients never drop
    /// the other sources' entities. Command results are forwarded as they are.
    pub fn on_source(
        &mut self,
        source: floorlight_protocol::SourceId,
        diffs: &[EntityDiff],
        snapshot_complete: bool,
        results: &[(CommandId, CommandOutcome)],
        out: &mut Vec<ServerMsg>,
    ) {
        let mut applied: Vec<EntityDiff> = Vec::new();
        if snapshot_complete {
            let gone: Vec<floorlight_protocol::EntityRef> = self
                .cache
                .iter()
                .filter(|(_, id, _)| id.source == source)
                .filter(|(_, id, _)| !diffs.iter().any(|d| d.id() == *id))
                .map(|(_, id, _)| id.clone())
                .collect();
            for id in gone {
                let d = EntityDiff::Remove { id };
                if self.cache.apply(&d).is_some() {
                    applied.push(d);
                }
            }
        }
        for d in diffs.iter().filter(|d| d.id().source == source) {
            if self.cache.apply(d).is_some() {
                applied.push(d.clone());
            }
        }
        if !applied.is_empty() {
            out.push(ServerMsg::EntityDelta(applied));
        }
        for (id, outcome) in results {
            out.push(ServerMsg::CommandResult {
                id: *id,
                outcome: outcome.clone(),
            });
        }
    }

    /// Marks every entity of `source` unavailable (an extra HA instance lost its
    /// connection; review I2) as of `now_s` (Unix seconds), so the alert grace time
    /// counts from the loss (Q-CORE-2). Its next snapshot restores them. Sends only real
    /// changes.
    pub fn mark_unavailable(
        &mut self,
        source: floorlight_protocol::SourceId,
        now_s: f64,
        out: &mut Vec<ServerMsg>,
    ) {
        let diffs: Vec<EntityDiff> = self
            .cache
            .iter()
            .filter(|(_, id, s)| id.source == source && &*s.state != "unavailable")
            .map(|(_, id, s)| EntityDiff::Add {
                id: id.clone(),
                state: floorlight_protocol::EntityState {
                    state: "unavailable".into(),
                    attributes: s.attributes.clone(),
                    last_changed: now_s,
                    last_updated: now_s,
                },
            })
            .collect();
        if !diffs.is_empty() {
            self.on_source(source, &diffs, false, &[], out);
        }
    }

    /// The current state of `id`, if the core knows it (P4.2.1: the core host reads a
    /// media player's `entity_picture`).
    pub fn entity(
        &self,
        id: &floorlight_protocol::EntityRef,
    ) -> Option<&floorlight_protocol::EntityState> {
        self.cache.get(self.cache.key_of(id)?)
    }

    /// Every known entity in key order (P10.6.5: the core host finds the `tts.*` engine).
    pub fn entities(
        &self,
    ) -> impl Iterator<
        Item = (
            &floorlight_protocol::EntityRef,
            &floorlight_protocol::EntityState,
        ),
    > {
        self.cache.iter().map(|(_, id, s)| (id, s))
    }

    /// The last HA registry list, if one was fetched (P10.6.5: speakers by HA area).
    pub fn registry(&self) -> Option<&[EntityInfo]> {
        self.registry.as_deref()
    }

    /// Handles one client message. Replies go to `out`; a request to forward upstream is
    /// returned.
    pub fn on_client(&mut self, msg: ClientMsg, out: &mut Vec<ServerMsg>) -> Option<Upstream> {
        match msg {
            ClientMsg::Hello { version } => {
                if version != PROTOCOL_VERSION {
                    out.push(ServerMsg::Hello {
                        version: PROTOCOL_VERSION,
                        error: Some(
                            format!(
                                "protocol version {version} is not supported; this core speaks {PROTOCOL_VERSION}"
                            )
                            .into(),
                        ),
                    });
                    return None;
                }
                self.welcome(out);
                None
            }
            ClientMsg::Command { id, cmd } => Some(Upstream::Command(id, cmd)),
            ClientMsg::ListEntities { req } => Some(Upstream::ListEntities(req)),
            ClientMsg::GetDeviceControls { of } => {
                if let Some(reg) = &self.registry {
                    out.push(ServerMsg::DeviceControls {
                        controls: device_controls(reg, &of),
                        of,
                    });
                    return None;
                }
                let first = self.controls_waiting.is_empty();
                if !self.controls_waiting.contains(&of) {
                    self.controls_waiting.push(of);
                }
                first.then_some(Upstream::ListEntities(INTERNAL_LIST_REQ))
            }
            ClientMsg::SaveHouse { .. }
            | ClientMsg::GetHouse
            | ClientMsg::GetArtwork { .. }
            | ClientMsg::GetCameraSnapshot { .. }
            | ClientMsg::PutAsset { .. }
            | ClientMsg::GetAsset { .. }
            | ClientMsg::GetHistory { .. }
            | ClientMsg::SetDashboards(_) => {
                // the house belongs to the core host (`floorlight_hub::fanout` routes it)
                tracing::debug!("house message reached the core; ignored");
                None
            }
            ClientMsg::ListDevices
            | ClientMsg::RevokeDevice { .. }
            | ClientMsg::IssueCode { .. }
            | ClientMsg::GetHubSettings
            | ClientMsg::SetHubSettings(_)
            | ClientMsg::SetHaCredentials { .. }
            | ClientMsg::ImportTheme { .. }
            | ClientMsg::ExportBundle { .. }
            | ClientMsg::ImportBundle { .. }
            | ClientMsg::ListBackups
            | ClientMsg::RestoreBackup { .. }
            | ClientMsg::SelectHouse { .. }
            | ClientMsg::HaLogin { .. }
            | ClientMsg::HaLoginMfa { .. }
            | ClientMsg::HaLoginCancel
            | ClientMsg::Identify { .. }
            | ClientMsg::GetProfile { .. }
            | ClientMsg::SetProfile { .. }
            | ClientMsg::SetDefaults(_)
            | ClientMsg::SetLocks { .. }
            | ClientMsg::ListProfiles
            | ClientMsg::DeviceAction { .. }
            | ClientMsg::TestAnnounce => {
                // device management is the hub's job (`floorlight_hub::fanout`)
                tracing::debug!("device message reached the core; ignored");
                None
            }
        }
    }

    /// The upstream answer to a `ListEntities` request: the registry list, or — when the
    /// registry is not allowed or failed — every known entity with its friendly name.
    pub fn on_entity_list(
        &mut self,
        req: u32,
        result: Result<Vec<EntityInfo>, Box<str>>,
        out: &mut Vec<ServerMsg>,
    ) {
        // every registry list refreshes the cache for the device controls (P8.G.5)
        if let Ok(list) = &result {
            self.registry = Some(list.clone());
        }
        for of in std::mem::take(&mut self.controls_waiting) {
            let controls = self
                .registry
                .as_deref()
                .map(|r| device_controls(r, &of))
                .unwrap_or_default();
            out.push(ServerMsg::DeviceControls { of, controls });
        }
        if req == INTERNAL_LIST_REQ {
            return;
        }
        let (source, entities) = match result {
            Ok(mut list) => {
                // the other sources' entities, named by their source (review I1)
                for (_, id, s) in self.cache.iter() {
                    if id.source == floorlight_protocol::SourceId::default() {
                        continue;
                    }
                    let device = self
                        .source_names
                        .iter()
                        .find(|(sid, _)| *sid == id.source)
                        .map(|(_, n)| n.clone());
                    list.push(EntityInfo {
                        id: id.clone(),
                        name: match attr(&s.attributes, "friendly_name") {
                            Some(AttrValue::Str(n)) => n.clone(),
                            _ => id.id.as_str().into(),
                        },
                        device,
                        device_id: None,
                        platform: None,
                        category: None,
                        hidden: false,
                        area: None,
                    });
                }
                (ListSource::Registry, list)
            }
            Err(code) => {
                tracing::info!(%code, "entity registry not available; using the state list");
                let list = self
                    .cache
                    .iter()
                    .map(|(_, id, s)| EntityInfo {
                        id: id.clone(),
                        name: match attr(&s.attributes, "friendly_name") {
                            Some(AttrValue::Str(n)) => n.clone(),
                            _ => id.id.as_str().into(),
                        },
                        device: None,
                        device_id: None,
                        platform: None,
                        category: None,
                        hidden: false,
                        area: None,
                    })
                    .collect();
                (ListSource::States, list)
            }
        };
        out.push(ServerMsg::EntityList {
            req,
            source,
            entities,
        });
    }

    /// Every known entity, for a (re)sync.
    pub fn snapshot(
        &self,
    ) -> Vec<(
        floorlight_protocol::EntityRef,
        floorlight_protocol::EntityState,
    )> {
        self.cache
            .iter()
            .map(|(_, id, s)| (id.clone(), s.clone()))
            .collect()
    }

    /// The greeting for a newly connected client: version, connection state and, once
    /// the upstream has delivered one, the current snapshot.
    pub fn welcome(&self, out: &mut Vec<ServerMsg>) {
        out.push(ServerMsg::Hello {
            version: PROTOCOL_VERSION,
            error: None,
        });
        out.push(ServerMsg::ConnectionState(self.connection));
        if let Some(s) = self.sun() {
            out.push(ServerMsg::Sun(Some(s)));
        }
        if let Some(version) = &self.ha_version {
            out.push(ServerMsg::HaInfo {
                version: version.clone(),
                entity_count: u32::try_from(self.cache.len()).unwrap_or(u32::MAX),
            });
        }
        if self.connection == ConnectionState::Connected || !self.cache.is_empty() {
            out.push(ServerMsg::Snapshot {
                entities: self.snapshot(),
            });
        }
        if !self.alerts.list().is_empty() {
            out.push(ServerMsg::Alerts(self.alerts.list().to_vec()));
        }
    }
}

#[cfg(test)]
mod tests {
    use floorlight_protocol::{EntityRef, EntityState, SourceId};

    use super::*;

    /// P8.5.1: the core sends the alert list once when it changes, and the greeting of a
    /// new client carries it.
    #[test]
    fn alerts_flow_to_clients_once_and_in_the_greeting() {
        let mut core = Core::new();
        let mut out = Vec::new();
        let door = EntityRef::new(SourceId(0), "binary_sensor.front");
        core.on_ha(
            HaEvents {
                diffs: &[EntityDiff::Add {
                    id: door.clone(),
                    state: EntityState {
                        state: "on".into(),
                        attributes: Vec::new(),
                        last_changed: 1_000.0,
                        last_updated: 1_000.0,
                    },
                }],
                snapshot_complete: true,
                results: &[],
                state: None,
                events: &[],
                location: None,
            },
            &mut out,
        );
        out.clear();
        let now = 1_000_000 + 11 * 60_000;
        core.set_alert_bindings(
            crate::alerts::AlertBindings {
                watched: vec![crate::alerts::AlertWatch {
                    entity: door,
                    object: Some("front".into()),
                    opening: true,
                }],
                tiles: Vec::new(),
            },
            now,
            &mut out,
        );
        assert!(matches!(&out[..], [ServerMsg::Alerts(l)] if l.len() == 1));
        out.clear();
        core.evaluate_alerts(now + 30_000, &mut out);
        assert!(out.is_empty(), "unchanged: nothing sent");
        core.welcome(&mut out);
        assert!(matches!(out.last(), Some(ServerMsg::Alerts(l)) if l.len() == 1));
    }
    use crate::Replica;

    fn r(id: &str) -> EntityRef {
        EntityRef::new(SourceId(0), id)
    }

    fn st(s: &str) -> EntityState {
        EntityState {
            state: s.into(),
            attributes: vec![],
            last_changed: 1.0,
            last_updated: 1.0,
        }
    }

    fn add(id: &str, s: &str) -> EntityDiff {
        EntityDiff::Add {
            id: r(id),
            state: st(s),
        }
    }

    fn change(id: &str, s: &str) -> EntityDiff {
        EntityDiff::Change {
            id: r(id),
            state: Some(s.into()),
            set_attrs: vec![],
            remove_attrs: vec![],
            last_changed: Some(2.0),
            last_updated: None,
        }
    }

    fn ev<'a>(
        diffs: &'a [EntityDiff],
        snapshot_complete: bool,
        results: &'a [(CommandId, CommandOutcome)],
        state: Option<ConnectionState>,
    ) -> HaEvents<'a> {
        HaEvents {
            diffs,
            snapshot_complete,
            results,
            state,
            events: &[],
            location: None,
        }
    }

    fn berlin() -> crate::sun::Location {
        crate::sun::Location {
            latitude: 52.52,
            longitude: 13.405,
            elevation_m: 34.0,
        }
    }

    /// 2026-06-21 10:00 UTC.
    const T0: u64 = 1_782_036_000_000;

    fn suns(out: &[ServerMsg]) -> Vec<Option<floorlight_protocol::SunState>> {
        out.iter()
            .filter_map(|m| match m {
                ServerMsg::Sun(s) => Some(*s),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn get_config_sends_sun() {
        let mut c = Core::new();
        let mut out = Vec::new();
        c.tick(T0, &mut out);
        assert!(suns(&out).is_empty(), "no location yet");
        c.on_ha(
            HaEvents {
                location: Some(berlin()),
                ..ev(&[], false, &[], None)
            },
            &mut out,
        );
        c.tick(T0, &mut out);
        let s = suns(&out);
        assert!(matches!(s[..], [Some(x)] if x.day), "{s:?}");
        out.clear();
        c.tick(T0 + crate::sun::SUN_TICK_MS, &mut out);
        assert!(suns(&out).is_empty(), "moved less than 1° in a minute");
    }

    #[test]
    fn welcome_includes_current_sun() {
        let mut c = connected_core();
        let mut out = Vec::new();
        c.welcome(&mut out);
        assert!(suns(&out).is_empty(), "no sun known: none sent");
        c.on_ha(
            HaEvents {
                location: Some(berlin()),
                ..ev(&[], false, &[], None)
            },
            &mut out,
        );
        c.tick(T0, &mut out);
        out.clear();
        c.welcome(&mut out);
        let kinds: Vec<&str> = out
            .iter()
            .map(|m| match m {
                ServerMsg::Hello { .. } => "hello",
                ServerMsg::ConnectionState(_) => "state",
                ServerMsg::Sun(_) => "sun",
                ServerMsg::Snapshot { .. } => "snapshot",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, ["hello", "state", "sun", "snapshot"]);
    }

    #[test]
    fn applies_sun() {
        let mut r = Replica::new();
        assert_eq!(r.sun(), None);
        let s = floorlight_protocol::SunState {
            azimuth_deg: 180.0,
            elevation_deg: 30.0,
            day: true,
        };
        r.apply(&ServerMsg::Sun(Some(s)), 0);
        assert_eq!(r.sun(), Some(s));
        r.apply(&ServerMsg::Sun(None), 0);
        assert_eq!(r.sun(), None);
    }

    #[test]
    fn only_whitelisted_events_are_forwarded() {
        use floorlight_protocol::{AttrValue, HaEvent};
        let mut c = Core::new();
        let e = |t: &str| HaEvent {
            event_type: t.into(),
            time_s: 1.0,
            data: AttrValue::Null,
        };
        let events = [
            e("state_changed"),
            e("hydronode_analysis"),
            e("call_service"),
            e("hydronode_incident"),
        ];
        let mut out = Vec::new();
        c.on_ha(
            HaEvents {
                events: &events,
                ..ev(&[], false, &[], None)
            },
            &mut out,
        );
        let types: Vec<&str> = out
            .iter()
            .filter_map(|m| match m {
                ServerMsg::HaEvent(e) => Some(&*e.event_type),
                _ => None,
            })
            .collect();
        assert_eq!(types, ["hydronode_analysis", "hydronode_incident"]);
    }

    fn connected_core() -> Core {
        let mut c = Core::new();
        let mut out = Vec::new();
        c.on_ha(
            ev(&[], false, &[], Some(ConnectionState::Connected)),
            &mut out,
        );
        c.on_ha(
            ev(
                &[add("light.a", "off"), add("light.b", "on")],
                true,
                &[],
                None,
            ),
            &mut out,
        );
        c
    }

    #[test]
    fn snapshot_becomes_snapshot_msg() {
        let mut c = Core::new();
        let mut out = Vec::new();
        c.on_ha(
            ev(
                &[add("light.a", "off"), add("light.b", "on")],
                true,
                &[],
                None,
            ),
            &mut out,
        );
        assert_eq!(
            out,
            vec![ServerMsg::Snapshot {
                entities: vec![(r("light.a"), st("off")), (r("light.b"), st("on"))]
            }]
        );
        assert_eq!(c.entity_count(), 2);
    }

    #[test]
    fn resync_snapshot_drops_vanished_entities() {
        let mut c = connected_core();
        let mut out = Vec::new();
        c.on_ha(ev(&[add("light.a", "on")], true, &[], None), &mut out);
        assert_eq!(c.entity_count(), 1);
    }

    #[test]
    fn known_change_is_forwarded_unknown_change_is_dropped() {
        let mut c = connected_core();
        let mut out = Vec::new();
        c.on_ha(
            ev(
                &[change("light.a", "on"), change("light.ghost", "on")],
                false,
                &[],
                None,
            ),
            &mut out,
        );
        assert_eq!(
            out,
            vec![ServerMsg::EntityDelta(vec![change("light.a", "on")])]
        );
        let mut out = Vec::new();
        c.on_ha(
            ev(&[change("light.ghost", "on")], false, &[], None),
            &mut out,
        );
        assert!(out.is_empty(), "nothing applied → nothing sent");
    }

    #[test]
    fn state_before_entities_before_results_and_only_on_change() {
        let mut c = connected_core();
        let mut out = Vec::new();
        let results = [(CommandId(4), CommandOutcome::Ok)];
        c.on_ha(
            ev(
                &[change("light.a", "on")],
                false,
                &results,
                Some(ConnectionState::Connected),
            ),
            &mut out,
        );
        assert_eq!(
            out,
            vec![
                ServerMsg::EntityDelta(vec![change("light.a", "on")]),
                ServerMsg::CommandResult {
                    id: CommandId(4),
                    outcome: CommandOutcome::Ok
                }
            ],
            "an unchanged state is not repeated"
        );
        let mut out = Vec::new();
        let rec = ConnectionState::Reconnecting {
            attempt: 1,
            retry_in_ms: 1000,
        };
        let results = [(
            CommandId(5),
            CommandOutcome::Err {
                code: "disconnected".into(),
                message: "".into(),
            },
        )];
        c.on_ha(ev(&[], false, &results, Some(rec)), &mut out);
        assert_eq!(out[0], ServerMsg::ConnectionState(rec));
        assert!(matches!(out[1], ServerMsg::CommandResult { .. }));
        assert_eq!(c.connection(), rec);
    }

    #[test]
    fn hello_gets_welcome_with_snapshot() {
        let mut c = connected_core();
        let mut out = Vec::new();
        let fwd = c.on_client(
            ClientMsg::Hello {
                version: PROTOCOL_VERSION,
            },
            &mut out,
        );
        assert!(fwd.is_none());
        assert_eq!(
            out[0],
            ServerMsg::Hello {
                version: PROTOCOL_VERSION,
                error: None
            }
        );
        assert_eq!(
            out[1],
            ServerMsg::ConnectionState(ConnectionState::Connected)
        );
        assert!(matches!(&out[2], ServerMsg::Snapshot { entities } if entities.len() == 2));
    }

    #[test]
    fn hello_before_upstream_sends_no_snapshot() {
        let mut c = Core::new();
        let mut out = Vec::new();
        c.on_client(
            ClientMsg::Hello {
                version: PROTOCOL_VERSION,
            },
            &mut out,
        );
        assert_eq!(out.len(), 2);
        assert_eq!(
            out[1],
            ServerMsg::ConnectionState(ConnectionState::Connecting)
        );
    }

    #[test]
    fn wrong_version_hello_is_refused() {
        let mut c = connected_core();
        let mut out = Vec::new();
        c.on_client(ClientMsg::Hello { version: 99 }, &mut out);
        assert!(matches!(
            &out[..],
            [ServerMsg::Hello { error: Some(_), .. }]
        ));
    }

    #[test]
    fn entity_list_request_goes_upstream() {
        let mut c = connected_core();
        let mut out = Vec::new();
        assert_eq!(
            c.on_client(ClientMsg::ListEntities { req: 5 }, &mut out),
            Some(Upstream::ListEntities(5))
        );
        assert!(out.is_empty());
    }

    #[test]
    fn registry_list_is_passed_on_and_denial_falls_back_to_states() {
        use floorlight_protocol::{AttrValue, EntityInfo, ListSource};
        let mut c = connected_core();
        // light.a gets a friendly name
        let mut out = Vec::new();
        c.on_ha(
            ev(
                &[EntityDiff::Change {
                    id: r("light.a"),
                    state: None,
                    set_attrs: vec![("friendly_name".into(), AttrValue::Str("Ceiling".into()))],
                    remove_attrs: vec![],
                    last_changed: None,
                    last_updated: None,
                }],
                false,
                &[],
                None,
            ),
            &mut out,
        );
        let info = EntityInfo {
            id: r("light.a"),
            name: "Ceiling".into(),
            device: Some("Hue".into()),
            device_id: None,
            platform: None,
            category: None,
            hidden: false,
            area: None,
        };
        let mut out = Vec::new();
        c.on_entity_list(1, Ok(vec![info.clone()]), &mut out);
        assert_eq!(
            out,
            vec![ServerMsg::EntityList {
                req: 1,
                source: ListSource::Registry,
                entities: vec![info],
            }]
        );
        let mut out = Vec::new();
        c.on_entity_list(2, Err("unauthorized".into()), &mut out);
        let [
            ServerMsg::EntityList {
                req: 2,
                source: ListSource::States,
                entities,
            },
        ] = &out[..]
        else {
            panic!("{out:?}")
        };
        let mut names: Vec<(&str, &str)> = entities
            .iter()
            .map(|e| (e.id.id.as_str(), &*e.name))
            .collect();
        names.sort_unstable();
        assert_eq!(names, [("light.a", "Ceiling"), ("light.b", "light.b")]);
    }

    #[test]
    fn command_is_forwarded() {
        let mut c = connected_core();
        let mut replica = Replica::new();
        let mut out = Vec::new();
        c.welcome(&mut out);
        for m in &out {
            replica.apply(m, 0);
        }
        let cmd = crate::toggle(&replica, &r("light.a")).unwrap();
        let msg = replica.command(cmd.clone(), 0);
        let mut out = Vec::new();
        let Some(Upstream::Command(id, fwd)) = c.on_client(msg, &mut out) else {
            panic!("a command goes upstream")
        };
        assert_eq!(fwd, cmd);
        assert_eq!(id, CommandId(1));
        assert!(out.is_empty());
    }

    /// P8.G.5: a player's sound settings are the config `number`/`switch`/`select`
    /// entities of its HA device, not hidden. Asked before the registry is known, the
    /// core fetches it once and answers when it arrives; after that, at once.
    #[test]
    fn device_controls_from_the_registry() {
        let mut c = connected_core();
        let e = |id: &str, name: &str, dev: &str, cat: Option<&str>, hidden: bool| EntityInfo {
            id: r(id),
            name: name.into(),
            device: None,
            device_id: Some(dev.into()),
            platform: Some("sonos".into()),
            category: cat.map(Into::into),
            hidden,
            area: None,
        };
        let list = vec![
            e("media_player.tv", "TV", "arc", None, false),
            e("number.arc_treble", "Treble", "arc", Some("config"), false),
            e("number.arc_bass", "Bass", "arc", Some("config"), false),
            e(
                "switch.arc_night",
                "Night sound",
                "arc",
                Some("config"),
                false,
            ),
            e(
                "switch.arc_light",
                "Status light",
                "arc",
                Some("config"),
                true,
            ),
            e(
                "sensor.arc_format",
                "Audio format",
                "arc",
                Some("diagnostic"),
                false,
            ),
            e("button.arc_cancel", "Cancel", "arc", Some("config"), false),
            e("number.move_bass", "Bass", "move", Some("config"), false),
        ];
        let ask = ClientMsg::GetDeviceControls {
            of: r("media_player.tv"),
        };
        let mut out = Vec::new();
        let up = c.on_client(ask.clone(), &mut out);
        assert!(out.is_empty());
        let Some(Upstream::ListEntities(req)) = up else {
            panic!("{up:?}")
        };
        // a second ask while waiting does not fetch again
        assert_eq!(c.on_client(ask.clone(), &mut out), None);
        c.on_entity_list(req, Ok(list), &mut out);
        let want = ServerMsg::DeviceControls {
            of: r("media_player.tv"),
            controls: vec![
                r("number.arc_bass"),
                r("switch.arc_night"),
                r("number.arc_treble"),
            ],
        };
        assert_eq!(
            out,
            vec![want.clone()],
            "no EntityList for the internal fetch"
        );
        // cached: answered at once
        let mut out = Vec::new();
        assert_eq!(c.on_client(ask, &mut out), None);
        assert_eq!(out, vec![want]);
        // an entity without a device has none
        let mut out = Vec::new();
        c.on_client(ClientMsg::GetDeviceControls { of: r("light.x") }, &mut out);
        assert_eq!(
            out,
            vec![ServerMsg::DeviceControls {
                of: r("light.x"),
                controls: vec![]
            }]
        );
    }
}
