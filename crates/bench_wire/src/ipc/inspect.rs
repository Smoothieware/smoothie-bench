//! Inspection queries of `ipc` (plan improve-6), split out to keep each file readable.
use serde::{Deserialize, Serialize};

/// Inspection requests. Stock coordinates are in the workpiece's own lattice frame (the part frame minus the
/// stock origin, translated by the server), in nanometres so the query stays `Eq`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum InspectQuery {
    /// One axis-aligned section.
    Section {
        /// Workpiece the caller displays.
        workpiece: String,
        /// Its epoch.
        epoch: u32,
        /// Stock origin the server translated with, nm; a different current origin is a stale request.
        origin_nm: [i64; 3],
        /// Plane normal: 0 X, 1 Y, 2 Z.
        axis: u8,
        /// Plane coordinate in the lattice frame, nm.
        position_nm: i64,
        /// The starting stock instead of the current part.
        baseline: bool,
        /// Settled quality instead of preview.
        settled: bool,
    },
    /// The starting stock as a surface.
    Baseline {
        /// Workpiece the caller displays.
        workpiece: String,
        /// Its epoch.
        epoch: u32,
        /// Stock origin the server translated with, nm.
        origin_nm: [i64; 3],
    },
    /// Starting-stock and current material at points.
    Classify {
        /// Workpiece the caller displays.
        workpiece: String,
        /// Its epoch.
        epoch: u32,
        /// Stock origin the server translated with, nm.
        origin_nm: [i64; 3],
        /// Starting-stock reset of the displayed geometry.
        reset_op: u64,
        /// Newest operation of the displayed geometry.
        cutoff_op: u64,
        /// Lattice-frame points, nm (at most 256 triangles' worth per query).
        points_nm: Vec<[i64; 3]>,
    },
    /// A page of the part-relative motion trace.
    Trace {
        /// Records after this sequence (exclusive).
        after: Option<u64>,
        /// Records before this sequence (exclusive).
        before: Option<u64>,
        /// Most records returned (1 to 4096).
        limit: u16,
    },
}

/// The simulator's starting-stock answer: lattice-frame arrays the server translates and wraps as `SBIB`.
#[derive(Debug, Serialize, Deserialize)]
pub struct InspectBaselineReply {
    /// Identity and counts.
    pub meta: bench_types::inspection::InspectionBaselineMeta,
    /// Packed arrays (`MeshArrays::encode`), lattice frame, base64.
    pub arrays_b64: String,
}
