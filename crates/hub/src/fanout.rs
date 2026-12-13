//! The sans-io router between the [`Core`] and its sessions (plan D1, D5).
//!
//! One session per connected client: the in-process UI (`Lane::Local`, always admin) and
//! any number of remote clients (`Lane::Remote`). The router
//! - checks every client message against the session's role,
//! - gives each command and entity-list request a hub-wide id and maps the result back to
//!   the session that sent it (two clients may use the same `CommandId`),
//! - broadcasts state (connection, snapshots, deltas, house revisions) to every greeted
//!   session and sends replies to their sender only,
//! - never waits for a session: a full outlet marks the session desynced, and it gets the
//!   connection state and a fresh snapshot once it has room again (phase 1 review M1).
//!
//! The I/O loop is the only owner, so there are no locks.

use std::ops::ControlFlow;

use floorlight_core::{Core, SendError, ServerEnd, Upstream};
use floorlight_protocol::{
    ClientMsg, CommandId, CommandOutcome, DeviceActionKind, DeviceDoKind, DeviceId, DeviceInfo,
    DeviceKey, DeviceKind, HubSettings, ProfileEntry, ProfileView, Role, Secret, ServerMsg, Values,
};

use crate::profiles::{ProfileStore, SetError, Writer};
use crate::roles;

/// Messages a remote session may have queued before it counts as stalled.
pub const SESSION_QUEUE: usize = 256;

/// Requests waiting for their result; beyond this the oldest are forgotten (their sender
/// times out on its own, `COMMAND_TIMEOUT_MS`).
const MAX_PENDING: usize = 4096;

/// A session on the hub.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct SessionId(pub u32);

/// Where a session's messages go. Sending never blocks.
pub trait Outlet {
    fn try_send(&mut self, msg: ServerMsg) -> Result<(), SendError>;
}

/// A session's outgoing side.
enum Out {
    Local(ServerEnd),
    Remote(Box<dyn Outlet>),
}

impl Out {
    fn try_send(&mut self, msg: ServerMsg) -> Result<(), SendError> {
        match self {
            Self::Local(end) => end.send(msg),
            Self::Remote(o) => o.try_send(msg),
        }
    }
}

/// Where a client message goes after the role check.
#[derive(Clone, Debug, PartialEq)]
pub enum Routed {
    /// To Home Assistant, with the hub-wide id.
    Upstream(Upstream),
    /// To the hub host (device management); the host answers with [`Fanout::send_to`].
    Admin(SessionId, AdminRequest),
    /// To the house host: an admin saves the whole house on top of `base`. The host answers
    /// with `SaveResult` and, on success, calls [`Fanout::house_saved`].
    SaveHouse {
        session: SessionId,
        base: u64,
        doc: Box<str>,
    },
    /// To the core host: the artwork of a media player (P4.2.1). The host answers with
    /// [`Fanout::send_to`].
    Artwork {
        session: SessionId,
        entity: floorlight_protocol::EntityRef,
    },
    /// To the core host: a camera's snapshot (protocol 6, ADR 0068), answered with
    /// [`Fanout::send_to`].
    Camera {
        session: SessionId,
        entity: floorlight_protocol::EntityRef,
        /// A viewer asks: answer only for a camera placed in the house (owner decision
        /// E2, 2026-12-13); controllers and admins may see every camera the core knows.
        placed_only: bool,
    },
    /// To the core host: store an image in the asset store (protocol 6, admin; the role
    /// check already ran), answered with [`Fanout::send_to`].
    PutAsset {
        session: SessionId,
        req: u32,
        bytes: Vec<u8>,
    },
    /// To the core host: a stored asset (protocol 6), answered with [`Fanout::send_to`].
    GetAsset { session: SessionId, id: Box<str> },
    /// To the core host: the 24 h history of these entities (P4.4.2), answered with
    /// [`Fanout::send_to`].
    History {
        session: SessionId,
        entities: Vec<floorlight_protocol::EntityRef>,
    },
    /// To the core host: an admin changed the defaults for every device (phase 10, ADR
    /// 0054); the host writes them to `hub.toml` (`[device_defaults]`). Every session
    /// already has its new profile.
    Defaults(Values),
    /// To the core host: a test announcement on the speaker of the device that sent it
    /// (P10.6.5); `view` is that device's profile for the served house.
    TestAnnounce {
        session: SessionId,
        view: Box<ProfileView>,
    },
}

/// Hub-level requests from admin sessions.
#[derive(Clone, Debug, PartialEq)]
pub enum AdminRequest {
    ListDevices,
    /// Every device with a profile (phase 10): the host adds the paired devices from its
    /// registry and answers with [`Fanout::profile_entries`].
    ListProfiles,
    RevokeDevice(DeviceId),
    IssueCode(Role),
    GetHubSettings,
    SetHubSettings(HubSettings),
    SetHaCredentials {
        url: Box<str>,
        token: Secret,
    },
    /// New server dashboards (P4.4.3): the host stores them, then calls
    /// [`Fanout::set_dashboards`].
    SetDashboards(floorlight_protocol::dash::Dashboards),
    /// A user theme file (P6.1.1): the host validates, stores and reloads, then answers
    /// `ThemeImported`.
    ImportTheme {
        file_name: Box<str>,
        text: Box<str>,
    },
    /// Bundles (P6.1.2): the host builds, previews or applies them.
    ExportBundle {
        with_secrets: bool,
    },
    ImportBundle {
        bytes: Vec<u8>,
        with_secrets: bool,
        apply: bool,
    },
    /// House backups (P6.1.3): the core host owns the house file.
    ListBackups,
    RestoreBackup(Box<str>),
    /// Serve another house of the houses folder, by file stem (P7.6.3).
    SelectHouse(Box<str>),
    /// The HA login flow (P6.2.1).
    HaLogin {
        url: Box<str>,
        username: Box<str>,
        password: Secret,
    },
    HaLoginMfa(Secret),
    HaLoginCancel,
}

