//! Home Assistant WebSocket protocol types and sans-io client state machine.

pub mod backoff;
pub mod client;
pub mod compressed;
#[cfg(feature = "tokio")]
pub mod tokio_transport;
pub mod wire;

pub use backoff::Backoff;
pub use client::{HaClient, HaClientConfig, Input, Outputs, PING_INTERVAL_MS, Token};
pub use compressed::decode_compressed;
pub use wire::{HaCoreConfig, HaError, Incoming, parse_incoming};
