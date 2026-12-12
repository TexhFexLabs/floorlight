//! What Rust asks of the Swift host (ADR 0071). `ffi` implements it with the C callbacks;
//! tests record the calls.

use crate::keys::KeyboardMode;

/// What a scan is for (the C ABI's `uint32_t`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanKind {
    /// The hub's pairing QR code (AVFoundation).
    PairingQr = 0,
    /// A room scan (RoomPlan, ADR 0074).
    Room = 1,
}

/// The Swift host. `wake` is called from the I/O thread; everything else from the main
/// thread (the thread that calls into `ffi`).
pub trait Platform: Send + Sync {
    /// Draw a frame soon (unpause the display link).
    fn request_redraw(&self);
    /// Server messages are waiting: call `fl_app_wake` on the main thread.
    fn wake(&self);
    /// Show or hide the system keyboard.
    fn set_keyboard(&self, mode: KeyboardMode);
    /// Store the paired hub in the Keychain (`None`: delete it).
    fn save_credentials(&self, json: Option<&str>);
    fn open_url(&self, url: &str);
    fn copy_text(&self, text: &str);
    /// Open a native scanner; the result comes back through `fl_app_scanned`.
    fn request_scan(&self, kind: ScanKind);
}

/// The waker the in-process pair uses on the client side: wakes Swift.
pub(crate) struct PlatformWaker(pub std::sync::Arc<dyn Platform>);

impl floorlight_core::Waker for PlatformWaker {
    fn wake(&self) {
        self.0.wake();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Records every call as a short string.
    #[derive(Default)]
    pub struct Recorder(Mutex<Vec<String>>);

    impl Recorder {
        fn push(&self, s: String) {
            if let Ok(mut v) = self.0.lock() {
                v.push(s);
            }
        }

        pub fn calls(&self) -> Vec<String> {
            self.0
                .lock()
                .map(|v| {
                    v.iter()
                        .filter(|c| !matches!(c.as_str(), "redraw" | "wake"))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default()
        }

        pub fn count(&self, what: &str) -> usize {
            self.0
                .lock()
                .map(|v| v.iter().filter(|c| c.as_str() == what).count())
                .unwrap_or(0)
        }
    }

    impl Platform for Recorder {
        fn request_redraw(&self) {
            self.push("redraw".into());
        }
        fn wake(&self) {
            self.push("wake".into());
        }
        fn set_keyboard(&self, mode: KeyboardMode) {
            self.push(format!("keyboard:{}", mode as u32));
        }
        fn save_credentials(&self, json: Option<&str>) {
            self.push(format!("save_credentials:{}", json.unwrap_or("-")));
        }
        fn open_url(&self, url: &str) {
            self.push(format!("open:{url}"));
        }
        fn copy_text(&self, text: &str) {
            self.push(format!("copy:{text}"));
        }
        fn request_scan(&self, kind: ScanKind) {
            self.push(format!("scan:{}", kind as u32));
        }
    }
}
