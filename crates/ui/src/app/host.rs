//! What the shell needs from the platform it runs on (P3.3.1).
//!
//! The native binary (`floorlight-app`) and the browser client (`floorlight-web`) each
//! implement [`Host`]: window and surface, files, the PIN store and the clock's wall time.
//! The shell itself never touches the OS.

use floorlight_house::import::Import;

use crate::I18n;

/// Why a new touch editor PIN was not stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetPinError {
    /// Not 4–8 digits.
    Format,
    /// Storing it failed (the text is shown in the editor bar).
    Failed(String),
}

/// The platform side of the shell.
pub trait Host {
    /// Asks for one more frame (native: `Window::request_redraw`; web: one
    /// `requestAnimationFrame` through winit). Never called while idle.
    fn request_redraw(&mut self);

    /// The 2D layer's input since the last frame.
    fn egui_input(&mut self) -> egui::RawInput;

    /// What the 2D layer asks the platform for (cursor, clipboard, IME, links).
    fn egui_output(&mut self, output: egui::PlatformOutput);

    /// Just before a frame is presented (winit: `pre_present_notify`).
    fn pre_present(&mut self) {}

    /// A new surface after the old one was lost. `None`: try again later.
    fn recreate_surface(&mut self, instance: &wgpu::Instance) -> Option<wgpu::Surface<'static>> {
        let _ = instance;
        None
    }

    /// Wall-clock time in Unix milliseconds (pairing code expiry in the devices panel).
    fn unix_ms(&self) -> u64;

    /// The process's resident memory for the debug HUD, if the platform can tell.
    fn rss_bytes(&mut self) -> Option<u64> {
        None
    }

    /// "Import …" was clicked: start picking a file. The result arrives through
    /// [`Host::take_import`], at once (a modal dialog) or later (a picker drawn in
    /// [`Host::host_ui`]).
    fn pick_import(&mut self) {}

    /// A finished import, if one is waiting.
    fn take_import(&mut self) -> Option<Result<Import, String>> {
        None
    }

    /// Keeps a document whose save conflicted (P3.1.4). Returns where it went (a path or
    /// a download name) for the notice.
    fn save_conflict(&mut self, doc: &str) -> Result<String, String>;

    /// Whether a touch editor PIN is stored.
    fn has_pin(&mut self) -> bool {
        false
    }

    /// Whether `pin` is the stored touch editor PIN.
    fn check_pin(&mut self, pin: &str) -> bool {
        let _ = pin;
        false
    }

    /// Stores a new touch editor PIN.
    fn set_pin(&mut self, pin: &str) -> Result<(), SetPinError> {
        let _ = pin;
        Err(SetPinError::Failed(
            "this platform has no touch editor".into(),
        ))
    }

    /// Dialogs the host owns (the client role's pairing, the kiosk file browser), drawn
    /// in the shell's 2D pass.
    fn host_ui(&mut self, ctx: &egui::Context, i18n: &I18n) {
        let _ = (ctx, i18n);
    }
}
