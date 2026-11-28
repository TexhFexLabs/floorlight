//! Test support: mock Home Assistant, scenarios, fixture houses.
//!
//! Test-only code: it may use threads, locks and blocking I/O freely.

pub mod mock_ha;
pub mod scenario;

pub use mock_ha::{MockHa, MockHaHandle, ServiceCall};
pub use scenario::{Faults, MockEntity, NoiseTraffic, Scenario};
