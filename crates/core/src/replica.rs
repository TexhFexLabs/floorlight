//! Client replica: the only state the UI reads. Applies server messages and overlays
//! optimistic command results until the server confirms or rejects them.

use std::sync::Arc;

use floorlight_protocol::{
    ClientMsg, Command, CommandId, CommandOutcome, ConnectionState, DeviceInfo, DeviceKey,
    EntityDiff, EntityRef, EntityState, OptimisticPatch, ProfileView, Role, SaveOutcome, ServerMsg,
};

/// Home Assistant version and entity count reported by the core host (P8.3.3).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct HaInfo {
    pub version: Box<str>,
    pub entity_count: u32,
}

use crate::cache::{EntityCache, EntityKey, set_attr};

/// A pending command without confirmation is reverted after this time.
pub const COMMAND_TIMEOUT_MS: u64 = 5_000;

/// How many superseded in-flight commands per entity are remembered (rapid re-taps).
const MAX_SUPERSEDED: usize = 4;

/// The newest pending command for one entity.
#[derive(Debug)]
struct Pending {
    key: EntityKey,
    cmd: CommandId,
    deadline_ms: u64,
    /// Older commands for the same entity that are still in flight, with the state they
    /// would produce. Their confirmations are absorbed instead of flickering through.
    superseded: [Option<(CommandId, Arc<str>)>; MAX_SUPERSEDED],
}

/// The client-side view of all entities.
///
/// Rules:
/// - each entity has at most one optimistic overlay; a newer command replaces it;
/// - **confirm**: a state equal to the overlay drops it; no redraw unless the view changed;
/// - **take over**: a different state drops the overlay and marks the entity dirty;
/// - **revert**: an error result, a timeout or a non-connected state drops the overlay.
#[derive(Debug)]
pub struct Replica {
    cache: EntityCache,
    overlays: Vec<Option<EntityState>>,
    pending: Vec<Pending>,
    dirty: Vec<u64>,
    connection: ConnectionState,
    next_cmd: u32,
    scratch: Vec<EntityKey>,
    /// The role the core granted this session (`Welcome`); `None` before it arrives.
    role: Option<Role>,
    /// The paired device identity of this client (`Welcome`, P8.3.3); `None` for local UI.
    this_device: Option<DeviceInfo>,
    /// Home Assistant version and entity count (`HaInfo`, P8.3.3).
    ha_info: Option<HaInfo>,
    /// The core host's alerts (P8.5.1), most severe first, and a revision counter.
    alerts: Vec<floorlight_protocol::Alert>,
    alerts_rev: u32,
    /// The hub's app version (`HubInfo`, P6.1.1).
    hub_version: Option<Box<str>>,
    /// The client role's own link to the hub (`HubLink`, P6.1.1).
    hub_link: Option<ConnectionState>,
    /// The latest house document and its revision.
    house: Option<(u64, Box<str>)>,
    house_changed: bool,
    /// The document of the save in flight (base revision, doc).
    saving: Option<(u64, Box<str>)>,
    save_result: Option<(u64, SaveOutcome)>,
    /// The latest forwarded HA events, newest first (P4.3.2).
    events: std::collections::VecDeque<floorlight_protocol::HaEvent>,
    /// The history of the series this client asked for, kept current from its own
    /// deltas (P4.4.2).
    history: crate::history::HistoryStore,
    /// The server dashboards (P4.4.3) and a counter bumped on every change.
    dashboards: Option<floorlight_protocol::dash::Dashboards>,
    dashboards_rev: u32,
    /// The live sun from the core host (P5.2.1).
    sun: Option<floorlight_protocol::SunState>,
    /// The themes from the core host (P5.3.1) and a counter bumped on every change.
    theme: Option<floorlight_protocol::theme::ThemeSpec>,
    theme_rev: u32,
    /// This device's profile and a counter bumped on every one (phase 10).
    profile: Option<(Option<DeviceKey>, ProfileView)>,
    profile_rev: u32,
    profile_conflicts: u32,
    /// The hub's quick access list (P8.11.2).
    quick: Vec<EntityRef>,
    /// The sound and setup entities per player (`ServerMsg::DeviceControls`, P8.G.5).
    device_controls: Vec<(EntityRef, Vec<EntityRef>)>,
}

/// HA events the replica keeps.
pub const EVENT_RING: usize = 32;

impl Default for Replica {
    fn default() -> Self {
        Self::new()
    }
}

impl Replica {
    pub fn new() -> Self {
        Self {
            cache: EntityCache::new(),
            overlays: Vec::new(),
            pending: Vec::new(),
            dirty: Vec::new(),
            connection: ConnectionState::Connecting,
            next_cmd: 1,
            scratch: Vec::new(),
            role: None,
            this_device: None,
            ha_info: None,
            alerts: Vec::new(),
            alerts_rev: 0,
            hub_version: None,
            hub_link: None,
            house: None,
            house_changed: false,
            saving: None,
            save_result: None,
            events: std::collections::VecDeque::with_capacity(EVENT_RING),
            history: crate::history::HistoryStore::new(),
            dashboards: None,
            dashboards_rev: 0,
            sun: None,
            theme: None,
            theme_rev: 0,
            profile: None,
            profile_rev: 0,
            profile_conflicts: 0,
            quick: Vec::new(),
            device_controls: Vec::new(),
        }
    }

