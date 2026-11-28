//! Hub/client wire messages (serde + postcard) and the protocol version.

pub mod entity;

pub use entity::{
    AttrValue, Attributes, EntityDiff, EntityId, EntityRef, EntityState, SourceId, attr,
};
