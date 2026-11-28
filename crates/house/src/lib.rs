//! House model (RON), schema versioning and mesh generation.

#[cfg(feature = "fs")]
pub mod io;
pub mod mesh;
pub mod model;
pub mod openings;
pub mod walls;

pub use mesh::{Mesh, WallMesh};
pub use model::*;
pub use openings::{OpeningPivot, opening_pivots};
pub use walls::{GeometryError, build_wall_mesh, wall_footprints};