    /// Applies one message from the core or hub.
    pub fn apply(&mut self, msg: &ServerMsg, _now_ms: u64) {
        match msg {
            ServerMsg::Hello { .. }
            | ServerMsg::HouseRevision { .. }
            | ServerMsg::EntityList { .. }
            | ServerMsg::Devices(_)
            | ServerMsg::PairCode { .. }
            | ServerMsg::HubSettings(_)
            | ServerMsg::TestAnnounceResult { .. }
            | ServerMsg::CredentialsResult { .. }
            | ServerMsg::Heartbeat
            | ServerMsg::Artwork { .. }
            | ServerMsg::CameraSnapshot { .. }
            | ServerMsg::AssetStored { .. }
            | ServerMsg::Asset { .. }
            | ServerMsg::Refused { .. }
            | ServerMsg::ThemeImported { .. }
            | ServerMsg::Bundle { .. }
            | ServerMsg::BundlePreview(_)
            | ServerMsg::BundleApplied { .. }
            | ServerMsg::Backups(_)
            | ServerMsg::HaLoginState(_)
            | ServerMsg::RestoreFailed(_)
            | ServerMsg::HouseRefused(_)
            | ServerMsg::Profiles(_)
            | ServerMsg::DeviceDo(_) => {}
            ServerMsg::Profile { key, mine, view } => {
                if *mine {
                    self.profile = Some((*key, view.clone()));
                    self.profile_rev = self.profile_rev.wrapping_add(1);
                }
            }
            ServerMsg::ProfileConflict => {
                self.profile_conflicts = self.profile_conflicts.wrapping_add(1);
            }
            ServerMsg::DeviceControls { of, controls } => {
                self.device_controls.retain(|(e, _)| e != of);
                self.device_controls.push((of.clone(), controls.clone()));
            }
            ServerMsg::HubInfo { version } => self.hub_version = Some(version.clone()),
            ServerMsg::Alerts(list) => {
                self.alerts.clone_from(list);
                self.alerts_rev = self.alerts_rev.wrapping_add(1);
            }
            ServerMsg::HaInfo {
                version,
                entity_count,
            } => {
                self.ha_info = Some(HaInfo {
                    version: version.clone(),
                    entity_count: *entity_count,
                });
            }
            ServerMsg::HubLink(s) => {
                self.hub_link = Some(*s);
                // edits made while the hub is away wait for the next profile (ADR 0054)
                if *s != ConnectionState::Connected {
                    self.profile = None;
                }
            }
            ServerMsg::HaEvent(e) => {
                if self.events.len() == EVENT_RING {
                    self.events.pop_back();
                }
                self.events.push_front(e.clone());
            }
            ServerMsg::Sun(s) => self.sun = *s,
            ServerMsg::QuickList(l) => self.quick.clone_from(l),
            ServerMsg::Theme(t) => {
                self.theme = Some((**t).clone());
                self.theme_rev = self.theme_rev.wrapping_add(1);
            }
            ServerMsg::Dashboards(d) => {
                self.dashboards = Some(d.clone());
                self.dashboards_rev = self.dashboards_rev.wrapping_add(1);
            }
            ServerMsg::History(list) => {
                for h in list {
                    self.history.import(h);
                }
            }
            ServerMsg::Welcome { role, device, .. } => {
                self.role = Some(*role);
                self.this_device = device.clone();
                // a new session: its profile follows the welcome
                self.profile = None;
                // the UI asks for its series again in the new session
                self.history.clear();
                // a new session: a save in flight (or its answer) went down with the old
                // one; give it up so the editor can save again (review I3)
                if let Some((base, _)) = self.saving.take() {
                    self.save_result = Some((
                        base,
                        SaveOutcome::Failed {
                            message: "the connection was lost; save again".into(),
                        },
                    ));
                }
            }
            ServerMsg::House { rev, doc } => {
                if self.house.as_ref().is_none_or(|(r, _)| r != rev) {
                    self.house = Some((*rev, doc.clone()));
                    self.house_changed = true;
                }
            }
            ServerMsg::SaveResult {
                base_revision,
                outcome,
            } => {
                let sent = self.saving.take_if(|(b, _)| b == base_revision);
                if let (SaveOutcome::Saved { rev }, Some((_, doc))) = (outcome, sent) {
                    // our own document is the new revision; nothing to reload
                    self.house = Some((*rev, doc));
                }
                self.save_result = Some((*base_revision, outcome.clone()));
            }
            ServerMsg::ConnectionState(state) => {
                self.connection = *state;
                if *state != ConnectionState::Connected {
                    while !self.pending.is_empty() {
                        self.revert(self.pending.len() - 1);
                    }
                }
            }
            ServerMsg::CommandResult { id, outcome } => {
                if let CommandOutcome::Err { .. } = outcome {
                    if let Some(i) = self.pending.iter().position(|p| p.cmd == *id) {
                        self.revert(i);
                    } else {
                        for p in &mut self.pending {
                            for slot in &mut p.superseded {
                                if slot.as_ref().is_some_and(|(c, _)| c == id) {
                                    *slot = None;
                                }
                            }
                        }
                    }
                }
            }
            ServerMsg::Snapshot { entities } => {
                let mut changed = std::mem::take(&mut self.scratch);
                changed.clear();
                self.cache.replace_all(entities, &mut changed);
                for &key in &changed {
                    match self.cache.get(key).map(|s| s.state.clone()) {
                        Some(state) => self.reconcile(key, Some(&state)),
                        None => self.removed(key),
                    }
                }
                self.scratch = changed;
            }
            ServerMsg::EntityDelta(diffs) => {
                for diff in diffs {
                    self.record_history(diff);
                    let Some(key) = self.cache.apply(diff) else {
                        continue;
                    };
                    match diff {
                        EntityDiff::Add { state, .. } => self.reconcile(key, Some(&state.state)),
                        EntityDiff::Change { state, .. } => self.reconcile(key, state.as_ref()),
                        EntityDiff::Remove { .. } => self.removed(key),
                    }
                }
            }
        }
    }

