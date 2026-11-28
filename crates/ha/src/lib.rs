//! Home Assistant WebSocket protocol types and sans-io client state machine.

pub mod compressed;
pub mod wire;

pub use compressed::decode_compressed;
pub use wire::{HaCoreConfig, HaError, Incoming, parse_incoming};
