//! The authoritative core: owns the entity cache fed by the upstream (Home Assistant)
//! and turns upstream events into [`ServerMsg`]s for the connected clients.
//!
//! Sans-io: the I/O thread converts its upstream client's outputs into [`HaEvents`] and
//! sends whatever lands in the output buffer. `core` deliberately does not depend on `ha`.

use floorlight_protocol::{
    ClientMsg, Command, CommandId, CommandOutcome, ConnectionState, EntityDiff, PROTOCOL_VERSION,
    ServerMsg,
};

use crate::cache::{EntityCache, EntityKey};

/// What the upstream client produced for one input, at protocol level.
#[derive(Debug, Clone, Copy)]
pub struct HaEvents<'a> {
    pub diffs: &'a [EntityDiff],
    /// `diffs` are the complete entity set of a new upstream session.
    pub snapshot_complete: bool,
    pub results: &'a [(CommandId, CommandOutcome)],
    pub state: Option<ConnectionState>,
}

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
        }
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
        if ev.snapshot_complete {
            self.snapshot.clear();
            for d in ev.diffs {
                if let EntityDiff::Add { id, state } = d {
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
        for (id, outcome) in ev.results {
            out.push(ServerMsg::CommandResult {
                id: *id,
                outcome: outcome.clone(),
            });
        }
    }

    /// Handles one client message. Replies go to `out`; a command to forward upstream is
    /// returned.
    pub fn on_client(
        &mut self,
        msg: ClientMsg,
        out: &mut Vec<ServerMsg>,
    ) -> Option<(CommandId, Command)> {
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
            ClientMsg::Command { id, cmd } => Some((id, cmd)),
            ClientMsg::SaveHouse { .. } => {
                // House edits through the core arrive with the hub (P3.1.4).
                tracing::warn!("SaveHouse is not supported yet; ignored");
                None
            }
        }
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
        if self.connection == ConnectionState::Connected || !self.cache.is_empty() {
            out.push(ServerMsg::Snapshot {
                entities: self.snapshot(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use floorlight_protocol::{EntityRef, EntityState, SourceId};

    use super::*;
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
        }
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
        let (id, fwd) = c.on_client(msg, &mut out).unwrap();
        assert_eq!(fwd, cmd);
        assert_eq!(id, CommandId(1));
        assert!(out.is_empty());
    }
}