    /// Records a command, applies its optimistic patch at once and returns the message to
    /// send.
    pub fn command(&mut self, cmd: Command, now_ms: u64) -> ClientMsg {
        let id = CommandId(self.next_cmd);
        self.next_cmd = self.next_cmd.wrapping_add(1).max(1);
        let Command::CallService {
            target, optimistic, ..
        } = &cmd;
        if let Some(patch) = optimistic
            && let Some(key) = self.cache.key_of(target)
            && let Some(base) = self.view_by_key(key)
        {
            let view = patched(base, patch);
            let deadline_ms = now_ms + COMMAND_TIMEOUT_MS;
            if let Some(p) = self.pending.iter_mut().find(|p| p.key == key) {
                let older = self.overlays[key.index()]
                    .as_ref()
                    .map(|o| (p.cmd, o.state.clone()));
                p.superseded.rotate_right(1);
                p.superseded[0] = older;
                p.cmd = id;
                p.deadline_ms = deadline_ms;
            } else {
                self.pending.push(Pending {
                    key,
                    cmd: id,
                    deadline_ms,
                    superseded: Default::default(),
                });
            }
            if self.overlays.len() <= key.index() {
                self.overlays.resize(key.index() + 1, None);
            }
            self.overlays[key.index()] = Some(view);
            self.mark(key);
        }
        ClientMsg::Command { id, cmd }
    }

    /// Reverts pending commands whose deadline has passed.
    pub fn tick(&mut self, now_ms: u64) {
        let mut i = self.pending.len();
        while i > 0 {
            i -= 1;
            if self.pending[i].deadline_ms <= now_ms {
                self.revert(i);
            }
        }
    }

    /// The state the UI shows: the optimistic overlay while pending, else the confirmed one.
    pub fn view(&self, id: &EntityRef) -> Option<&EntityState> {
        self.view_by_key(self.cache.key_of(id)?)
    }

    pub fn view_by_key(&self, key: EntityKey) -> Option<&EntityState> {
        self.overlays
            .get(key.index())
            .and_then(Option::as_ref)
            .or_else(|| self.cache.get(key))
    }

    pub fn key_of(&self, id: &EntityRef) -> Option<EntityKey> {
        self.cache.key_of(id)
    }

    pub fn id_of(&self, key: EntityKey) -> Option<&EntityRef> {
        self.cache.id_of(key)
    }

    /// The server dashboards, once the hub sent them (P4.4.3).
    pub fn dashboards(&self) -> Option<&floorlight_protocol::dash::Dashboards> {
        self.dashboards.as_ref()
    }

    /// The themes (P5.3.1); `None` until the core host sent them.
    pub fn theme(&self) -> Option<&floorlight_protocol::theme::ThemeSpec> {
        self.theme.as_ref()
    }

    /// Bumps whenever new themes arrive.
    /// The hub's quick access list (P8.11.2, ADR 0047).
    /// The sound and setup entities of `of`'s device, once the hub answered (P8.G.5).
    pub fn device_controls(&self, of: &EntityRef) -> Option<&[EntityRef]> {
        self.device_controls
            .iter()
            .find(|(e, _)| e == of)
            .map(|(_, c)| c.as_slice())
    }

    pub fn quick(&self) -> &[EntityRef] {
        &self.quick
    }

    pub fn theme_rev(&self) -> u32 {
        self.theme_rev
    }

    /// This device's profile (phase 10, ADR 0054) while the session with the hub stands:
    /// its key (`None` for an HA panel session without an id) and the view.
    pub fn profile(&self) -> Option<(Option<&DeviceKey>, &ProfileView)> {
        self.profile.as_ref().map(|(k, v)| (k.as_ref(), v))
    }

    /// Bumped on every profile of this device.
    pub fn profile_rev(&self) -> u32 {
        self.profile_rev
    }

