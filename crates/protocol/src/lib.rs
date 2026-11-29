//! Hub/client wire messages (serde + postcard) and the protocol version.

pub mod entity;
pub mod msg;

pub use entity::{
    AttrValue, Attributes, EntityDiff, EntityId, EntityRef, EntityState, SourceId, attr,
};
pub use msg::{
    ClientMsg, Command, CommandId, CommandOutcome, ConnectionState, DecodeError, EntityInfo,
    ListSource, OptimisticPatch, PROTOCOL_VERSION, Role, ServerMsg, decode, encode,
};
