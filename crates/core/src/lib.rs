//! Sans-io domain core: entity cache, client replica, optimistic commands, metrics.
//!
//! No I/O, no clocks: callers pass time in as monotonic milliseconds.

pub mod cache;

pub use cache::{EntityCache, EntityKey};