    /// Bumped on every `ProfileConflict`: an edit lost against a newer one.
    pub fn profile_conflicts(&self) -> u32 {
        self.profile_conflicts
    }

    /// The live sun (P5.2.1); `None` until the core host knows HA's location.
    pub fn sun(&self) -> Option<floorlight_protocol::SunState> {
        self.sun
    }

    /// Bumps whenever new dashboards arrive.
    pub fn dashboards_rev(&self) -> u32 {
        self.dashboards_rev
    }

    /// The client's wall clock (Unix ms) for the history mirror's skew clamp (review C1).
    pub fn set_wall_clock(&mut self, unix_ms: u64) {
        self.history.set_now(unix_ms as f64 / 1000.0);
    }

    /// The history of the series this client asked for (P4.4.2).
    pub fn history(&self) -> &crate::history::HistoryStore {
        &self.history
    }

    /// A delta of a mirrored series goes into its bucket (the same bucketing as the core
    /// host). No allocation.
    fn record_history(&mut self, diff: &EntityDiff) {
        let (id, state, t) = match diff {
            EntityDiff::Add { id, state } => (id, &state.state, Some(state.last_updated)),
            EntityDiff::Change {
                id,
                state: Some(s),
                last_updated,
                last_changed,
                ..
            } => (id, s, last_updated.or(*last_changed)),
            _ => return,
        };
        let (Some(s), Some(t)) = (self.history.series(id), t) else {
            return;
        };
        if let Ok(v) = state.trim().parse::<f32>() {
            self.history.record(s, t, v);
        }
    }

    /// The latest forwarded HA events, newest first (at most [`EVENT_RING`]).
    pub fn events(&self) -> impl Iterator<Item = &floorlight_protocol::HaEvent> {
        self.events.iter()
    }

    /// Every known entity with the state the UI shows (overlays applied).
    pub fn entities(&self) -> impl Iterator<Item = (&EntityRef, &EntityState)> {
        self.cache
            .iter()
            .filter_map(|(k, id, _)| Some((id, self.view_by_key(k)?)))
    }

    pub fn connection(&self) -> ConnectionState {
        self.connection
    }

    /// The latest house document (RON) and its revision.
    pub fn house(&self) -> Option<(u64, &str)> {
        self.house.as_ref().map(|(r, d)| (*r, &**d))
    }

    /// `true` once after another revision of the house arrived.
    pub fn take_house_changed(&mut self) -> bool {
        std::mem::take(&mut self.house_changed)
    }

    /// Records a save of `doc` on top of `base` and returns the message to send.
    pub fn save_house(&mut self, base: u64, doc: Box<str>) -> ClientMsg {
        self.saving = Some((base, doc.clone()));
        ClientMsg::SaveHouse {
            base_revision: base,
            doc,
        }
    }

    /// `true` while a save waits for its result.
    pub fn is_saving(&self) -> bool {
        self.saving.is_some()
    }

    /// The result of the last save, once.
    pub fn take_save_result(&mut self) -> Option<(u64, SaveOutcome)> {
        self.save_result.take()
    }

    /// The role granted by the core or hub, once its `Welcome` arrived.
    pub fn role(&self) -> Option<Role> {
        self.role
    }

    /// This client's paired device info from the hub's `Welcome` (P8.3.3).
    pub fn this_device(&self) -> Option<&DeviceInfo> {
        self.this_device.as_ref()
    }

    /// Home Assistant version and entity count from the core host (P8.3.3).
    pub fn ha_info(&self) -> Option<&HaInfo> {
        self.ha_info.as_ref()
    }

    /// The core host's alerts, most severe first (P8.5.1, ADR 0043).
    pub fn alerts(&self) -> &[floorlight_protocol::Alert] {
        &self.alerts
    }

    /// Bumped on every `Alerts` message (the UI rebuilds what it derives from them).
    pub fn alerts_rev(&self) -> u32 {
        self.alerts_rev
    }

    /// The hub's app version, once it said (P6.1.1).
    pub fn hub_version(&self) -> Option<&str> {
        self.hub_version.as_deref()
    }

    /// The native client's link to its hub (P6.1.1); `None` outside the client role.
    pub fn hub_link(&self) -> Option<ConnectionState> {
        self.hub_link
    }

    pub fn is_pending(&self, key: EntityKey) -> bool {
        self.pending.iter().any(|p| p.key == key)
    }

    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// The earliest pending deadline, so the caller knows when to tick next.
    pub fn next_deadline_ms(&self) -> Option<u64> {
        self.pending.iter().map(|p| p.deadline_ms).min()
    }

    /// Appends every key whose view changed since the last drain, in key order, and clears
    /// the set. Reuses the caller's buffer.
    pub fn drain_dirty(&mut self, out: &mut Vec<EntityKey>) {
        for (w, bits) in self.dirty.iter_mut().enumerate() {
            let mut b = *bits;
            while b != 0 {
                let bit = b.trailing_zeros();
                out.push(EntityKey((w as u32) * 64 + bit));
                b &= b - 1;
            }
            *bits = 0;
        }
    }

