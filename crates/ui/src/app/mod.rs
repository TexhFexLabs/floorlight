//! The platform-neutral app (P3.3.1): the state behind the 3D view, the shell around it
//! and the [`Host`] interface that the native binary and the browser client implement.
//! Nothing here needs the OS; the winit event mapping sits behind the `winit` feature.

pub mod host;
#[cfg(feature = "winit")]
pub mod input;
pub mod page;
pub mod profile;
pub mod quality;
pub mod redraw;
pub mod router;
pub mod settings;
pub mod shell;
pub mod state;
pub mod theme;
pub mod touch_lock;
pub mod touch_ui;

pub use host::{DevicePrefs, Host, SetPinError};
pub use page::{NavTarget, Page};
pub use shell::{Key, Modifiers, Scene, Shell, UiState};
pub use state::AppState;