/// How a session reached the hub, for the credential guard (P3.1.6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Transport {
    /// TLS on this connection, or a proxy on the hub machine that says it got HTTPS.
    pub secure: bool,
    /// The hub machine itself, not through a proxy.
    pub local: bool,
}

impl Transport {
    /// The in-process UI.
    pub const LOCAL: Self = Self {
        secure: false,
        local: true,
    };

    /// HA credentials may only come over TLS or from the hub machine itself.
    pub fn credentials_allowed(self) -> bool {
        self.secure || self.local
    }
}

/// How a session is connected.
pub enum Lane {
    /// The in-process UI of `standalone` / `hub+app`. Always `admin`: it is the owner's
    /// own screen on the core host.
    Local(ServerEnd),
    /// A WebSocket client; the outlet is its bounded queue (capacity [`SESSION_QUEUE`]).
    Remote(Box<dyn Outlet>),
}

struct Session {
    id: SessionId,
    role: Role,
    outlet: Out,
    /// The paired device behind a remote session (closed when it is revoked).
    device: Option<DeviceId>,
    /// Full device info for remote sessions (sent in `Welcome`, P8.3.3).
    device_info: Option<floorlight_protocol::DeviceInfo>,
    transport: Transport,
    /// Answered `Hello`: receives broadcasts.
    greeted: bool,
    /// A message was dropped on a full outlet; resync before anything else.
    desynced: bool,
    /// The newest `House` dropped while desynced; sent with the resync (review I5).
    lost_house: Option<ServerMsg>,
    /// The newest `SaveResult` dropped while desynced; sent with the resync, so the
    /// editor learns how its save went (review I5, I3).
    lost_reply: Option<ServerMsg>,
    /// The newest `Dashboards` dropped while desynced (P4.4.3).
    lost_dash: Option<ServerMsg>,
    lost_theme: Option<ServerMsg>,
    lost_quick: Option<ServerMsg>,
    lost_profile: Option<ServerMsg>,
    /// The device whose profile this session uses (ADR 0054): `Local` for the in-process
    /// UI, `Paired` for a paired client, `Browser` for an HA panel browser after
    /// `Identify`; `None` for an HA panel session without an id.
    key: Option<DeviceKey>,
    /// An HA panel session (ingress) and the HA user who opened it.
    ingress: Option<Box<str>>,
}

/// A request in flight upstream: the hub-wide id and who asked under which id.
#[derive(Clone, Copy)]
struct Pending {
    global: u32,
    session: SessionId,
    client: u32,
}

/// The session router. See the module docs.
pub struct Fanout {
    sessions: Vec<Session>,
    next_session: u32,
    next_global: u32,
    commands: Vec<Pending>,
    lists: Vec<Pending>,
    /// The current house document and its revision.
    house: Option<(u64, Box<str>)>,
    /// The server dashboards (P4.4.3), sent after `House` on hello.
    dashboards: Option<floorlight_protocol::dash::Dashboards>,
    /// The themes (P5.3.1), sent after `Dashboards` on hello.
    theme: Option<floorlight_protocol::theme::ThemeSpec>,
    /// The quick access list (P8.11.2), sent after the themes on hello while not empty.
    quick: Vec<floorlight_protocol::EntityRef>,
    scratch: Vec<ServerMsg>,
    gone: Vec<SessionId>,
    /// The device profiles (phase 10); without a store the profile requests are refused.
    profiles: Option<ProfileStore>,
    /// Unix milliseconds, for the profiles' last-seen times.
    clock: fn() -> u64,
    /// The served house's file stem: per-house profile values belong to it.
    house_stem: Box<str>,
    /// The last test announcement per device (Unix ms), for [`TEST_ANNOUNCE_GAP_MS`].
    last_test: Vec<(DeviceKey, u64)>,
}

/// The least time between two test announcements of one device (review I1): a device must
/// not be able to make a speaker talk in a loop.
pub const TEST_ANNOUNCE_GAP_MS: u64 = 10_000;

impl Default for Fanout {
    fn default() -> Self {
        Self::new()
    }
}

/// Entity state a resync snapshot already covers.
fn covered(msg: &ServerMsg) -> bool {
    matches!(
        msg,
        ServerMsg::Snapshot { .. }
            | ServerMsg::EntityDelta(_)
            | ServerMsg::ConnectionState(_)
            | ServerMsg::Sun(_)
            | ServerMsg::Alerts(_)
    )
}

impl Session {
    /// Sends one message; `Err` means the peer is gone.
    fn push(&mut self, msg: ServerMsg, core: &Core) -> Result<(), ()> {
        if self.desynced {
            if !self.try_resync(core)? {
                self.keep_for_resync(msg);
                return Ok(());
            }
            if covered(&msg) {
                return Ok(());
            }
        }
        // only what a snapshot does not cover is kept for the resync (no clone otherwise)
        let keep = matches!(
            msg,
            ServerMsg::House { .. }
                | ServerMsg::SaveResult { .. }
                | ServerMsg::Dashboards(_)
                | ServerMsg::Theme(_)
                | ServerMsg::QuickList(_)
                | ServerMsg::Profile { mine: true, .. }
        )
        .then(|| msg.clone());
        match self.outlet.try_send(msg) {
            Ok(()) => Ok(()),
            Err(SendError::Full) => {
                if !self.desynced {
                    tracing::warn!(session = self.id.0, "session queue full; it will resync");
                }
                self.desynced = true;
                if let Some(m) = keep {
                    self.keep_for_resync(m);
                }
                Ok(())
            }
            Err(SendError::Closed) => Err(()),
        }
    }

    /// Remembers what a snapshot does not cover: the newest house and save result.
    fn keep_for_resync(&mut self, msg: ServerMsg) {
        match msg {
            ServerMsg::House { .. } => self.lost_house = Some(msg),
            ServerMsg::SaveResult { .. } => self.lost_reply = Some(msg),
            ServerMsg::Dashboards(_) => self.lost_dash = Some(msg),
            ServerMsg::Theme(_) => self.lost_theme = Some(msg),
            ServerMsg::QuickList(_) => self.lost_quick = Some(msg),
            ServerMsg::Profile { mine: true, .. } => self.lost_profile = Some(msg),
            _ => {}
        }
    }

