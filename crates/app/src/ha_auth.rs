//! The HA login flow over HTTP (P6.2.1): moved to `floorlight-link` so the iOS app signs in
//! to Home Assistant the same way (ADR 0072).

pub use floorlight_link::ha_auth::*;
