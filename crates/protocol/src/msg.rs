//! Versioned hub/client messages and their postcard codec.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::entity::{Attributes, EntityDiff, EntityRef, EntityState};

/// Bumped on every incompatible change to [`ServerMsg`] or [`ClientMsg`].
pub const PROTOCOL_VERSION: u16 = 1;

/// Client-chosen id that ties a [`ClientMsg::Command`] to its [`ServerMsg::CommandResult`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct CommandId(pub u32);

/// A request to change something in the home.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Command {
    CallService {
        domain: Box<str>,
        service: Box<str>,
        target: EntityRef,
        data: Attributes,
        /// What the client shows until the server confirms or rejects the command.
        optimistic: Option<OptimisticPatch>,
    },
}

impl Command {
    pub fn target(&self) -> &EntityRef {
        match self {
            Self::CallService { target, .. } => target,
        }
    }
}

/// The state a client assumes while a command is pending.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct OptimisticPatch {
    pub state: Option<Arc<str>>,
    pub set_attrs: Attributes,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum CommandOutcome {
    Ok,
    Err { code: Box<str>, message: Box<str> },
}

/// Connection state of the upstream (HA for the core, the hub for a remote client).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ConnectionState {
    Connecting,
    Connected,
    Reconnecting { attempt: u32, retry_in_ms: u32 },
    AuthFailed,
    Disconnected,
}

/// What a session may do on the hub. Ordered: `Viewer < Controller < Admin`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum Role {
    /// Sees the house and its state; sends no commands.
    Viewer,
    /// Plus commands (switching lights, opening covers…).
    Controller,
    /// Plus house edits, settings, devices and credentials.
    Admin,
}

/// Core/hub → client.
///
/// The layout of `Hello` is frozen (variant 0, fields unchanged) so that a version
/// mismatch stays decodable by every peer. New information goes into new variants.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum ServerMsg {
    Hello {
        version: u16,
        error: Option<Box<str>>,
    },
    /// Replaces the client's whole entity set (initial sync and every resync).
    Snapshot {
        entities: Vec<(EntityRef, EntityState)>,
    },
    EntityDelta(Vec<EntityDiff>),
    CommandResult {
        id: CommandId,
        outcome: CommandOutcome,
    },
    ConnectionState(ConnectionState),
    HouseRevision {
        rev: u64,
    },
    /// The answer to `ClientMsg::ListEntities`.
    EntityList {
        req: u32,
        source: ListSource,
        entities: Vec<EntityInfo>,
    },
    /// Sent after a successful `Hello` and before the first `Snapshot`.
    Welcome {
        role: Role,
        house_rev: u64,
    },
}

/// Where an entity list came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ListSource {
    /// The HA entity and device registry (needs an admin token).
    Registry,
    /// The state list (fallback when the registry is not allowed).
    States,
}

/// An entity for the assignment picker.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct EntityInfo {
    pub id: EntityRef,
    /// Friendly name (or the entity id).
    pub name: Box<str>,
    /// The device name, if known.
    pub device: Option<Box<str>>,
}

/// Client → core/hub. `Hello` is frozen like [`ServerMsg::Hello`].
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum ClientMsg {
    Hello {
        version: u16,
    },
    Command {
        id: CommandId,
        cmd: Command,
    },
    SaveHouse {
        base_revision: u64,
        doc: Box<str>,
    },
    /// Asks for every entity (registry first, state list as the fallback).
    ListEntities {
        req: u32,
    },
}

/// A message could not be decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeError(pub String);

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "protocol decode error: {}", self.0)
    }
}

impl std::error::Error for DecodeError {}

/// Encodes a message with postcard.
pub fn encode<T: Serialize>(msg: &T) -> Vec<u8> {
    postcard::to_allocvec(msg).expect("postcard serialisation into a Vec cannot fail")
}