    /// Sends the connection state and a fresh snapshot. `Ok(false)`: still no room.
    fn try_resync(&mut self, core: &Core) -> Result<bool, ()> {
        match self
            .outlet
            .try_send(ServerMsg::ConnectionState(core.connection()))
        {
            Ok(()) => {}
            Err(SendError::Full) => return Ok(false),
            Err(SendError::Closed) => return Err(()),
        }
        match self.outlet.try_send(ServerMsg::Snapshot {
            entities: core.snapshot(),
        }) {
            Ok(()) => {}
            Err(SendError::Full) => return Ok(false),
            Err(SendError::Closed) => return Err(()),
        }
        // the sun is current state like the snapshot (P5.2.1)
        if let Some(sun) = core.sun() {
            match self.outlet.try_send(ServerMsg::Sun(Some(sun))) {
                Ok(()) => {}
                Err(SendError::Full) => return Ok(false),
                Err(SendError::Closed) => return Err(()),
            }
        }
        // so are the alerts (P8.5.1): the whole list, even when it is empty now
        match self
            .outlet
            .try_send(ServerMsg::Alerts(core.alerts().to_vec()))
        {
            Ok(()) => {}
            Err(SendError::Full) => return Ok(false),
            Err(SendError::Closed) => return Err(()),
        }
        for slot in [
            &mut self.lost_house,
            &mut self.lost_reply,
            &mut self.lost_dash,
            &mut self.lost_theme,
            &mut self.lost_quick,
            &mut self.lost_profile,
        ] {
            if let Some(msg) = slot.take() {
                match self.outlet.try_send(msg.clone()) {
                    Ok(()) => {}
                    Err(SendError::Full) => {
                        *slot = Some(msg);
                        return Ok(false);
                    }
                    Err(SendError::Closed) => return Err(()),
                }
            }
        }
        self.desynced = false;
        Ok(true)
    }
}

impl Fanout {
    pub fn new() -> Self {
        Self {
            sessions: Vec::new(),
            next_session: 1,
            next_global: 1,
            commands: Vec::new(),
            lists: Vec::new(),
            house: None,
            dashboards: None,
            theme: None,
            quick: Vec::new(),
            scratch: Vec::new(),
            gone: Vec::new(),
            profiles: None,
            clock: || 0,
            last_test: Vec::new(),
            house_stem: "home".into(),
        }
    }

    /// The served house's file stem (per-house profile values, ADR 0054). On a change
    /// every session gets its profile again, so it reads the new house's values.
    pub fn set_house_stem(&mut self, stem: &str, core: &Core) {
        if *self.house_stem != *stem {
            self.house_stem = stem.into();
            self.push_profiles(None, core);
        }
    }

    /// Every stored device's profile for the served house: the core host announces alerts
    /// for them, online or not (P10.6.5).
    pub fn device_views(&self) -> Vec<ProfileView> {
        let Some(store) = self.profiles.as_ref() else {
            return Vec::new();
        };
        store
            .entries()
            .map(|(k, _)| {
                let mut v = store.view(k);
                v.house.clone_from(&self.house_stem);
                v
            })
            .collect()
    }

    /// The profile `key` sees (`None`: an HA panel session without an id), for the
    /// served house.
    fn view_of(&self, key: Option<DeviceKey>) -> Option<ProfileView> {
        let store = self.profiles.as_ref()?;
        let mut view = key.map_or_else(|| store.anonymous_view(), |k| store.view(&k));
        view.house.clone_from(&self.house_stem);
        Some(view)
    }

    /// Forgets a device's profile (its pairing was revoked). Its open sessions get the
    /// empty profile.
    pub fn remove_profile(&mut self, key: DeviceKey, core: &Core) {
        let Some(store) = self.profiles.as_mut() else {
            return;
        };
        match store.remove(&key) {
            Ok(true) => self.push_profiles(Some(key), core),
            Ok(false) => {}
            Err(e) => tracing::error!(error = %e, "cannot remove the device profile"),
        }
    }

    /// The rows of Settings → Devices: the `paired` devices from the registry, the hub
    /// display and every HA panel browser; online first, then the most recently seen.
    pub fn profile_entries(&self, paired: &[DeviceInfo]) -> Vec<ProfileEntry> {
        let online = |key: DeviceKey| self.sessions.iter().find(|x| x.key == Some(key));
        let store = self.profiles.as_ref();
        let stored_name = |key: &DeviceKey| {
            store
                .and_then(|st| st.get(key))
                .and_then(|d| d.own.values.get(&floorlight_protocol::FieldKey::Name))
                .cloned()
        };
        let mut rows: Vec<ProfileEntry> = paired
            .iter()
            .map(|d| {
                let key = DeviceKey::Paired(d.id);
                let seen = store
                    .and_then(|st| st.get(&key))
                    .map_or(0, |x| x.last_seen_ms);
                ProfileEntry {
                    key,
                    name: stored_name(&key).unwrap_or_else(|| d.name.clone()),
                    kind: DeviceKind::App,
                    role: d.role,
                    online: online(key).is_some(),
                    last_seen_ms: d.last_seen_ms.max(seen),
                    first_user: None,
                }
            })
            .collect();
        if let Some(st) = store {
            for (key, d) in st.entries() {
                let kind = match key {
                    DeviceKey::Paired(_) => continue,
                    DeviceKey::Local => DeviceKind::HubDisplay,
                    DeviceKey::Browser(_) => DeviceKind::Browser,
                };
                let session = online(*key);
                let role = match (key, session) {
                    (DeviceKey::Local, _) => Role::Admin,
                    (_, Some(x)) => x.role,
                    (_, None) => Role::Controller,
                };
                rows.push(ProfileEntry {
                    key: *key,
                    name: stored_name(key)
                        .or_else(|| {
                            d.agent
                                .as_deref()
                                .map(|a| crate::profiles::agent_label(a).into())
                        })
                        .unwrap_or_default(),
                    kind,
                    role,
                    online: session.is_some(),
                    last_seen_ms: d.last_seen_ms,
                    first_user: d.first_user.clone(),
                });
            }
        }
        rows.sort_by(|a, b| {
            b.online
                .cmp(&a.online)
                .then(b.last_seen_ms.cmp(&a.last_seen_ms))
        });
        rows
    }

