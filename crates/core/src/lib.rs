//! Sans-io domain core: entity cache, client replica, optimistic commands, metrics.
//!
//! No I/O, no clocks: callers pass time in as monotonic milliseconds.

pub mod cache;
pub mod replica;
pub mod transport;

pub use cache::{EntityCache, EntityKey};
pub use replica::{COMMAND_TIMEOUT_MS, Replica, toggle_light};
pub use transport::{ClientEnd, IN_PROC_CAPACITY, SendError, ServerEnd, Waker, in_proc_pair};
