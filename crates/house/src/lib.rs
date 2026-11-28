//! House model (RON), schema versioning and mesh generation.

#[cfg(feature = "fs")]
pub mod io;
pub mod model;

pub use model::*;