    /// Serves device profiles from `store` (phase 10). `clock` gives Unix milliseconds.
    pub fn set_profiles(&mut self, store: ProfileStore, clock: fn() -> u64) {
        self.profiles = Some(store);
        self.clock = clock;
    }

    /// The device profiles, if served.
    pub fn profiles(&self) -> Option<&ProfileStore> {
        self.profiles.as_ref()
    }

    /// The admin defaults changed on the core host (hub settings, a bundle): every
    /// session gets its new profile. Nothing is written here.
    pub fn set_profile_defaults(&mut self, values: Values, core: &Core) {
        if let Some(store) = self.profiles.as_mut() {
            store.load_defaults(values);
            self.push_profiles(None, core);
        }
    }

    /// The current house, announced in `Welcome` and sent as `House` to every new session.
    pub fn set_house(&mut self, rev: u64, doc: &str) {
        self.house = Some((rev, doc.into()));
    }

    /// Stores the server dashboards and sends them to every greeted session (P4.4.3).
    /// New sessions get them after `House`.
    pub fn set_dashboards(&mut self, d: floorlight_protocol::dash::Dashboards, core: &Core) {
        self.dashboards = Some(d.clone());
        self.broadcast(ServerMsg::Dashboards(d), core);
        self.close_gone();
    }

    /// Stores the themes and sends them to every greeted session (P5.3.1). New sessions
    /// get them after `Dashboards`.
    pub fn set_theme(&mut self, t: floorlight_protocol::theme::ThemeSpec, core: &Core) {
        self.theme = Some(t.clone());
        self.broadcast(ServerMsg::Theme(Box::new(t)), core);
        self.close_gone();
    }

    /// Stores the quick access list and sends it to every greeted session (P8.11.2, ADR
    /// 0047): every role gets it, unlike the admin-only hub settings.
    pub fn set_quick(&mut self, list: Vec<floorlight_protocol::EntityRef>, core: &Core) {
        self.quick.clone_from(&list);
        self.broadcast(ServerMsg::QuickList(list), core);
        self.close_gone();
    }

    /// The current server dashboards.
    pub fn dashboards(&self) -> Option<&floorlight_protocol::dash::Dashboards> {
        self.dashboards.as_ref()
    }

    fn house_rev(&self) -> u64 {
        self.house.as_ref().map_or(0, |(r, _)| *r)
    }

    fn house_msg(&self) -> Option<ServerMsg> {
        self.house.as_ref().map(|(rev, doc)| ServerMsg::House {
            rev: *rev,
            doc: doc.clone(),
        })
    }

    /// `saver` stored revision `rev`: every other greeted session gets `HouseRevision`
    /// and the new document (the saver already has it).
    pub fn house_saved(&mut self, saver: SessionId, rev: u64, doc: &str, core: &Core) {
        self.house_to(Some(saver), rev, doc, core);
    }

    /// The house changed on the core host (a restored backup, P6.1.3): every greeted
    /// session gets it.
    pub fn house_replaced(&mut self, rev: u64, doc: &str, core: &Core) {
        self.house_to(None, rev, doc, core);
    }

    fn house_to(&mut self, skip: Option<SessionId>, rev: u64, doc: &str, core: &Core) {
        self.set_house(rev, doc);
        for i in 0..self.sessions.len() {
            let s = &mut self.sessions[i];
            if Some(s.id) == skip || !s.greeted {
                continue;
            }
            let msgs = [
                ServerMsg::HouseRevision { rev },
                ServerMsg::House {
                    rev,
                    doc: doc.into(),
                },
            ];
            for m in msgs {
                if s.push(m, core).is_err() {
                    self.gone.push(s.id);
                    break;
                }
            }
        }
        self.close_gone();
    }

    /// Adds a session. A `Local` lane is always `admin`, whatever `role` says.
    pub fn open(&mut self, role: Role, lane: Lane) -> SessionId {
        let id = SessionId(self.next_session);
        self.next_session = self.next_session.wrapping_add(1).max(1);
        let (role, outlet, transport, key) = match lane {
            Lane::Local(end) => (
                Role::Admin,
                Out::Local(end),
                Transport::LOCAL,
                Some(DeviceKey::Local),
            ),
            Lane::Remote(outlet) => (role, Out::Remote(outlet), Transport::default(), None),
        };
        self.sessions.push(Session {
            id,
            role,
            outlet,
            device: None,
            device_info: None,
            transport,
            greeted: false,
            desynced: false,
            lost_house: None,
            lost_reply: None,
            lost_dash: None,
            lost_theme: None,
            lost_quick: None,
            lost_profile: None,
            key,
            ingress: None,
        });
        id
    }

    /// Removes a session; dropping its outlet ends a remote connection after it drained.
    pub fn close(&mut self, s: SessionId) {
        self.sessions.retain(|x| x.id != s);
        self.commands.retain(|p| p.session != s);
        self.lists.retain(|p| p.session != s);
    }

    /// Ties a session to the paired device it authenticated as.
    pub fn bind_device(&mut self, s: SessionId, device: DeviceId) {
        if let Some(i) = self.index(s) {
            let session = &mut self.sessions[i];
            session.device = Some(device);
            if session.ingress.is_none() {
                session.key = Some(DeviceKey::Paired(device));
            }
        }
    }

    /// Records the paired device's identity so `Welcome` carries it (P8.3.3).
    pub fn set_device_info(&mut self, s: SessionId, info: floorlight_protocol::DeviceInfo) {
        if let Some(i) = self.index(s) {
            self.bind_device(s, info.id);
            self.sessions[i].device_info = Some(info);
        }
    }