    fn mark(&mut self, key: EntityKey) {
        let word = key.index() / 64;
        if self.dirty.len() <= word {
            self.dirty.resize(word + 1, 0);
        }
        self.dirty[word] |= 1 << (key.index() % 64);
    }

    /// The confirmed state of `key` changed; `state` is the state the change carried.
    fn reconcile(&mut self, key: EntityKey, state: Option<&Arc<str>>) {
        let Some(i) = self.pending.iter().position(|p| p.key == key) else {
            self.mark(key);
            return;
        };
        // An attribute-only change keeps the overlay.
        let Some(state) = state else { return };
        let overlay = self.overlays[key.index()].as_ref();
        if overlay.is_some_and(|o| o.state == *state) {
            let same = match (overlay, self.cache.get(key)) {
                (Some(o), Some(c)) => o.state == c.state && o.attributes == c.attributes,
                _ => false,
            };
            self.pending.swap_remove(i);
            self.overlays[key.index()] = None;
            if !same {
                self.mark(key);
            }
        } else if let Some(slot) = self.pending[i]
            .superseded
            .iter_mut()
            .find(|s| s.as_ref().is_some_and(|(_, st)| st == state))
        {
            // The confirmation of an older command: absorb it, keep showing the newest.
            *slot = None;
        } else {
            self.pending.swap_remove(i);
            self.overlays[key.index()] = None;
            self.mark(key);
        }
    }

    fn removed(&mut self, key: EntityKey) {
        if let Some(i) = self.pending.iter().position(|p| p.key == key) {
            self.pending.swap_remove(i);
        }
        if let Some(o) = self.overlays.get_mut(key.index()) {
            *o = None;
        }
        self.mark(key);
    }

    fn revert(&mut self, i: usize) {
        let p = self.pending.swap_remove(i);
        self.overlays[p.key.index()] = None;
        self.mark(p.key);
    }
}

fn patched(base: &EntityState, patch: &OptimisticPatch) -> EntityState {
    let mut view = base.clone();
    if let Some(state) = &patch.state {
        view.state = state.clone();
    }
    for (k, v) in &patch.set_attrs {
        set_attr(&mut view.attributes, k, v);
    }
    view
}

/// A toggle command for any on/off entity (`{domain}.turn_on` / `turn_off`), relative to the current
/// view, so a second tap while the first is pending toggles back.
/// Returns `None` for unknown entities and states other than `on` / `off`.
pub fn toggle(replica: &Replica, id: &EntityRef) -> Option<Command> {
    let (service, next) = match &*replica.view(id)?.state {
        "on" => ("turn_off", "off"),
        "off" => ("turn_on", "on"),
        _ => return None,
    };
    Some(Command::CallService {
        domain: id.domain().into(),
        service: service.into(),
        target: id.clone(),
        data: Vec::new(),
        optimistic: Some(OptimisticPatch {
            state: Some(Arc::from(next)),
            set_attrs: Vec::new(),
        }),
    })
}

#[cfg(test)]
mod tests {

    /// Review C1: a quiet series imported from the host must not freeze the mirror.
    #[test]
    fn mirror_follows_the_wall_clock_not_an_old_series() {
        let now = 1_795_953_600.0_f64;
        let mut rep = Replica::new();
        rep.set_wall_clock((now * 1000.0) as u64);
        let quiet_end = ((now - 5.0 * 3600.0) / 60.0) as u32;
        let cpu_end = (now / 60.0) as u32 - 1;
        let one = |id: &str, end: u32| floorlight_protocol::SeriesHistory {
            id: r(id),
            end_minute: end,
            buckets: vec![[1.0, 1.0, 1.0]],
        };
        rep.apply(
            &ServerMsg::History(vec![
                one("sensor.quiet", quiet_end),
                one("sensor.cpu", cpu_end),
            ]),
            0,
        );
        for m in 0..5u32 {
            let t = now + f64::from(m) * 60.0;
            rep.set_wall_clock((t * 1000.0) as u64);
            rep.apply(
                &ServerMsg::EntityDelta(vec![EntityDiff::Change {
                    id: r("sensor.cpu"),
                    state: Some(Arc::from("42")),
                    set_attrs: vec![],
                    remove_attrs: vec![],
                    last_changed: Some(t),
                    last_updated: Some(t),
                }]),
                0,
            );
        }
        let s = rep.history().series(&r("sensor.cpu")).unwrap();
        assert_eq!(rep.history().buckets(s).0, ((now + 240.0) / 60.0) as u32);
    }

    #[test]
    fn events_are_a_ring_newest_first() {
        let mut rep = Replica::new();
        for i in 0..40 {
            rep.apply(
                &ServerMsg::HaEvent(floorlight_protocol::HaEvent {
                    event_type: "hydronode_analysis".into(),
                    time_s: f64::from(i),
                    data: floorlight_protocol::AttrValue::Null,
                }),
                0,
            );
        }
        let times: Vec<f64> = rep.events().map(|e| e.time_s).collect();
        assert_eq!(times.len(), EVENT_RING);
        assert_eq!(times[0], 39.0);
        assert_eq!(times[EVENT_RING - 1], 8.0);
    }
    use std::sync::Arc;

