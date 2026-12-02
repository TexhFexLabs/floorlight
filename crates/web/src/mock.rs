//! A scripted stand-in for the hub (P3.3.1): it answers like the core host, so the shell
//! can be seen in the browser before the WebSocket transport lands (Task 3.3.2).
//!
//! Every entity of the house starts `off`; a command takes its optimistic state (or
//! toggles) and is confirmed at once.

use floorlight_core::ServerEnd;
use floorlight_house::House;
use floorlight_protocol::{
    ClientMsg, Command, CommandOutcome, ConnectionState, EntityInfo, EntityRef, EntityState,
    ListSource, PROTOCOL_VERSION, Role, SaveOutcome, ServerMsg,
};

pub struct MockCore {
    entities: Vec<(EntityRef, EntityState)>,
    house_rev: u64,
}

fn off() -> EntityState {
    EntityState {
        state: "off".into(),
        attributes: vec![],
        last_changed: 0.0,
        last_updated: 0.0,
    }
}

impl MockCore {
    /// One `off` entity per entity the house binds.
    pub fn new(house: &House, house_rev: u64) -> Self {
        let mut entities: Vec<(EntityRef, EntityState)> = Vec::new();
        for o in house.floors.iter().flat_map(|f| f.objects.iter()) {
            if let Some(e) = &o.entity {
                let id = e.to_ref();
                if !entities.iter().any(|(r, _)| *r == id) {
                    entities.push((id, off()));
                }
            }
        }
        Self {
            entities,
            house_rev,
        }
    }

    /// Answers every queued client message.
    pub fn pump(&mut self, server: &ServerEnd) {
        while let Some(msg) = server.try_recv() {
            for reply in self.answer(msg) {
                if let Err(e) = server.send(reply) {
                    tracing::warn!(error = %e, "mock reply dropped");
                }
            }
        }
    }

    fn answer(&mut self, msg: ClientMsg) -> Vec<ServerMsg> {
        match msg {
            ClientMsg::Hello { .. } => vec![
                ServerMsg::Hello {
                    version: PROTOCOL_VERSION,
                    error: None,
                },
                ServerMsg::Welcome {
                    role: Role::Admin,
                    house_rev: self.house_rev,
                    device: None,
                },
                ServerMsg::ConnectionState(ConnectionState::Connected),
                self.snapshot(),
            ],
            ClientMsg::Command { id, cmd } => {
                let Command::CallService {
                    target, optimistic, ..
                } = cmd;
                if let Some((_, s)) = self.entities.iter_mut().find(|(r, _)| *r == target) {
                    s.state = match optimistic.and_then(|p| p.state) {
                        Some(next) => next,
                        None if &*s.state == "on" => "off".into(),
                        None => "on".into(),
                    };
                }
                vec![
                    ServerMsg::CommandResult {
                        id,
                        outcome: CommandOutcome::Ok,
                    },
                    self.snapshot(),
                ]
            }
            ClientMsg::SaveHouse { base_revision, .. } => vec![ServerMsg::SaveResult {
                base_revision,
                outcome: SaveOutcome::Failed {
                    // a Fluent key: the UI translates it (P6.4.1)
                    message: "demo-cannot-save".into(),
                },
            }],
            ClientMsg::ListEntities { req } => vec![ServerMsg::EntityList {
                req,
                source: ListSource::States,
                entities: self
                    .entities
                    .iter()
                    .map(|(id, _)| EntityInfo {
                        id: id.clone(),
                        name: id.id.as_str().into(),
                        device: None,
                        device_id: None,
                        platform: None,
                        category: None,
                        hidden: false,
                        area: None,
                    })
                    .collect(),
            }],
            _ => vec![],
        }
    }

    fn snapshot(&self) -> ServerMsg {
        ServerMsg::Snapshot {
            entities: self.entities.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use floorlight_core::{Waker, in_proc_pair};
    use floorlight_protocol::{CommandId, OptimisticPatch};

    use super::*;

    struct NoWake;
    impl Waker for NoWake {
        fn wake(&self) {}
    }

    fn house() -> House {
        floorlight_house::from_ron_str(include_str!("../../../examples/houses/minimal.ron"))
            .unwrap()
    }

    #[test]
    fn greets_like_the_core_and_confirms_commands() {
        let (server, client) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), 16);
        let mut mock = MockCore::new(&house(), 1);
        client
            .send(ClientMsg::Hello {
                version: PROTOCOL_VERSION,
            })
            .unwrap();
        mock.pump(&server);
        let got: Vec<_> = std::iter::from_fn(|| client.try_recv()).collect();
        assert!(matches!(got[0], ServerMsg::Hello { error: None, .. }));
        assert!(matches!(got[1], ServerMsg::Welcome { house_rev: 1, .. }));
        let ServerMsg::Snapshot { entities } = &got[3] else {
            panic!("{got:?}")
        };
        let lamp = entities[0].0.clone();
        assert_eq!(&*entities[0].1.state, "off");

        client
            .send(ClientMsg::Command {
                id: CommandId(7),
                cmd: Command::CallService {
                    domain: "light".into(),
                    service: "turn_on".into(),
                    target: lamp,
                    data: vec![],
                    optimistic: Some(OptimisticPatch {
                        state: Some("on".into()),
                        set_attrs: vec![],
                    }),
                },
            })
            .unwrap();
        mock.pump(&server);
        assert!(matches!(
            client.try_recv(),
            Some(ServerMsg::CommandResult {
                id: CommandId(7),
                outcome: CommandOutcome::Ok
            })
        ));
        let Some(ServerMsg::Snapshot { entities }) = client.try_recv() else {
            panic!()
        };
        assert_eq!(&*entities[0].1.state, "on");
    }
}