    /// Marks an HA panel session (ingress) of the HA user `user`: it has no device until
    /// the browser sends `Identify` (ADR 0054).
    pub fn set_ingress(&mut self, s: SessionId, user: &str) {
        if let Some(i) = self.index(s) {
            let session = &mut self.sessions[i];
            session.ingress = Some(user.chars().take(64).collect::<String>().into());
            session.key = None;
        }
    }

    /// The device whose profile a session uses.
    pub fn device_key(&self, s: SessionId) -> Option<DeviceKey> {
        self.index(s).and_then(|i| self.sessions[i].key)
    }

    /// Records how a remote session reached the hub.
    pub fn set_transport(&mut self, s: SessionId, t: Transport) {
        if let Some(i) = self.index(s) {
            self.sessions[i].transport = t;
        }
    }

    /// How a session reached the hub (`None` once it is closed).
    pub fn transport(&self, s: SessionId) -> Option<Transport> {
        self.index(s).map(|i| self.sessions[i].transport)
    }

    /// Closes every session of a revoked device (review focus 5).
    pub fn close_device(&mut self, device: DeviceId) {
        let ids: Vec<SessionId> = self
            .sessions
            .iter()
            .filter(|x| x.device == Some(device))
            .map(|x| x.id)
            .collect();
        for s in ids {
            tracing::info!(session = s.0, device = device.0, "device revoked; closing");
            self.close(s);
        }
    }

    /// Sends a host reply (devices, pairing code, …) to one session.
    pub fn send_to(&mut self, s: SessionId, msg: ServerMsg, core: &Core) {
        if let Some(i) = self.index(s) {
            self.reply(i, msg, core);
        }
    }

    pub fn is_open(&self, s: SessionId) -> bool {
        self.sessions.iter().any(|x| x.id == s)
    }

    /// `true` while the in-process UI is connected.
    pub fn has_local(&self) -> bool {
        self.sessions
            .iter()
            .any(|x| matches!(x.outlet, Out::Local(_)))
    }

    /// The next message from an in-process UI, if any.
    pub fn recv_local(&self) -> Option<(SessionId, ClientMsg)> {
        self.sessions.iter().find_map(|x| match &x.outlet {
            Out::Local(end) => end.try_recv().map(|m| (x.id, m)),
            Out::Remote(_) => None,
        })
    }

    pub fn is_desynced(&self, s: SessionId) -> bool {
        self.sessions.iter().any(|x| x.id == s && x.desynced)
    }

    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    fn index(&self, s: SessionId) -> Option<usize> {
        self.sessions.iter().position(|x| x.id == s)
    }

    fn next_global(&mut self) -> u32 {
        let g = self.next_global;
        self.next_global = self.next_global.wrapping_add(1).max(1);
        g
    }

    /// Sends `msg` to one session; a gone peer closes it.
    fn reply(&mut self, i: usize, msg: ServerMsg, core: &Core) {
        if self.sessions[i].push(msg, core).is_err() {
            let id = self.sessions[i].id;
            self.close(id);
        }
    }

    /// One client message: role check, id remap, then the core. Returns the request to
    /// forward upstream (with its hub-wide id) or to the hub host.
    pub fn on_client(&mut self, core: &mut Core, s: SessionId, msg: ClientMsg) -> Option<Routed> {
        let i = self.index(s)?;
        if let ClientMsg::Hello { .. } = msg {
            self.hello(core, i, msg);
            return None;
        }
        let session = &self.sessions[i];
        if !session.greeted {
            tracing::debug!(session = s.0, "message before hello; ignored");
            return None;
        }
        if !roles::allowed(session.role, &msg) {
            tracing::info!(session = s.0, role = ?session.role, "message not allowed for this role");
            if let ClientMsg::Command { id, .. } = msg {
                let outcome = CommandOutcome::Err {
                    code: "forbidden".into(),
                    message: "this device may not send commands".into(),
                };
                self.reply(i, ServerMsg::CommandResult { id, outcome }, core);
            } else {
                let what = roles::request_name(&msg).into();
                self.reply(i, ServerMsg::Refused { what }, core);
            }
            return None;
        }
        let msg = match self.profile_msg(core, i, msg) {
            ControlFlow::Break(routed) => return routed,
            ControlFlow::Continue(other) => other,
        };
        let admin = match &msg {
            ClientMsg::GetHubSettings => Some(AdminRequest::GetHubSettings),
            ClientMsg::SetHubSettings(s) => Some(AdminRequest::SetHubSettings(s.clone())),
            ClientMsg::SetHaCredentials { url, token } => Some(AdminRequest::SetHaCredentials {
                url: url.clone(),
                token: token.clone(),
            }),
            ClientMsg::ListDevices => Some(AdminRequest::ListDevices),
            ClientMsg::RevokeDevice { id } => Some(AdminRequest::RevokeDevice(*id)),
            ClientMsg::IssueCode { role } => Some(AdminRequest::IssueCode(*role)),
            ClientMsg::SetDashboards(d) => Some(AdminRequest::SetDashboards(d.clone())),
            ClientMsg::ImportTheme { file_name, text } => Some(AdminRequest::ImportTheme {
                file_name: file_name.clone(),
                text: text.clone(),
            }),
            ClientMsg::ListBackups => Some(AdminRequest::ListBackups),
            ClientMsg::HaLogin {
                url,
                username,
                password,
            } => Some(AdminRequest::HaLogin {
                url: url.clone(),
                username: username.clone(),
                password: password.clone(),
            }),
            ClientMsg::HaLoginMfa { code } => Some(AdminRequest::HaLoginMfa(code.clone())),
            ClientMsg::HaLoginCancel => Some(AdminRequest::HaLoginCancel),
            ClientMsg::RestoreBackup { name } => Some(AdminRequest::RestoreBackup(name.clone())),
            ClientMsg::SelectHouse { stem } => Some(AdminRequest::SelectHouse(stem.clone())),
            ClientMsg::ExportBundle { with_secrets } => Some(AdminRequest::ExportBundle {
                with_secrets: *with_secrets,
            }),
            ClientMsg::ImportBundle {
                bytes,
                with_secrets,
                apply,
            } => Some(AdminRequest::ImportBundle {
                bytes: bytes.clone(),
                with_secrets: *with_secrets,
                apply: *apply,
            }),
            _ => None,
        };
        if let Some(req) = admin {
            return Some(Routed::Admin(s, req));
        }
        let msg = match msg {
            ClientMsg::GetHouse => {
                if let Some(m) = self.house_msg() {
                    self.reply(i, m, core);
                }
                return None;
            }
            ClientMsg::SaveHouse { base_revision, doc } => {
                return Some(Routed::SaveHouse {
                    session: s,
                    base: base_revision,
                    doc,
                });
            }
            ClientMsg::GetArtwork { entity } => {
                return Some(Routed::Artwork { session: s, entity });
            }
            ClientMsg::GetCameraSnapshot { entity } => {
                return Some(Routed::Camera {
                    session: s,
                    entity,
                    placed_only: self.sessions[i].role == Role::Viewer,
                });
            }
            ClientMsg::PutAsset { req, bytes, .. } => {
                return Some(Routed::PutAsset {
                    session: s,
                    req,
                    bytes,
                });
            }
            ClientMsg::GetAsset { id } => {
                return Some(Routed::GetAsset { session: s, id });
            }
            ClientMsg::GetHistory { entities } => {
                return Some(Routed::History {
                    session: s,
                    entities,
                });
            }
            other => other,
        };
        let msg = match msg {
            ClientMsg::Command { id, cmd } => {
                let global = self.next_global();
                push_pending(&mut self.commands, global, s, id.0);
                ClientMsg::Command {
                    id: CommandId(global),
                    cmd,
                }
            }
            ClientMsg::ListEntities { req } => {
                let global = self.next_global();
                push_pending(&mut self.lists, global, s, req);
                ClientMsg::ListEntities { req: global }
            }
            other => other,
        };
        let mut out = std::mem::take(&mut self.scratch);
        let up = core.on_client(msg, &mut out);
        // the core answers client requests only on `Hello`; keep any reply with the sender
        for m in out.drain(..) {
            if let Some(i) = self.index(s) {
                self.reply(i, m, core);
            }
        }
        self.scratch = out;
        up.map(Routed::Upstream)
    }

