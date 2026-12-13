//! House model (RON), schema versioning and mesh generation.

pub mod cache;
pub mod edges;
pub mod edit;
pub mod floors;
pub mod import;
#[cfg(feature = "fs")]
pub mod io;
pub mod mesh;
pub mod model;
pub mod openings;
pub mod outline;
pub mod parts;
pub mod presets;
pub mod roof;
pub mod rooms;
pub mod shapes;
pub mod snap;
pub mod underlay;
pub mod validate;
pub mod walls;

pub use cache::GeometryCache;
pub use edges::{feature_edges, feature_edges_tagged};
pub use floors::{
    FloorGeometry, FloorMeshes, HouseGeometry, OUTDOOR_TAG, build_floor_geometry,
    build_floor_meshes, build_geometry,
};
pub use mesh::{Mesh, WallMesh};
pub use model::*;
pub use openings::{OpeningPivot, opening_pivots};
pub use parts::{
    DOOR_OPEN_DEG, Part, PartRole, PartSpace, Shape, WINDOW_TILT_DEG, leaf_model, leaf_parts,
    object_parts, sash_model,
};
pub use roof::{ROOF_TAG, RoofGeometry, build_roof};
pub use validate::{Finding, FindingKind, validate_floor, validate_house};
pub use walls::{GeometryError, build_wall_mesh, wall_chains, wall_footprints};
