//! Workpiece configuration, initial shapes, edit operations and edit reports (spec 04 4.3 and 4.10).
use crate::materials::MaterialTable;
use crate::ray_ops::AddPolicy;
use crate::stamp::StampBody;
use crate::sweep::Pose;
use crate::types::{Axis, MaterialId, TagId, TileId};
use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub use bench_types::resolution::ResolutionMode;

/// What exists at t = 0.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum InitialShape {
    /// No material.
    Empty,
    /// The whole bounds.
    Block {
        /// Material.
        material: MaterialId,
    },
    /// A cylinder; `center` is the middle of its axis segment.
    Cylinder {
        /// Cylinder axis.
        axis: Axis,
        /// Centre, `PartFrame` mm.
        center: DVec3,
        /// Radius, mm.
        radius: f64,
        /// Length, mm.
        length: f64,
        /// Material.
        material: MaterialId,
    },
    /// A closed triangle mesh whose bounding box starts at the lattice origin.
    Mesh {
        /// The mesh.
        mesh: crate::mesh::StockMesh,
        /// Material.
        material: MaterialId,
    },
    /// A box smaller than the bounds.
    BlockWithOffset {
        /// Minimum corner.
        min: DVec3,
        /// Maximum corner.
        max: DVec3,
        /// Material.
        material: MaterialId,
    },
    /// A closed mesh with an explicit origin after a part transfer.
    PlacedMesh {
        /// The mesh relative to its minimum corner.
        mesh: crate::mesh::StockMesh,
        /// The minimum corner in the part frame.
        origin: DVec3,
        /// Material.
        material: MaterialId,
    },
    /// A rigidly oriented primitive, retaining an analytic ray intersection.
    OrientedBody {
        /// Solid stock body.
        body: StampBody,
        /// Position and orientation in the part frame.
        pose: Pose,
        /// Material.
        material: MaterialId,
    },
    /// A 16-bit greyscale heightmap (not implemented in M3: `WP_HEIGHTMAP_UNIMPLEMENTED`).
    FromHeightmap {
        /// PNG path.
        path_to_png16: PathBuf,
        /// Height of black.
        z_min: f64,
        /// Height of white.
        z_max: f64,
        /// Material.
        material: MaterialId,
    },
    /// A saved `.sbwp` workpiece (spec 04 4.16).
    FromWorkpieceFile {
        /// File path.
        path: PathBuf,
    },
}

/// Everything needed to create a workpiece.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkpieceConfig {
    /// String id, for example `stock_1`.
    pub id: String,
    /// Lattice origin, `PartFrame` mm.
    pub bounds_min: DVec3,
    /// Upper bounds corner.
    pub bounds_max: DVec3,
    /// Level-0 pitch, mm (0.01 ..= 1.0).
    pub full_pitch_mm: f64,
    /// Resolution mode.
    pub resolution_mode: ResolutionMode,
    /// Coarsest level.
    pub k_max: i8,
    /// Level of cells nobody looks at in Optimized mode (spec 12.6); untouched stock is created there.
    #[serde(default = "default_background_level")]
    pub background_level: i8,
    /// Finest level inside precision windows.
    pub k_min: i8,
    /// Initial content.
    pub initial: InitialShape,
    /// Materials.
    pub materials: MaterialTable,
    /// Interval cap per ray.
    pub max_intervals_per_ray: u16,
    /// Hard memory cap, bytes.
    pub max_memory_bytes: u64,
    /// Maximum occupied lattice samples visited by a connected-body edit.
    #[serde(default = "default_max_flood_nodes")]
    pub max_flood_nodes: u64,
    /// `optimized_coalesce_max_segments`: in Optimized resolution mode the process dispatcher may merge up to
    /// this many consecutive collinear cutting segments of one tool into one sweep (one edit, one report).
    /// 0 or 1 turns it off; Full mode never merges (spec 11).
    #[serde(default = "default_coalesce_max_segments")]
    pub optimized_coalesce_max_segments: u16,
    /// Change-journal entries kept in memory.
    pub journal_retention_versions: u32,
}

fn default_background_level() -> i8 {
    4
}

const fn default_coalesce_max_segments() -> u16 {
    8
}

const fn default_max_flood_nodes() -> u64 {
    50_000_000
}

