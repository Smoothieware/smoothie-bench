//! Read-only inspection of the active stock (plan improve-6 sections 2 and 3). Requests name the workpiece,
//! epoch and stock origin the caller displays; any difference is a stale request, never an answer about
//! another stock. Each query runs under a wall-clock work budget polled between rows, so a slow section
//! returns "busy" and the caller keeps its last labelled result instead of stalling the simulation.
use super::{Active, WorkpieceHost};
use base64::Engine as _;
use bench_types::inspection::{InspectionBaselineMeta, InspectionClassification, InspectionSection};
use bench_types::snapshot::CommandError;
use bench_wire::ipc::{InspectBaselineReply as BaselineReply, InspectQuery};
use bench_workpiece::engine::inspection::{Cutoff, InspectError, InspectQuality, InspectSource};
use bench_workpiece::inspection_wire::MeshArrays;
use bench_workpiece::{Axis, TriDexelWorkpiece};
use glam::DVec3;
use std::time::{Duration, Instant};

const PREVIEW_BUDGET: Duration = Duration::from_millis(250);
const SETTLED_BUDGET: Duration = Duration::from_millis(1500);
const BASELINE_BUDGET: Duration = Duration::from_secs(3);
/// Points per simulator query (256 triangles, two samples each), keeping requests below 128 KiB.
pub(crate) const MAX_CLASSIFY_POINTS_PER_QUERY: usize = 512;

fn inspect_error(error: InspectError) -> CommandError {
    match error {
        InspectError::HistoryUnavailable(why) => CommandError::new("inspection.baseline_unavailable", why),
        InspectError::Budget(why) => CommandError::new("inspection.busy", why),
        InspectError::Cancelled => CommandError::new(
            "inspection.busy",
            "the inspection exceeded its work budget; keep the last result",
        ),
        InspectError::Workpiece(error) => CommandError::new("command.invalid_argument", error.to_string()),
    }
}

fn stale(why: &str) -> CommandError {
    CommandError::new("inspection.stale_identity", why)
}

/// Millimetres from nanometres.
fn mm(nm: i64) -> f64 {
    nm as f64 * 1e-6
}

/// Nanometres from millimetres, as the server rounds them.
pub(crate) fn nm(mm: f64) -> i64 {
    (mm * 1e6).round() as i64
}

fn json<T: serde::Serialize>(value: &T) -> Result<String, CommandError> {
    serde_json::to_string(value).map_err(|error| CommandError::new("query.encode", error.to_string()))
}

fn op(index: u64) -> String {
    index.to_string()
}

impl WorkpieceHost {
    /// The workpiece identity the part trace follows.
    pub(crate) fn trace_identity(&self) -> Option<(&str, u32)> {
        self.workpiece.as_ref().map(|active| (active.request.id.as_str(), self.epoch))
    }

    fn identify(&self, workpiece: &str, epoch: u32, origin_nm: [i64; 3]) -> Result<&Active, CommandError> {
        let active =
            self.workpiece.as_ref().filter(|active| active.request.id == workpiece).ok_or_else(|| {
                CommandError::new("workpiece.not_found", format!("no workpiece {workpiece}"))
            })?;
        if epoch != self.epoch {
            return Err(stale("the workpiece epoch changed"));
        }
        if active.request.origin_in_machine_mm.map(nm) != origin_nm {
            return Err(stale("the stock moved"));
        }
        Ok(active)
    }

    fn inspection_stock(&self, query: &InspectQuery) -> Result<&TriDexelWorkpiece, CommandError> {
        match query {
            InspectQuery::Section { workpiece, epoch, origin_nm, .. }
            | InspectQuery::Baseline { workpiece, epoch, origin_nm }
            | InspectQuery::Classify { workpiece, epoch, origin_nm, .. } => {
                Ok(&self.identify(workpiece, *epoch, *origin_nm)?.wp)
            }
            InspectQuery::Trace { .. } => {
                Err(CommandError::new("command.invalid_argument", "trace is not a stock query"))
            }
        }
    }

    pub(crate) fn inspection_job(
        &self,
        query: InspectQuery,
        generation: u32,
    ) -> Result<
        impl FnOnce(&std::sync::atomic::AtomicBool) -> Result<String, CommandError> + Send + 'static,
        CommandError,
    > {
        let include_tiles = matches!(query, InspectQuery::Section { baseline: false, .. });
        let wp = self.inspection_stock(&query)?.inspection_snapshot(include_tiles).map_err(inspect_error)?;
        Ok(move |cancelled: &std::sync::atomic::AtomicBool| {
            inspect_stock(&wp, query, generation, &|| cancelled.load(std::sync::atomic::Ordering::Relaxed))
        })
    }

