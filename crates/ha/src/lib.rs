//! Home Assistant WebSocket protocol types and sans-io client state machine.

pub mod backoff;
pub mod client;
pub mod compressed;
pub mod login;
pub mod time;
#[cfg(feature = "tokio")]
pub mod tokio_transport;
pub mod wire;

pub use backoff::Backoff;
pub use client::{
    AuthListResult, HISTORY_TIMEOUT_MS, HaClient, HaClientConfig, HaUser, HistoryResult, Input,
    Outputs, PING_INTERVAL_MS, Token, TtsEngine, TtsEnginesResult,
};
pub use compressed::decode_compressed;
pub use wire::{HaCoreConfig, HaError, Incoming, parse_incoming};