impl WorkpieceConfig {
    /// A config with the spec defaults for everything but the id, bounds, pitch and initial shape.
    #[must_use]
    pub fn new(id: &str, bounds_min: DVec3, bounds_max: DVec3, pitch: f64, initial: InitialShape) -> Self {
        Self {
            id: id.to_owned(),
            bounds_min,
            bounds_max,
            full_pitch_mm: pitch,
            resolution_mode: ResolutionMode::Full,
            k_max: 6,
            background_level: 4,
            k_min: -4,
            initial,
            materials: MaterialTable::builtin(),
            max_intervals_per_ray: 4096,
            max_memory_bytes: 2 << 30,
            journal_retention_versions: 100_000,
            max_flood_nodes: default_max_flood_nodes(),
            optimized_coalesce_max_segments: default_coalesce_max_segments(),
        }
    }
}

/// How a stamp body moves.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SweepPath {
    /// Start pose.
    pub start: Pose,
    /// End pose.
    pub end: Pose,
    /// Largest substep, mm (chosen by the caller, spec 04 4.10.3).
    pub max_substep_mm: f64,
}

/// A body swept along a path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StampSweep {
    /// The body.
    pub body: StampBody,
    /// The path.
    pub path: SweepPath,
    /// Tag of the surfaces it creates.
    pub tag: TagId,
}

/// Parameters of an additive sweep.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AddParams {
    /// Deposited material.
    pub material: MaterialId,
    /// Overlap policy.
    pub policy: AddPolicy,
    /// Interval flags.
    pub flags: u8,
}

/// One edit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "op")]
pub enum EditOp {
    /// Remove the material a body sweeps (milling, drilling, kerf).
    Subtract {
        /// The sweep.
        sweep: StampSweep,
    },
    /// Add the material a body sweeps.
    Add {
        /// The sweep.
        sweep: StampSweep,
        /// Material and policy.
        params: AddParams,
    },
    /// Remove an axis-aligned box.
    SubtractBox {
        /// Minimum corner.
        min: DVec3,
        /// Maximum corner.
        max: DVec3,
    },
    /// Add an axis-aligned box.
    AddBox {
        /// Minimum corner.
        min: DVec3,
        /// Maximum corner.
        max: DVec3,
        /// Material.
        material: MaterialId,
        /// Tag.
        tag: TagId,
    },
    /// Replace the content by an initial shape.
    Reset {
        /// New content.
        shape: InitialShape,
    },
    /// Rigid transform of the part (spec 04 4.15; `WP_REFIXTURE_UNIMPLEMENTED` in M3).
    Refixture {
        /// Row-major 3x4 transform.
        transform: [f64; 12],
    },
    /// Laser and plotter layer operation (spec 04 4.14, plan 04 WP-28). Routed to `apply_layer`; it is not
    /// logged itself (`AblateColumns` logs one `SubtractBox` per column).
    LayerOp {
        /// The operation.
        layer: crate::layers::LayerOp,
    },
    /// Remove the connected body around a seed.
    DeleteConnectedBody {
        /// Seed point.
        seed: DVec3,
    },
    /// Resolved removal of a connected body. Stored in the op log so replay does not repeat the flood.
    SubtractBoxes {
        /// Disjoint lateral footprints and their material spans in the part frame.
        boxes: Vec<crate::types::Aabb>,
    },
}

/// What one edit did (spec 04 4.10.7).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EditReport {
    /// Index of the op in the op log.
    pub op_index: u64,
    /// Tiles whose content changed, sorted.
    pub changed_tiles: Vec<TileId>,
    /// Volume removed, mm^3 (Z-set estimate).
    pub removed_volume_mm3: f64,
    /// Volume added, mm^3 (Z-set estimate).
    pub added_volume_mm3: f64,
    /// Largest top-of-ray lowering among changed Z rays, mm.
    pub max_depth_below_surface_mm: f64,
    /// Rays evaluated.
    pub rays_touched: u64,
    /// Finest and coarsest level among changed tiles.
    pub level_range: (i8, i8),
    /// The body reached outside the lattice.
    pub clipped: bool,
    /// A tile change was refused (interval limit).
    pub partial: bool,
    /// Workpiece version after the edit.
    pub new_version: u64,
    /// Diagnostic only.
    pub elapsed_micros: u64,
}
