//! The 1.3 feature package (ADR 0067) as pure, tested view-models plus minimal views on
//! the `ds` components. The UI reads only the replica and the house; commands go out
//! through the shell like every other control.

pub mod adjust;
pub mod adjust_view;
pub mod appliance;
pub mod camera;
pub mod energy;
pub mod energy_view;
pub mod heat_sources;
pub mod layer;
pub mod people;
pub mod room;
pub mod room_view;
pub mod screensaver;
pub mod underlay;
pub mod vacuum;
