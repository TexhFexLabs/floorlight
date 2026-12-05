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

use floorlight_core::{Core, SendError, ServerEnd, Upstream};
use floorlight_protocol::{
    ClientMsg, CommandId, CommandOutcome, DeviceId, HubSettings, Role, Secret, ServerMsg,
};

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
    /// To the core host: the 24 h history of these entities (P4.4.2), answered with
    /// [`Fanout::send_to`].
    History {
        session: SessionId,
        entities: Vec<floorlight_protocol::EntityRef>,
    },
}

/// Hub-level requests from admin sessions.
#[derive(Clone, Debug, PartialEq)]
pub enum AdminRequest {
    ListDevices,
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
}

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
        let (role, outlet, transport) = match lane {
            Lane::Local(end) => (Role::Admin, Out::Local(end), Transport::LOCAL),
            Lane::Remote(outlet) => (role, Out::Remote(outlet), Transport::default()),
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
            self.sessions[i].device = Some(device);
        }
    }

    /// Records the paired device's identity so `Welcome` carries it (P8.3.3).
    pub fn set_device_info(&mut self, s: SessionId, info: floorlight_protocol::DeviceInfo) {
        if let Some(i) = self.index(s) {
            self.sessions[i].device = Some(info.id);
            self.sessions[i].device_info = Some(info);
        }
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
        if matches!(
            msg,
            ClientMsg::Identify { .. }
                | ClientMsg::GetProfile { .. }
                | ClientMsg::SetProfile { .. }
                | ClientMsg::SetDefaults(_)
                | ClientMsg::SetLocks { .. }
                | ClientMsg::ListProfiles
                | ClientMsg::DeviceAction { .. }
                | ClientMsg::TestAnnounce
        ) {
            // device profiles are served from P10.2.2 on
            let what = roles::request_name(&msg).into();
            self.reply(i, ServerMsg::Refused { what }, core);
            return None;
        }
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
