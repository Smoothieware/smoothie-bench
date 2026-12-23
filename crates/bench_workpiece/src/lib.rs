//! Tri-dexel workpiece of smoothie-bench (spec 04, plan 04): tiles of sorted material intervals along three
//! perpendicular ray sets, edited by tool stamps and sweeps, published to other processes as `SBTL` records in a
//! shared-memory tile store.
//!
//! Features: `engine` (default) is the editable workpiece the simulator owns (op log, parallel edits, store
//! writer, exporters); `reader` is everything main and the renderer need (types, record codec, store reader,
//! surface extraction, journal mirror) without the engine's dependencies.
pub mod error;
pub mod inspection_wire;
pub mod journal;
mod laser_response;
pub mod lattice;
pub mod layers;
pub mod material_file;
pub mod materials;
pub mod mesh;
pub mod mesh_shapes;
pub mod ops;
pub mod ray_ops;
pub mod resolution;
pub mod sbwp;
pub mod shm;
pub mod stamp;
pub mod sweep;
pub mod tile;
pub mod tool_profile;
pub mod triangle_mesh;
pub mod types;

#[cfg(feature = "engine")]
pub mod engine;
#[cfg(feature = "engine")]
pub mod export;
#[cfg(feature = "engine")]
pub mod query;
#[cfg(feature = "reference")]
pub mod reference;
#[cfg(feature = "engine")]
pub mod validate;

#[cfg(feature = "engine")]
pub use engine::{ResampleReport, TriDexelWorkpiece};
pub use error::WorkpieceError;
pub use laser_response::LaserResponse;
pub use types::{Axis, Interval, TileId};
