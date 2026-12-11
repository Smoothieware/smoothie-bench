//! Flow-control (pacing) state of spec 12 section 12.11.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Why the bench slows or stops a board (spec 12 section 12.11; JSON names owned by spec 06 section 6.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum FlowCause {
    /// Record channel backlog.
    QueueHighWater,
    /// The simulator processes records slower than they arrive.
    SimulationLag,
    /// Over the memory budget after coarsening.
    MemoryBudget,
    /// A correctness refinement cannot keep up with the tool.
    RefinementBacklog,
    /// Probe lockstep (Part B).
    ProbePending,
    /// The user paused playback.
    UserPause,
    /// The simulator process is being restarted (Part B).
    SimulatorRecovering,
    /// A blocking compatibility finding in strict mode.
    CompatibilityBlocked,
}

impl FlowCause {
    /// Every cause, in priority order (highest first).
    pub const BY_PRIORITY: [Self; 8] = [
        Self::UserPause,
        Self::CompatibilityBlocked,
        Self::SimulatorRecovering,
        Self::ProbePending,
        Self::RefinementBacklog,
        Self::MemoryBudget,
        Self::SimulationLag,
        Self::QueueHighWater,
    ];

    /// Rank in `BY_PRIORITY` (0 is the highest priority).
    #[must_use]
    pub fn rank(self) -> usize {
        Self::BY_PRIORITY.iter().position(|c| *c == self).unwrap_or(usize::MAX)
    }

    /// Whether the cause comes from load ("Resume now" lifts these; spec 12.11).
    #[must_use]
    pub fn is_load(self) -> bool {
        matches!(
            self,
            Self::QueueHighWater | Self::SimulationLag | Self::MemoryBudget | Self::RefinementBacklog
        )
    }

    /// Whether the operator may temporarily override a hold with this cause.
    #[must_use]
    pub fn allows_resume_now(self) -> bool {
        matches!(self, Self::QueueHighWater | Self::SimulationLag | Self::MemoryBudget)
    }

    /// Snake-case name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::QueueHighWater => "queue_high_water",
            Self::SimulationLag => "simulation_lag",
            Self::MemoryBudget => "memory_budget",
            Self::RefinementBacklog => "refinement_backlog",
            Self::ProbePending => "probe_pending",
            Self::UserPause => "user_pause",
            Self::SimulatorRecovering => "simulator_recovering",
            Self::CompatibilityBlocked => "compatibility_blocked",
        }
    }
}

/// Flow-control state kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum FlowStateKind {
    /// No cause active; nominal window.
    #[default]
    Running,
    /// The window shrinks; the board still advances.
    Throttled,
    /// No new grant; the board stops at its last ceiling.
    Held,
}

impl FlowStateKind {
    /// The `snake_case` name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Throttled => "throttled",
            Self::Held => "held",
        }
    }
}

/// Flow-control state (spec 12 section 12.11). A flat struct (not a tagged enum) so it crosses postcard; its
/// JSON matches plan 12 appendix B (`state`, `primary`, `others`, `window_us`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct FlowState {
    /// Running, Throttled or Held.
    pub state: FlowStateKind,
    /// Highest-priority active cause (`None` when Running).
    pub primary: Option<FlowCause>,
    /// The other active causes, in priority order.
    pub others: Vec<FlowCause>,
    /// Current grant window target, µs of simulated time.
    #[ts(type = "number")]
    pub window_us: u64,
}

/// One Throttled or Held period (the last 20 are kept for `GET .../resolution`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct FlowEvent {
    /// Throttled or Held.
    pub state: FlowStateKind,
    /// Primary cause.
    pub primary: FlowCause,
    /// Every cause seen during the period.
    pub causes: Vec<FlowCause>,
    /// Start, milliseconds since the Unix epoch.
    #[ts(type = "number")]
    pub started_unix_ms: u64,
    /// Duration, ms (`None` while the period lasts).
    #[ts(type = "number | null")]
    pub duration_ms: Option<u64>,
}

/// Flow figures published by the simulator (topic `resolution`, `flow_state` messages, the Held banner).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct FlowStatus {
    /// The state.
    pub flow: FlowState,
    /// Since when, milliseconds since the Unix epoch.
    #[ts(type = "number")]
    pub since_unix_ms: u64,
    /// Records received per second (recent average).
    pub records_in_per_s: f64,
    /// Machine events processed per second.
    pub processed_per_s: f64,
    /// Newest received simulated time minus processed, ms.
    pub backlog_ms: f64,
    /// Fraction of the ingest queue occupied, from 0 to 1.
    pub queue_fill: f64,
    /// Firmware capture-ring drops reported by the boards.
    #[ts(type = "number")]
    pub dropped_records: u64,
    /// Suggestion codes for the banner (`switch_to_optimized`, `coarser_pitch`, `lower_playback_speed`, ...).
    pub suggestions: Vec<String>,
    /// Held entries in the last 60 s.
    pub held_entries_last_minute: u32,
    /// Whether a load Held resumes by itself after the release marks.
    pub resume_automatically: bool,
    /// "Resume now" override active until this time (ms since the Unix epoch).
    #[ts(type = "number | null")]
    pub override_until_unix_ms: Option<u64>,
    /// Whether the boards have received their first grant.
    pub first_grant_sent: bool,
}
