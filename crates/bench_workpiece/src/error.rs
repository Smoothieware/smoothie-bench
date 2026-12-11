//! Errors of the workpiece engine with the stable codes of spec 04 4.19. Errors are values, never panics.
use thiserror::Error;

/// A workpiece failure. `code()` is the stable machine-readable code.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum WorkpieceError {
    /// A bounds dimension above 2000 mm, or empty bounds.
    #[error("WP_BOUNDS_TOO_LARGE: {0}")]
    BoundsTooLarge(String),
    /// Full pitch outside 0.01 to 1.0 mm.
    #[error("WP_PITCH_OUT_OF_RANGE: pitch {0} mm is outside 0.01..=1.0")]
    PitchOutOfRange(f64),
    /// A level outside the allowed range.
    #[error("WP_LEVEL_OUT_OF_RANGE: {0}")]
    LevelOutOfRange(String),
    /// The tile store could not grow or be mapped.
    #[error("WP_STORE_ERROR: {0}")]
    Store(String),
    /// A shared directory slot stayed unstable through the bounded read attempts.
    #[error("WP_TILE_BUSY: shared directory slot {0} is being updated")]
    TileBusy(u32),
    /// Too many lattice nodes.
    #[error("WP_LATTICE_TOO_BIG: {0} nodes")]
    LatticeTooBig(f64),
    /// The edit would exceed `max_memory_bytes`.
    #[error("WP_MEMORY_LIMIT: {0} bytes would exceed the limit")]
    MemoryLimit(u64),
    /// A ray would exceed `max_intervals_per_ray`.
    #[error("WP_RAY_INTERVAL_LIMIT: a ray would hold {0} intervals")]
    RayIntervalLimit(usize),
    /// Too many tags.
    #[error("WP_TAG_LIMIT: more than 255 tags")]
    TagLimit,
    /// Material id not in the table.
    #[error("WP_MATERIAL_UNKNOWN: material {0}")]
    MaterialUnknown(u8),
    /// Tool profile fails validation.
    #[error("WP_TOOL_PROFILE_INVALID: {0}")]
    ToolProfileInvalid(String),
    /// A non-axisymmetric cutting tool was requested.
    #[error("WP_TOOL_NOT_REVOLVED: {0}")]
    ToolNotRevolved(String),
    /// A sweep needs more than 100 000 substeps.
    #[error("WP_SWEEP_TOO_LONG: {0} substeps")]
    SweepTooLong(u64),
    /// `DeleteConnectedBody` exceeded its node cap.
    #[error("WP_FLOOD_LIMIT: more than {0} nodes")]
    FloodLimit(u64),
    /// Export or import file failure.
    #[error("WP_IO_ERROR: {0}")]
    Io(String),
    /// A file or record failed its checksum or structure check.
    #[error("WP_FILE_CORRUPT: {0}")]
    FileCorrupt(String),
    /// A file or record of a newer, unknown format version.
    #[error("WP_VERSION_UNSUPPORTED: {0}")]
    VersionUnsupported(String),
    /// Refinement needs ops the op log dropped (spec 12 12.4).
    #[error("RES_LOG_TRUNCATED: {0}")]
    LogTruncated(String),
    /// A level change was superseded (epoch or level changed while the job ran).
    #[error("RES_REFINE_STALE: {0}")]
    RefineStale(String),
    /// A layer op with inconsistent arguments.
    #[error("WP_LAYER_OP_INVALID: {0}")]
    LayerOpInvalid(String),
    /// Invalid or excessively expensive probe query.
    #[error("WP_PROBE_QUERY_INVALID: {0}")]
    ProbeQueryInvalid(String),
    /// A feature that a later milestone delivers; `code` is stable.
    #[error("{code}: {message}")]
    Unimplemented {
        /// Stable code, for example `WP_REFIXTURE_UNAVAILABLE`.
        code: &'static str,
        /// Explanation.
        message: String,
    },
}

impl WorkpieceError {
    /// The stable code of spec 04 4.19.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            WorkpieceError::BoundsTooLarge(_) => "WP_BOUNDS_TOO_LARGE",
            WorkpieceError::PitchOutOfRange(_) => "WP_PITCH_OUT_OF_RANGE",
            WorkpieceError::LevelOutOfRange(_) => "WP_LEVEL_OUT_OF_RANGE",
            WorkpieceError::Store(_) => "WP_STORE_ERROR",
            WorkpieceError::TileBusy(_) => "WP_TILE_BUSY",
            WorkpieceError::LatticeTooBig(_) => "WP_LATTICE_TOO_BIG",
            WorkpieceError::MemoryLimit(_) => "WP_MEMORY_LIMIT",
            WorkpieceError::RayIntervalLimit(_) => "WP_RAY_INTERVAL_LIMIT",
            WorkpieceError::TagLimit => "WP_TAG_LIMIT",
            WorkpieceError::MaterialUnknown(_) => "WP_MATERIAL_UNKNOWN",
            WorkpieceError::ToolProfileInvalid(_) => "WP_TOOL_PROFILE_INVALID",
            WorkpieceError::LayerOpInvalid(_) => "WP_LAYER_OP_INVALID",
            WorkpieceError::ToolNotRevolved(_) => "WP_TOOL_NOT_REVOLVED",
            WorkpieceError::SweepTooLong(_) => "WP_SWEEP_TOO_LONG",
            WorkpieceError::FloodLimit(_) => "WP_FLOOD_LIMIT",
            WorkpieceError::Io(_) => "WP_IO_ERROR",
            WorkpieceError::FileCorrupt(_) => "WP_FILE_CORRUPT",
            WorkpieceError::VersionUnsupported(_) => "WP_VERSION_UNSUPPORTED",
            WorkpieceError::LogTruncated(_) => "RES_LOG_TRUNCATED",
            WorkpieceError::RefineStale(_) => "RES_REFINE_STALE",
            WorkpieceError::ProbeQueryInvalid(_) => "WP_PROBE_QUERY_INVALID",
            WorkpieceError::Unimplemented { code, .. } => code,
        }
    }
}

impl From<std::io::Error> for WorkpieceError {
    fn from(error: std::io::Error) -> Self {
        WorkpieceError::Io(error.to_string())
    }
}