/// Decodes a postcard message.
pub fn decode<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, DecodeError> {
    postcard::from_bytes(bytes).map_err(|e| DecodeError(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{AttrValue, EntityDiff, EntityRef, EntityState, SourceId};

    fn r() -> EntityRef {
        EntityRef::new(SourceId(0), "light.demo")
    }

    fn state() -> EntityState {
        EntityState {
            state: "on".into(),
            attributes: vec![
                ("brightness".into(), AttrValue::Num(128.0)),
                (
                    "rgb_color".into(),
                    AttrValue::List(vec![AttrValue::Num(255.0), AttrValue::Num(0.0)]),
                ),
                (
                    "x".into(),
                    AttrValue::Map(vec![("k".into(), AttrValue::Bool(true))]),
                ),
                ("y".into(), AttrValue::Str("s".into())),
                ("z".into(), AttrValue::Null),
            ],
            last_changed: 1.5,
            last_updated: 2.5,
        }
    }

    fn command() -> Command {
        Command::CallService {
            domain: "light".into(),
            service: "turn_on".into(),
            target: r(),
            data: vec![("brightness".into(), AttrValue::Num(10.0))],
            optimistic: Some(OptimisticPatch {
                state: Some("on".into()),
                set_attrs: vec![],
            }),
        }
    }

    fn server_msgs() -> Vec<ServerMsg> {
        vec![
            ServerMsg::Hello {
                version: PROTOCOL_VERSION,
                error: None,
            },
            ServerMsg::Hello {
                version: 9,
                error: Some("unsupported".into()),
            },
            ServerMsg::Snapshot {
                entities: vec![(r(), state())],
            },
            ServerMsg::EntityDelta(vec![
                EntityDiff::Add {
                    id: r(),
                    state: state(),
                },
                EntityDiff::Change {
                    id: r(),
                    state: Some("off".into()),
                    set_attrs: vec![],
                    remove_attrs: vec!["brightness".into()],
                    last_changed: Some(3.0),
                    last_updated: None,
                },
                EntityDiff::Remove { id: r() },
            ]),
            ServerMsg::CommandResult {
                id: CommandId(7),
                outcome: CommandOutcome::Ok,
            },
            ServerMsg::CommandResult {
                id: CommandId(8),
                outcome: CommandOutcome::Err {
                    code: "home_assistant_error".into(),
                    message: "nope".into(),
                },
            },
            ServerMsg::ConnectionState(ConnectionState::Connecting),
            ServerMsg::ConnectionState(ConnectionState::Connected),
            ServerMsg::ConnectionState(ConnectionState::Reconnecting {
                attempt: 3,
                retry_in_ms: 4000,
            }),
            ServerMsg::ConnectionState(ConnectionState::AuthFailed),
            ServerMsg::ConnectionState(ConnectionState::Disconnected),
            ServerMsg::HouseRevision { rev: u64::MAX },
            ServerMsg::Welcome {
                role: Role::Controller,
                house_rev: 3,
            },
        ]
    }

    fn client_msgs() -> Vec<ClientMsg> {
        vec![
            ClientMsg::Hello {
                version: PROTOCOL_VERSION,
            },
            ClientMsg::Command {
                id: CommandId(1),
                cmd: command(),
            },
            ClientMsg::SaveHouse {
                base_revision: 4,
                doc: "(schema: 1)".into(),
            },
        ]
    }

    #[test]
    fn roundtrip_all_variants() {
        for m in server_msgs() {
            let bytes = encode(&m);
            assert_eq!(decode::<ServerMsg>(&bytes).unwrap(), m);
        }
        for m in client_msgs() {
            let bytes = encode(&m);
            assert_eq!(decode::<ClientMsg>(&bytes).unwrap(), m);
        }
    }

    #[test]
    fn garbage_is_a_decode_error() {
        assert!(decode::<ServerMsg>(&[0xff, 0xff, 0xff]).is_err());
        assert!(decode::<ClientMsg>(&[]).is_err());
    }

    /// D4: the version handshake must stay decodable by every past and future peer.
    #[test]
    fn hello_layout_is_frozen() {
        assert_eq!(
            encode(&ServerMsg::Hello {
                version: 1,
                error: None
            }),
            [0, 1, 0]
        );
        assert_eq!(encode(&ClientMsg::Hello { version: 1 }), [0, 1]);
    }

    #[test]
    fn roles_are_ordered() {
        assert!(Role::Viewer < Role::Controller && Role::Controller < Role::Admin);
    }

    #[test]
    fn version_is_one() {
        assert_eq!(PROTOCOL_VERSION, 1);
    }
}
