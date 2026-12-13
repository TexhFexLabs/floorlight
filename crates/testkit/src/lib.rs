//! Test support: mock Home Assistant, scenarios, fixture houses.
//!
//! Test-only code: it may use threads, locks and blocking I/O freely.

pub mod fixtures;
pub mod mock_ha;
pub mod mock_hub_client;
pub mod scenario;

pub use mock_ha::{MockHa, MockHaHandle, MockIngress, ServiceCall};
pub use mock_hub_client::{MockHubClient, RecvError, http, pair};
pub use scenario::{Faults, MockEntity, MockUser, NoiseTraffic, Scenario};
