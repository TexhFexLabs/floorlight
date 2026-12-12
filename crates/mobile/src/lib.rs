//! The iOS app's Rust core (ADR 0071).
//!
//! Swift owns the process: a SwiftUI app with a `CAMetalLayer`-backed view, touches,
//! lifecycle, the Keychain, the QR scanner and RoomPlan. Everything else runs here: the
//! shell shared with the desktop and the web client (`floorlight_ui::app::Shell`), the
//! renderer on the layer, and the hub link shared with the desktop
//! (`floorlight_link`). The C ABI is in `ffi`; the rest is safe Rust and tested natively.

pub mod app;
pub mod config;
pub mod ffi;
pub mod first_run;
pub mod host;
pub mod keys;
pub mod lifecycle;
pub mod platform;
pub mod qr;
pub mod surface;
pub mod touch;