    use floorlight_protocol::{
        ClientMsg, CommandOutcome, ConnectionState, EntityDiff, EntityRef, EntityState, ServerMsg,
        SourceId,
    };

    use super::*;

    fn r(id: &str) -> EntityRef {
        EntityRef::new(SourceId(0), id)
    }

    fn st(state: &str) -> EntityState {
        EntityState {
            state: state.into(),
            attributes: vec![],
            last_changed: 0.0,
            last_updated: 0.0,
        }
    }

    fn delta(id: &str, state: &str) -> ServerMsg {
        ServerMsg::EntityDelta(vec![EntityDiff::Change {
            id: r(id),
            state: Some(Arc::from(state)),
            set_attrs: vec![],
            remove_attrs: vec![],
            last_changed: Some(1.0),
            last_updated: Some(1.0),
        }])
    }

    #[test]
    fn replica_holds_the_latest_house() {
        let mut rep = Replica::new();
        assert_eq!(rep.house(), None);
        let house = |rev: u64, doc: &str| ServerMsg::House {
            rev,
            doc: doc.into(),
        };
        rep.apply(&house(1, "one"), 0);
        assert_eq!(rep.house(), Some((1, "one")));
        assert!(rep.take_house_changed());
        assert!(!rep.take_house_changed());
        // the same revision again changes nothing
        rep.apply(&house(1, "one"), 0);
        assert!(!rep.take_house_changed());
        // our own save becomes the new revision without a reload
        let msg = rep.save_house(1, "two".into());
        assert!(matches!(
            msg,
            ClientMsg::SaveHouse {
                base_revision: 1,
                ..
            }
        ));
        assert!(rep.is_saving());
        rep.apply(
            &ServerMsg::SaveResult {
                base_revision: 1,
                outcome: SaveOutcome::Saved { rev: 2 },
            },
            0,
        );
        assert_eq!(rep.house(), Some((2, "two")));
        assert!(!rep.take_house_changed());
        assert!(!rep.is_saving());
        assert_eq!(
            rep.take_save_result(),
            Some((1, SaveOutcome::Saved { rev: 2 }))
        );
        // a conflict keeps the hub's house
        rep.save_house(2, "mine".into());
        rep.apply(&house(3, "theirs"), 0);
        rep.apply(
            &ServerMsg::SaveResult {
                base_revision: 2,
                outcome: SaveOutcome::Conflict { current: 3 },
            },
            0,
        );
        assert_eq!(rep.house(), Some((3, "theirs")));
    }

    /// Review I3: a new session (`Welcome` after a reconnect) means a save in flight and
    /// its answer are lost; the replica gives it up, so the editor can save again.
    #[test]
    fn a_new_session_fails_the_save_in_flight() {
        let mut rep = Replica::new();
        rep.save_house(5, "mine".into());
        rep.apply(
            &ServerMsg::Welcome {
                role: Role::Admin,
                house_rev: 5,
                device: None,
            },
            0,
        );
        assert!(!rep.is_saving(), "the next save is sent at once");
        assert!(matches!(
            rep.take_save_result(),
            Some((5, SaveOutcome::Failed { .. }))
        ));
        // without a save in flight a Welcome reports nothing
        rep.apply(
            &ServerMsg::Welcome {
                role: Role::Admin,
                house_rev: 5,
                device: None,
            },
            0,
        );
        assert_eq!(rep.take_save_result(), None);
    }

    #[test]
    fn welcome_sets_the_role() {
        let mut rep = Replica::new();
        assert_eq!(rep.role(), None);
        rep.apply(
            &ServerMsg::Welcome {
                role: Role::Viewer,
                house_rev: 1,
                device: None,
            },
            0,
        );
        assert_eq!(rep.role(), Some(Role::Viewer));
    }

    /// A connected replica with `light.a` = "off".
    fn replica() -> Replica {
        let mut rep = Replica::new();
        rep.apply(&ServerMsg::ConnectionState(ConnectionState::Connected), 0);
        rep.apply(
            &ServerMsg::Snapshot {
                entities: vec![(r("light.a"), st("off"))],
            },
            0,
        );
        rep.drain_dirty(&mut Vec::new());
        rep
    }

    fn view(rep: &Replica) -> &str {
        &rep.view(&r("light.a")).unwrap().state
    }

    fn dirty(rep: &mut Replica) -> Vec<EntityKey> {
        let mut out = Vec::new();
        rep.drain_dirty(&mut out);
        out
    }