    /// Synchronous inspection for deterministic in-process replay and tests.
    pub(crate) fn inspect(&self, query: InspectQuery, generation: u32) -> Result<String, CommandError> {
        inspect_stock(self.inspection_stock(&query)?, query, generation, &|| false)
    }
}

fn inspect_stock(
    wp: &TriDexelWorkpiece,
    query: InspectQuery,
    generation: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<String, CommandError> {
    match query {
        InspectQuery::Section { workpiece, epoch, origin_nm: _, axis, position_nm, baseline, settled } => {
            let axis = match axis {
                0 => Axis::X,
                1 => Axis::Y,
                2 => Axis::Z,
                _ => return Err(CommandError::new("command.invalid_argument", "axis must be x, y or z")),
            };
            let source = if baseline { InspectSource::Baseline } else { InspectSource::Current };
            let quality = if settled { InspectQuality::Settled } else { InspectQuality::Preview };
            let deadline = Instant::now() + if settled { SETTLED_BUDGET } else { PREVIEW_BUDGET };
            let grid = wp
                .section(axis, mm(position_nm), source, quality, &|| cancelled() || Instant::now() > deadline)
                .map_err(inspect_error)?;
            let config = wp.config();
            let (pa, pb) = axis.plane_axes();
            json(&InspectionSection {
                piece_id: workpiece,
                generation,
                epoch,
                version: wp.version(),
                axis: ["x", "y", "z"][axis_index(axis)].into(),
                source: if baseline { "baseline" } else { "current" }.into(),
                quality: if settled { "settled" } else { "preview" }.into(),
                exact: grid.exact,
                coordinate_mm: grid.coordinate_mm,
                reset_op: op(grid.cutoff.reset_op),
                cutoff_op: op(grid.cutoff.cutoff_op),
                u_axis: unit(pa).to_array(),
                v_axis: unit(pb).to_array(),
                first_center_mm: grid.first_center.to_array(),
                step_u_mm: grid.step_u.to_array(),
                step_v_mm: grid.step_v.to_array(),
                spacing_mm: grid.spacing_mm,
                stride: grid.stride,
                width: grid.width,
                height: grid.height,
                empty: grid.material_ids.iter().all(|&id| id == 0),
                material_ids_b64: base64::engine::general_purpose::STANDARD.encode(&grid.material_ids),
                bounds_min_mm: config.bounds_min.to_array(),
                bounds_max_mm: config.bounds_max.to_array(),
            })
        }
        InspectQuery::Baseline { workpiece, epoch, origin_nm: _ } => {
            let deadline = Instant::now() + BASELINE_BUDGET;
            let baseline =
                wp.baseline_mesh(&|| cancelled() || Instant::now() > deadline).map_err(inspect_error)?;
            let arrays = MeshArrays::from_surface(&baseline.mesh, [0.0; 3]);
            json(&BaselineReply {
                meta: InspectionBaselineMeta {
                    piece_id: workpiece,
                    generation,
                    epoch,
                    version: wp.version(),
                    reset_op: op(baseline.cutoff.reset_op),
                    level: baseline.level,
                    spacing_mm: baseline.spacing_mm,
                    vertex_count: arrays.positions.len() as u32,
                    index_count: arrays.indices.len() as u32,
                    frame: "part".into(),
                    empty: arrays.indices.is_empty(),
                },
                arrays_b64: base64::engine::general_purpose::STANDARD.encode(arrays.encode()),
            })
        }
        InspectQuery::Classify { workpiece, epoch, origin_nm: _, reset_op, cutoff_op, points_nm } => {
            if points_nm.len() > MAX_CLASSIFY_POINTS_PER_QUERY {
                return Err(CommandError::new("command.invalid_argument", "at most 512 points per query"));
            }
            let current = wp.inspection_cutoff().map_err(inspect_error)?;
            if reset_op != current.reset_op || cutoff_op > current.cutoff_op {
                return Err(stale("the displayed geometry belongs to another reset or a later operation"));
            }
            let points: Vec<DVec3> =
                points_nm.iter().map(|p| DVec3::new(mm(p[0]), mm(p[1]), mm(p[2]))).collect();
            let deadline = Instant::now() + SETTLED_BUDGET;
            let classes = wp
                .classify_points(&points, Cutoff { reset_op, cutoff_op }, &|| {
                    cancelled() || Instant::now() > deadline
                })
                .map_err(inspect_error)?;
            json(&InspectionClassification {
                piece_id: workpiece,
                generation,
                epoch,
                serial: 0,
                revision: 0,
                classes,
            })
        }
        InspectQuery::Trace { .. } => {
            Err(CommandError::new("command.invalid_argument", "trace is not a stock query"))
        }
    }
}
fn axis_index(axis: Axis) -> usize {
    match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    }
}

fn unit(axis: Axis) -> DVec3 {
    [DVec3::X, DVec3::Y, DVec3::Z][axis_index(axis)]
}