    /// The device profile messages (phase 10, ADR 0054). `Continue` hands any other
    /// message back. The role check already ran.
    fn profile_msg(
        &mut self,
        core: &Core,
        i: usize,
        msg: ClientMsg,
    ) -> ControlFlow<Option<Routed>, ClientMsg> {
        let refuse = |f: &mut Self, msg: &ClientMsg| {
            let what = roles::request_name(msg).into();
            f.reply(i, ServerMsg::Refused { what }, core);
            ControlFlow::Break(None)
        };
        match &msg {
            ClientMsg::Identify { .. }
            | ClientMsg::GetProfile { .. }
            | ClientMsg::SetProfile { .. }
            | ClientMsg::SetDefaults(_)
            | ClientMsg::SetLocks { .. } => {}
            ClientMsg::ListProfiles | ClientMsg::DeviceAction { .. } | ClientMsg::TestAnnounce => {}
            _ => return ControlFlow::Continue(msg),
        }
        if self.profiles.is_none() {
            return refuse(self, &msg);
        }
        let now = (self.clock)();
        let sid = self.sessions[i].id;
        let own_key = self.sessions[i].key;
        let admin = self.sessions[i].role == Role::Admin;
        match msg {
            ClientMsg::Identify { browser, agent } => {
                let session = &self.sessions[i];
                let Some(user) = session.ingress.clone() else {
                    tracing::debug!(
                        session = session.id.0,
                        "identify from a non-panel session; ignored"
                    );
                    return ControlFlow::Break(None);
                };
                if session.key.is_some() {
                    tracing::debug!(session = session.id.0, "second identify; ignored");
                    return ControlFlow::Break(None);
                }
                let key = DeviceKey::Browser(browser);
                let Some(store) = self.profiles.as_mut() else {
                    return ControlFlow::Break(None);
                };
                // the device list is full: the page works without a stored profile, like a
                // browser that never identified (review M2)
                if !store.admit(key, now) {
                    tracing::warn!(
                        session = self.sessions[i].id.0,
                        "device list full; HA panel browser not stored"
                    );
                    self.reply_profile(sid, None, core);
                    return ControlFlow::Break(None);
                }
                if store.touch(key, Some(&user), Some(&agent), now) {
                    tracing::info!(session = self.sessions[i].id.0, "new HA panel device");
                }
                self.sessions[i].key = Some(key);
                self.reply_profile(sid, Some(key), core);
                ControlFlow::Break(None)
            }
            ClientMsg::GetProfile { target } => {
                self.reply_profile(sid, target.or(own_key), core);
                ControlFlow::Break(None)
            }
            ClientMsg::SetProfile {
                target,
                house,
                own,
                base_rev,
            } => {
                let (key, writer) = match (target, own_key) {
                    (Some(k), _) => (k, Writer::Admin),
                    (None, Some(k)) if admin => (k, Writer::Admin),
                    (None, Some(k)) => (k, Writer::Device),
                    // an HA panel session without an id keeps its edits for the page only
                    (None, None) => {
                        return refuse(
                            self,
                            &ClientMsg::SetProfile {
                                target,
                                house,
                                own,
                                base_rev,
                            },
                        );
                    }
                };
                let Some(store) = self.profiles.as_mut() else {
                    return ControlFlow::Break(None);
                };
                match store.set_own(key, &house, own, base_rev, writer, now) {
                    Ok(_) => {
                        self.push_profiles(Some(key), core);
                        if own_key != Some(key) {
                            self.reply_profile(sid, Some(key), core);
                        }
                    }
                    Err(e) => {
                        tracing::info!(session = sid.0, error = %e, "profile write refused");
                        self.reply_profile(sid, Some(key), core);
                        let answer = match e {
                            SetError::Conflict { .. } => ServerMsg::ProfileConflict,
                            SetError::Locked(_) | SetError::TooLarge | SetError::Store(_) => {
                                ServerMsg::Refused {
                                    what: "set-profile".into(),
                                }
                            }
                        };
                        if let Some(i) = self.index(sid) {
                            self.reply(i, answer, core);
                        }
                    }
                }
                ControlFlow::Break(None)
            }
            ClientMsg::SetDefaults(p) => {
                let Some(store) = self.profiles.as_mut() else {
                    return ControlFlow::Break(None);
                };
                store.set_defaults(p);
                let values = store.defaults().values.clone();
                self.push_profiles(None, core);
                ControlFlow::Break(Some(Routed::Defaults(values)))
            }
            ClientMsg::SetLocks { target, locks } => {
                let Some(store) = self.profiles.as_mut() else {
                    return ControlFlow::Break(None);
                };
                match store.set_locks(target, locks) {
                    Ok(_) => self.push_profiles(Some(target), core),
                    Err(e) => tracing::error!(error = %e, "cannot save the device locks"),
                }
                if own_key != Some(target) {
                    self.reply_profile(sid, Some(target), core);
                }
                ControlFlow::Break(None)
            }
            ClientMsg::TestAnnounce => {
                // A session without a device (an HA panel browser without storage) has no
                // speaker of its own; a device gets one test per gap.
                let now = (self.clock)();
                let allowed = own_key.is_some_and(|k| self.claim_test_slot(k, now));
                let view = if allowed { self.view_of(own_key) } else { None };
                let Some(view) = view else {
                    if let Some(i) = self.index(sid) {
                        let what = "test-announce".into();
                        self.reply(i, ServerMsg::Refused { what }, core);
                    }
                    return ControlFlow::Break(None);
                };
                ControlFlow::Break(Some(Routed::TestAnnounce {
                    session: sid,
                    view: Box::new(view),
                }))
            }
            ClientMsg::ListProfiles => {
                ControlFlow::Break(Some(Routed::Admin(sid, AdminRequest::ListProfiles)))
            }
            ClientMsg::DeviceAction { target, action } => {
                ControlFlow::Break(self.device_action(core, sid, target, action))
            }
            other => ControlFlow::Continue(other),
        }
    }