    fn send_toggle(rep: &mut Replica, now: u64) -> CommandId {
        let cmd = super::toggle(rep, &r("light.a")).unwrap();
        match rep.command(cmd, now) {
            ClientMsg::Command { id, .. } => id,
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn snapshot_marks_dirty() {
        let mut rep = Replica::new();
        rep.apply(
            &ServerMsg::Snapshot {
                entities: vec![(r("light.a"), st("off"))],
            },
            0,
        );
        assert_eq!(dirty(&mut rep), vec![rep.key_of(&r("light.a")).unwrap()]);
        assert!(dirty(&mut rep).is_empty());
    }

    #[test]
    fn optimistic_applies_immediately() {
        let mut rep = replica();
        let key = rep.key_of(&r("light.a")).unwrap();
        send_toggle(&mut rep, 0);
        assert_eq!(view(&rep), "on");
        assert_eq!(dirty(&mut rep), vec![key]);
        assert!(rep.is_pending(key));
    }

    #[test]
    fn command_message_carries_service() {
        let rep = replica();
        let cmd = toggle(&rep, &r("light.a")).unwrap();
        let Command::CallService {
            domain,
            service,
            optimistic,
            ..
        } = &cmd;
        assert_eq!((&**domain, &**service), ("light", "turn_on"));
        assert_eq!(optimistic.as_ref().unwrap().state.as_deref(), Some("on"));
    }

    #[test]
    fn command_ids_are_unique() {
        let mut rep = replica();
        let a = send_toggle(&mut rep, 0);
        let b = send_toggle(&mut rep, 0);
        assert_ne!(a, b);
    }

    #[test]
    fn confirm_keeps_view_and_not_dirty() {
        let mut rep = replica();
        let key = rep.key_of(&r("light.a")).unwrap();
        send_toggle(&mut rep, 0);
        dirty(&mut rep);
        rep.apply(&delta("light.a", "on"), 100);
        assert_eq!(view(&rep), "on");
        assert!(dirty(&mut rep).is_empty());
        assert!(!rep.is_pending(key));
    }

    #[test]
    fn ok_result_alone_keeps_overlay() {
        let mut rep = replica();
        let id = send_toggle(&mut rep, 0);
        dirty(&mut rep);
        rep.apply(
            &ServerMsg::CommandResult {
                id,
                outcome: CommandOutcome::Ok,
            },
            50,
        );
        assert_eq!(view(&rep), "on");
        assert!(dirty(&mut rep).is_empty());
    }

    #[test]
    fn error_reverts() {
        let mut rep = replica();
        let key = rep.key_of(&r("light.a")).unwrap();
        let id = send_toggle(&mut rep, 0);
        dirty(&mut rep);
        let err = CommandOutcome::Err {
            code: "home_assistant_error".into(),
            message: "x".into(),
        };
        rep.apply(&ServerMsg::CommandResult { id, outcome: err }, 50);
        assert_eq!(view(&rep), "off");
        assert_eq!(dirty(&mut rep), vec![key]);
    }

    #[test]
    fn timeout_reverts_after_5000ms() {
        let mut rep = replica();
        send_toggle(&mut rep, 1000);
        dirty(&mut rep);
        rep.tick(1000 + COMMAND_TIMEOUT_MS - 1);
        assert_eq!(view(&rep), "on");
        assert!(dirty(&mut rep).is_empty());
        rep.tick(1000 + COMMAND_TIMEOUT_MS);
        assert_eq!(view(&rep), "off");
        assert_eq!(dirty(&mut rep).len(), 1);
    }

    #[test]
    fn foreign_change_takes_over() {
        let mut rep = replica();
        let key = rep.key_of(&r("light.a")).unwrap();
        send_toggle(&mut rep, 0);
        dirty(&mut rep);
        rep.apply(&delta("light.a", "unavailable"), 10);
        assert_eq!(view(&rep), "unavailable");
        assert!(!rep.is_pending(key));
        assert_eq!(dirty(&mut rep), vec![key]);
    }

    #[test]
    fn attribute_only_change_keeps_overlay() {
        let mut rep = replica();
        let key = rep.key_of(&r("light.a")).unwrap();
        send_toggle(&mut rep, 0);
        dirty(&mut rep);
        rep.apply(
            &ServerMsg::EntityDelta(vec![EntityDiff::Change {
                id: r("light.a"),
                state: None,
                set_attrs: vec![("friendly_name".into(), floorlight_protocol::AttrValue::Null)],
                remove_attrs: vec![],
                last_changed: None,
                last_updated: Some(2.0),
            }]),
            10,
        );
        assert_eq!(view(&rep), "on");
        assert!(rep.is_pending(key));
    }

    #[test]
    fn double_tap_toggles_from_optimistic_state() {
        let mut rep = replica();
        send_toggle(&mut rep, 0);
        let second = toggle(&rep, &r("light.a")).unwrap();
        let Command::CallService {
            service,
            optimistic,
            ..
        } = &second;
        assert_eq!(&**service, "turn_off");
        assert_eq!(optimistic.as_ref().unwrap().state.as_deref(), Some("off"));
        rep.command(second, 10);
        assert_eq!(view(&rep), "off");
    }

    #[test]
    fn double_tap_confirmations_do_not_flicker() {
        let mut rep = replica();
        let key = rep.key_of(&r("light.a")).unwrap();
        send_toggle(&mut rep, 0); // optimistic on
        send_toggle(&mut rep, 10); // optimistic off
        dirty(&mut rep);
        // HA executes turn_on first: the intermediate "on" must not show.
        rep.apply(&delta("light.a", "on"), 100);
        assert_eq!(view(&rep), "off");
        assert!(dirty(&mut rep).is_empty());
        assert!(rep.is_pending(key));
        // Then turn_off: confirms the newest command.
        rep.apply(&delta("light.a", "off"), 150);
        assert_eq!(view(&rep), "off");
        assert!(dirty(&mut rep).is_empty());
        assert!(!rep.is_pending(key));
    }

    #[test]
    fn superseded_command_error_keeps_newest_overlay() {
        let mut rep = replica();
        let first = send_toggle(&mut rep, 0);
        send_toggle(&mut rep, 10);
        dirty(&mut rep);
        let err = CommandOutcome::Err {
            code: "e".into(),
            message: "m".into(),
        };
        rep.apply(
            &ServerMsg::CommandResult {
                id: first,
                outcome: err,
            },
            20,
        );
        assert_eq!(view(&rep), "off");
        assert!(rep.is_pending(rep.key_of(&r("light.a")).unwrap()));
        // the superseded "on" is no longer tolerated: a real "on" now takes over
        rep.apply(&delta("light.a", "on"), 30);
        assert_eq!(view(&rep), "on");
    }

    #[test]
    fn disconnect_reverts_pending() {
        let mut rep = replica();
        send_toggle(&mut rep, 0);
        dirty(&mut rep);
        rep.apply(
            &ServerMsg::ConnectionState(ConnectionState::Reconnecting {
                attempt: 1,
                retry_in_ms: 1000,
            }),
            10,
        );
        assert_eq!(view(&rep), "off");
        assert_eq!(dirty(&mut rep).len(), 1);
        assert_eq!(
            rep.connection(),
            ConnectionState::Reconnecting {
                attempt: 1,
                retry_in_ms: 1000
            }
        );
    }

    #[test]
    fn resync_snapshot_reconciles_pending() {
        let mut rep = replica();
        let key = rep.key_of(&r("light.a")).unwrap();
        send_toggle(&mut rep, 0);
        dirty(&mut rep);
        rep.apply(
            &ServerMsg::Snapshot {
                entities: vec![(r("light.a"), st("on"))],
            },
            10,
        );
        assert_eq!(view(&rep), "on");
        assert!(!rep.is_pending(key));
        assert!(
            dirty(&mut rep).is_empty(),
            "snapshot equal to the optimistic view is not a change"
        );
    }

    #[test]
    fn removed_entity_drops_overlay() {
        let mut rep = replica();
        send_toggle(&mut rep, 0);
        rep.apply(
            &ServerMsg::EntityDelta(vec![EntityDiff::Remove { id: r("light.a") }]),
            10,
        );
        assert!(rep.view(&r("light.a")).is_none());
        rep.tick(COMMAND_TIMEOUT_MS * 2); // must not panic
    }

    #[test]
    fn toggle_uses_the_entity_domain() {
        let mut rep = replica();
        rep.apply(
            &ServerMsg::EntityDelta(vec![EntityDiff::Add {
                id: r("input_boolean.a"),
                state: st("off"),
            }]),
            0,
        );
        let Some(Command::CallService {
            domain, service, ..
        }) = toggle(&rep, &r("input_boolean.a"))
        else {
            panic!("an on/off entity toggles");
        };
        assert_eq!((&*domain, &*service), ("input_boolean", "turn_on"));
    }

    #[test]
    fn toggle_unavailable_or_unknown_is_none() {
        let mut rep = replica();
        rep.apply(&delta("light.a", "unavailable"), 0);
        assert!(toggle(&rep, &r("light.a")).is_none());
        assert!(toggle(&rep, &r("light.missing")).is_none());
    }

    /// Phase 10: the own profile is kept, another device's is not; a new session or a
    /// lost hub link forgets it until the next one arrives.
    #[test]
    fn profile_follows_session() {
        use floorlight_protocol::{FieldKey, Profile};
        let mut r = Replica::new();
        let mut own = Profile::default();
        own.values.insert(FieldKey::Language, "de".into());
        let view = ProfileView {
            own,
            house: "home".into(),
            ..ProfileView::default()
        };
        let key = Some(DeviceKey::Local);
        r.apply(
            &ServerMsg::Profile {
                key: Some(DeviceKey::Browser([1; 16])),
                mine: false,
                view: ProfileView::default(),
            },
            0,
        );
        assert!(r.profile().is_none(), "an admin's look at another device");
        r.apply(
            &ServerMsg::Profile {
                key,
                mine: true,
                view: view.clone(),
            },
            0,
        );
        assert_eq!(r.profile(), Some((Some(&DeviceKey::Local), &view)));
        assert_eq!(r.profile_rev(), 1);
        r.apply(&ServerMsg::ProfileConflict, 0);
        assert_eq!(r.profile_conflicts(), 1);
        r.apply(&ServerMsg::HubLink(ConnectionState::Disconnected), 0);
        assert!(r.profile().is_none());
        r.apply(
            &ServerMsg::Profile {
                key,
                mine: true,
                view,
            },
            0,
        );
        r.apply(
            &ServerMsg::Welcome {
                role: Role::Admin,
                house_rev: 1,
                device: None,
            },
            0,
        );
        assert!(r.profile().is_none());
    }
}
