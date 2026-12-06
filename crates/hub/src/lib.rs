//! Hub server: WebSocket endpoint, pairing, device tokens (phase 3).
//!
//! The sans-io parts ([`fanout`], [`pairing`], [`roles`]) build without the `server` feature and are
//! tested without sockets. [`server`] is the axum glue (native only).

pub mod fanout;
pub mod pairing;
#[cfg(feature = "server")]
pub mod pin;
pub mod profiles;
pub mod registry;
pub mod roles;
#[cfg(feature = "server")]
pub mod server;
pub mod store;
