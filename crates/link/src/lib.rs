//! The client role's link to a hub, shared by the desktop app (`floorlight-app`) and the
//! iOS app (`floorlight-mobile`, ADR 0071): pairing with certificate pinning (ADR 0037),
//! the hub WebSocket with reconnect and resync, and the I/O waker.
//!
//! No window system and no hub server here, so the crate builds for iOS.

pub mod ha_auth;
pub mod hub_client;
pub mod ingress;
pub mod wake;

pub use wake::IoWake;