    /// `true` (and records `now`) if `key` may play a test announcement now.
    fn claim_test_slot(&mut self, key: DeviceKey, now: u64) -> bool {
        match self.last_test.iter_mut().find(|(k, _)| *k == key) {
            Some((_, last)) if now.saturating_sub(*last) < TEST_ANNOUNCE_GAP_MS => false,
            Some((_, last)) => {
                *last = now;
                true
            }
            None => {
                self.last_test.push((key, now));
                true
            }
        }
    }

    /// An admin's action on one device (Settings → Devices, design §4.5).
    fn device_action(
        &mut self,
        core: &Core,
        admin: SessionId,
        target: DeviceKey,
        action: DeviceActionKind,
    ) -> Option<Routed> {
        let house = self.house_stem.clone();
        let store = self.profiles.as_mut()?;
        let written = match action {
            DeviceActionKind::Reload | DeviceActionKind::Identify => {
                let kind = if action == DeviceActionKind::Reload {
                    DeviceDoKind::Reload
                } else {
                    DeviceDoKind::Identify
                };
                for x in &mut self.sessions {
                    if x.greeted
                        && x.key == Some(target)
                        && x.push(ServerMsg::DeviceDo(kind), core).is_err()
                    {
                        self.gone.push(x.id);
                    }
                }
                self.close_gone();
                return None;
            }
            DeviceActionKind::Reset => store.reset(target, &house),
            DeviceActionKind::CopyFrom(src) => store.copy_from(&src, target, &house),
            DeviceActionKind::Rename(name) => store.rename(target, &name),
            DeviceActionKind::Remove => {
                if let Err(e) = store.remove(&target) {
                    tracing::error!(error = %e, "cannot remove the device profile");
                    return None;
                }
                self.push_profiles(Some(target), core);
                // a paired device also loses its token; the host closes its sessions
                return match target {
                    DeviceKey::Paired(id) => {
                        Some(Routed::Admin(admin, AdminRequest::RevokeDevice(id)))
                    }
                    DeviceKey::Local | DeviceKey::Browser(_) => {
                        Some(Routed::Admin(admin, AdminRequest::ListProfiles))
                    }
                };
            }
        };
        match written {
            Ok(_) => {
                self.push_profiles(Some(target), core);
                if self.device_key(admin) != Some(target) {
                    self.reply_profile(admin, Some(target), core);
                }
            }
            Err(e) => tracing::error!(error = %e, "cannot save the device profile"),
        }
        None
    }

    /// Sends session `s` (if still open) the profile of `key` (`None`: the defaults only).
    fn reply_profile(&mut self, s: SessionId, key: Option<DeviceKey>, core: &Core) {
        let (Some(view), Some(i)) = (self.view_of(key), self.index(s)) else {
            return;
        };
        let mine = self.sessions[i].key == key;
        self.reply(i, ServerMsg::Profile { key, mine, view }, core);
    }

    /// Sends the current profile to every greeted session of `key`, or (with `None`) to
    /// every greeted session.
    fn push_profiles(&mut self, key: Option<DeviceKey>, core: &Core) {
        if self.profiles.is_none() {
            return;
        }
        let mut cache: Option<(Option<DeviceKey>, ProfileView)> = None;
        for i in 0..self.sessions.len() {
            let session_key = self.sessions[i].key;
            if !self.sessions[i].greeted || key.is_some_and(|k| session_key != Some(k)) {
                continue;
            }
            let view = match &cache {
                Some((k, v)) if *k == session_key => v.clone(),
                _ => {
                    let Some(v) = self.view_of(session_key) else {
                        return;
                    };
                    cache = Some((session_key, v.clone()));
                    v
                }
            };
            let msg = ServerMsg::Profile {
                key: session_key,
                mine: true,
                view,
            };
            let s = &mut self.sessions[i];
            if s.push(msg, core).is_err() {
                self.gone.push(s.id);
            }
        }
        self.close_gone();
    }

