//! The I/O side's waker (moved from `floorlight-app`'s I/O thread for ADR 0071).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use floorlight_core::Waker;
use tokio::sync::Notify;

/// Wakes the I/O runtime: on a UI message (the server-side [`Waker`] of the in-process
/// pair) and on shutdown.
#[derive(Debug, Default)]
pub struct IoWake {
    notify: Notify,
    stop: AtomicBool,
    stop_notify: Notify,
    reconnect: AtomicBool,
}

impl IoWake {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Whether a stop was requested.
    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    /// Resolves on the next wake-up (a UI message).
    pub async fn notified(&self) {
        self.notify.notified().await;
    }

    /// Resolves once a stop is requested.
    pub async fn stopped(&self) {
        if !self.stopping() {
            self.stop_notify.notified().await;
        }
    }

    /// Asks the hub link to drop its session (or its backoff wait) and connect again now
    /// (an app back from the background, ADR 0071).
    pub fn request_reconnect(&self) {
        self.reconnect.store(true, Ordering::Release);
        self.notify.notify_one();
    }

    /// Takes a pending reconnect request.
    pub fn take_reconnect(&self) -> bool {
        self.reconnect.swap(false, Ordering::AcqRel)
    }

    /// Asks every loop that waits on this waker to stop.
    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::Release);
        self.stop_notify.notify_one();
        self.notify.notify_one();
    }
}

impl Waker for IoWake {
    fn wake(&self) {
        self.notify.notify_one();
    }
}
