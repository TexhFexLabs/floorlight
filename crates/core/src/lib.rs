//! Sans-io domain core: entity cache, client replica, optimistic commands, metrics.
//!
//! No I/O, no clocks: callers pass time in as monotonic milliseconds.

pub mod alerts;
pub mod announce;
pub mod batch;
pub mod bench;
pub mod cache;
pub mod core;
pub mod deeplink;
pub mod history;
pub mod metrics;
pub mod replica;
pub mod sun;
pub mod throttle;
pub mod transport;
pub mod visual;

pub use batch::{BatchAction, batch_commands};
pub use bench::BenchReport;
pub use cache::{EntityCache, EntityKey};
pub use core::{Core, HaEvents, Upstream};
pub use metrics::{FrameStats, LatencyProbe, StartupMarks};
pub use replica::{COMMAND_TIMEOUT_MS, HaInfo, Replica, toggle};
pub use throttle::{SLIDER_MIN_INTERVAL_MS, Throttle};
pub use transport::{ClientEnd, IN_PROC_CAPACITY, SendError, ServerEnd, Waker, in_proc_pair};
pub use visual::{
    FAN_MAX_RPS, VisualState, WARM_WHITE, climate_visual, cover_visual, fan_visual,
    hs_to_linear_rgb, kelvin_to_linear_rgb, light_visual, lock_visual, onoff_visual,
};