    fn hello(&mut self, core: &mut Core, i: usize, msg: ClientMsg) {
        let mut out = std::mem::take(&mut self.scratch);
        core.on_client(msg, &mut out);
        let refused = matches!(out.first(), Some(ServerMsg::Hello { error: Some(_), .. }));
        let s = self.sessions[i].id;
        let role = self.sessions[i].role;
        for (n, m) in out.drain(..).enumerate() {
            let Some(i) = self.index(s) else { break };
            self.reply(i, m, core);
            if n == 0 && !refused {
                let welcome = ServerMsg::Welcome {
                    role,
                    house_rev: self.house_rev(),
                    device: self.sessions[i].device_info.clone(),
                };
                if let Some(i) = self.index(s) {
                    self.reply(i, welcome, core);
                }
                // the client compares versions (P6.1.1)
                if let Some(i) = self.index(s) {
                    let version = env!("CARGO_PKG_VERSION").into();
                    self.reply(i, ServerMsg::HubInfo { version }, core);
                }
                // the device's own settings, before the theme so nothing flashes (ADR 0054)
                if let Some(i) = self.index(s) {
                    let key = self.sessions[i].key;
                    let now = (self.clock)();
                    if let (Some(k), Some(store)) = (key, self.profiles.as_mut()) {
                        store.touch(k, None, None, now);
                    }
                    self.reply_profile(s, key, core);
                }
                // every role needs the house to render it
                if let (Some(m), Some(i)) = (self.house_msg(), self.index(s)) {
                    self.reply(i, m, core);
                }
                let dash = self.dashboards.clone().map(ServerMsg::Dashboards);
                if let (Some(m), Some(i)) = (dash, self.index(s)) {
                    self.reply(i, m, core);
                }
                let theme = self.theme.clone().map(|t| ServerMsg::Theme(Box::new(t)));
                if let (Some(m), Some(i)) = (theme, self.index(s)) {
                    self.reply(i, m, core);
                }
                if !self.quick.is_empty()
                    && let Some(i) = self.index(s)
                {
                    self.reply(i, ServerMsg::QuickList(self.quick.clone()), core);
                }
            }
        }
        self.scratch = out;
        if refused {
            tracing::info!(session = s.0, "protocol version mismatch; closing");
            self.close(s);
        } else if let Some(i) = self.index(s) {
            self.sessions[i].greeted = true;
        }
    }

    /// Core output → sessions: replies to their sender, everything else to every greeted
    /// session. Drains `msgs`.
    pub fn deliver(&mut self, core: &Core, msgs: &mut Vec<ServerMsg>) {
        for msg in msgs.drain(..) {
            match msg {
                ServerMsg::CommandResult { id, outcome } => {
                    let Some(p) = take_pending(&mut self.commands, id.0) else {
                        tracing::debug!(id = id.0, "result for an unknown or closed request");
                        continue;
                    };
                    let reply = ServerMsg::CommandResult {
                        id: CommandId(p.client),
                        outcome,
                    };
                    if let Some(i) = self.index(p.session) {
                        self.reply(i, reply, core);
                    }
                }
                ServerMsg::EntityList {
                    req,
                    source,
                    entities,
                } => {
                    let Some(p) = take_pending(&mut self.lists, req) else {
                        continue;
                    };
                    let reply = ServerMsg::EntityList {
                        req: p.client,
                        source,
                        entities,
                    };
                    if let Some(i) = self.index(p.session) {
                        self.reply(i, reply, core);
                    }
                }
                ServerMsg::Hello { .. }
                | ServerMsg::Welcome { .. }
                | ServerMsg::Devices(_)
                | ServerMsg::PairCode { .. }
                | ServerMsg::House { .. }
                | ServerMsg::SaveResult { .. }
                | ServerMsg::HubSettings(_)
                | ServerMsg::CredentialsResult { .. }
                | ServerMsg::Artwork { .. }
                | ServerMsg::CameraSnapshot { .. }
                | ServerMsg::AssetStored { .. }
                | ServerMsg::Asset { .. }
                | ServerMsg::History(_)
                | ServerMsg::Dashboards(_)
                | ServerMsg::Theme(_)
                | ServerMsg::QuickList(_)
                | ServerMsg::Heartbeat => {
                    tracing::debug!("a per-session reply without a session; dropped");
                }
                broadcast => self.broadcast(broadcast, core),
            }
        }
        self.close_gone();
    }

    pub fn broadcast(&mut self, msg: ServerMsg, core: &Core) {
        let last = self.sessions.iter().rposition(|s| s.greeted);
        let Some(last) = last else { return };
        for i in 0..last {
            if self.sessions[i].greeted && self.sessions[i].push(msg.clone(), core).is_err() {
                self.gone.push(self.sessions[i].id);
            }
        }
        // the last receiver takes the message itself: no clone with a single session
        if self.sessions[last].push(msg, core).is_err() {
            self.gone.push(self.sessions[last].id);
        }
    }

    fn close_gone(&mut self) {
        while let Some(s) = self.gone.pop() {
            self.close(s);
        }
    }

    /// Resyncs every desynced session that has room again. Called on the I/O loop's tick,
    /// so a stalled client recovers even when the house is quiet.
    pub fn resync(&mut self, core: &Core) {
        for i in 0..self.sessions.len() {
            let s = &mut self.sessions[i];
            if s.desynced && s.try_resync(core).is_err() {
                self.gone.push(s.id);
            }
        }
        self.close_gone();
    }
}

fn push_pending(list: &mut Vec<Pending>, global: u32, session: SessionId, client: u32) {
    if list.len() >= MAX_PENDING {
        list.remove(0);
    }
    list.push(Pending {
        global,
        session,
        client,
    });
}

fn take_pending(list: &mut Vec<Pending>, global: u32) -> Option<Pending> {
    let i = list.iter().position(|p| p.global == global)?;
    Some(list.swap_remove(i))
}
