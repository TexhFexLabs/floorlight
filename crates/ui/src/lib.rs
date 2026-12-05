//! egui overlays, panels, HUD and localisation.

pub mod alerts_ui;
pub mod app;
pub mod chrome;
pub mod climate;
pub mod dashboard;
pub mod devices;
pub mod ds;
pub mod editor;
pub mod first_run;
pub mod floor_stack;
pub mod gesture;
pub mod heat;
pub mod hidden;
pub mod hud;
pub mod i18n;
pub mod info_card;
pub mod kiosk;
pub mod lists;
pub mod media_bar;
pub mod osk;
pub mod overlay;
pub mod panel;
pub mod panels;
pub mod presence;
pub mod profiles;
pub mod qr;
pub mod quick_bar;
pub mod scene_chrome;
pub mod search;
pub mod showcase;

pub use devices::{DeviceKind, DeviceRegistry, PanelCtx};
pub use fluent_bundle::FluentArgs;
pub use gesture::{Gesture, GestureRecognizer, PointerButton, PointerEvent, SwipeDir};
pub use hud::{DebugHud, banner_text, connection_banner};
pub use i18n::{I18n, language_from_locale};
pub use panel::{DetailPanel, PanelLayout, PanelOutput, PanelTarget};
