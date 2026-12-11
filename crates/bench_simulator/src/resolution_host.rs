//! Resolution manager of the session's workpiece (spec 12 sections 12.5 to 12.9, plan 12 AR-11): it keeps the
//! interests (tool tip, client views, render cameras, pins, level requests), runs the planner every 100 ms of
//! wall time, coarsens cells on the simulation thread, refines them on worker threads and swaps the results
//! in, and builds the statistics of `GET .../resolution`.
//!
//! Every decision that changes a level goes through the engine (`prepare_level_change`, `LevelJob::run`,
//! `finish_level_change`, `set_cell_level_now`, `force_uniform_level`), so the journal and the store see
//! `TileLevelChanged` like any other change.
use bench_types::resolution::{
    CellLevel, FlowEvent, FlowStatus, InterestSource, OpLogStats, PinRequest, PinView, PrecisionRegionView,
    PrecisionWindowView, Region, ResolutionCommand, ResolutionMode, ResolutionPolicy, ResolutionStats,
};
use bench_types::snapshot::CommandError;
use bench_types::{BenchLogger, LogEvent, SimTime};
use bench_workpiece::engine::levels::{LevelJob, LevelResult};
use bench_workpiece::resolution::budget::CellInfo;
use bench_workpiece::resolution::interest::{
    clip_box, nozzle_region, tool_tip_region, InterestRegistry, RENDER_TTL_MS, VIEW_TTL_MS,
};
use bench_workpiece::resolution::planner::{plan, PlannerInput, CLASS_TOOL};
use bench_workpiece::resolution::precision::{PrecisionRequest, MIN_PRECISION_LEVEL};
use bench_workpiece::types::{Aabb, CellId};
use bench_workpiece::{TriDexelWorkpiece, WorkpieceError};
use glam::DVec3;
use std::collections::BTreeMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
mod part;

/// Planner period, ms of wall time.
pub const PLAN_EVERY_MS: u64 = 100;
/// A correctness or tool refinement older than this is late (flow cause `refinement_backlog`).
pub const REFINE_LATE_MS: u64 = 500;
/// Refinements in flight per worker.
const IN_FLIGHT_PER_WORKER: usize = 2;
/// Look-ahead of the tool-tip interest, ms (spec 12.5).
const TOOL_LOOKAHEAD_MS: f64 = 250.0;
/// Lifetime of the tool-tip interest after the last segment, ms of wall time.
const TOOL_TTL_MS: u64 = 2_000;

type Ticket = (u64, Result<LevelResult, WorkpieceError>);

/// Refinement workers (plain threads: one job is one cell, seconds at most).
struct Workers {
    jobs: Option<Sender<(u64, LevelJob)>>,
    results: Receiver<Ticket>,
    handles: Vec<JoinHandle<()>>,
}

impl Workers {
    fn new(count: usize) -> Self {
        let (job_tx, job_rx) = channel::<(u64, LevelJob)>();
        let (result_tx, results) = channel::<Ticket>();
        let job_rx = Arc::new(Mutex::new(job_rx));
        let handles = (0..count.max(1))
            .map(|i| {
                let rx = Arc::clone(&job_rx);
                let tx = result_tx.clone();
                std::thread::Builder::new()
                    .name(format!("bench-refine-{i}"))
                    .spawn(move || loop {
                        let next = rx.lock().map(|r| r.recv());
                        let Ok(Ok((generation, job))) = next else { return };
                        if tx.send((generation, job.run())).is_err() {
                            return;
                        }
                    })
                    .ok()
            })
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default();
        Self { jobs: Some(job_tx), results, handles }
    }

    fn len(&self) -> usize {
        self.handles.len()
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.jobs = None;
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Timer {
    last_changed_ms: u64,
    coarser_since_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug)]
struct Flight {
    started_ms: u64,
    class: u8,
}

/// Half width of the refined square under a firing laser, mm.
const BEAM_INTEREST_MM: f64 = 2.0;

/// What a tick did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TickOutcome {
    /// Some cell changed level (the store must republish).
    pub changed: bool,
    /// A correctness or tool refinement waits longer than [`REFINE_LATE_MS`].
    pub refine_late: bool,
    /// The latest plan does not fit the budget.
    pub over_budget: bool,
    /// Estimated bytes over the budget (1.0 = at the budget).
    pub budget_ratio: f64,
    /// Warning codes raised by this tick, with a message.
    pub warnings: Vec<(&'static str, String)>,
}

/// A flow command the session (which owns the flow controller) must apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowRequest {
    /// New pace settings.
    Configure(bench_types::resolution::FlowSettingsPatch),
    /// "Resume now".
    ResumeNow,
    /// Whether a load Held resumes by itself.
    ResumeAutomatically(bool),
}

/// The resolution manager.
pub struct ResolutionHost {
    policy: ResolutionPolicy,
    interests: InterestRegistry,
    timers: Vec<Timer>,
    in_flight: BTreeMap<CellId, Flight>,
    workers: Workers,
    generation: u64,
    last_plan_ms: Option<u64>,
    counts: [u64; 3],
    pins: BTreeMap<String, PinView>,
    estimated_bytes: u64,
    over_budget: bool,
    /// Wall time of the latest tick or command, ms (interest lifetimes are wall time).
    now_ms: u64,
}

impl std::fmt::Debug for ResolutionHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResolutionHost")
            .field("mode", &self.policy.mode)
            .field("in_flight", &self.in_flight.len())
            .finish_non_exhaustive()
    }
}

fn invalid(message: impl Into<String>) -> CommandError {
    CommandError::new("command.invalid_argument", message)
}

fn engine_error(e: &WorkpieceError) -> CommandError {
    CommandError::new(e.code(), e.to_string())
}

fn region_of(request: &PinRequest) -> Result<Region, CommandError> {
    let ok = request.min.iter().chain(&request.max).all(|v| v.is_finite())
        && request.min.iter().zip(&request.max).all(|(a, b)| a <= b);
    if !ok {
        return Err(invalid("a pin box needs finite min <= max on every axis"));
    }
    Ok(Region::Aabb { min: request.min, max: request.max })
}
