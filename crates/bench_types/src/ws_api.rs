//! WebSocket topics, messages and close codes (spec 06 section 6.21).
use crate::api::ApiErrorBody;
use crate::snapshot::{SessionState, Snapshot};
use crate::warning::SessionWarning;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A WebSocket subscription topic (M2 subset of spec 06 section 6.21.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Topic {
    /// Board status changes, at most 4 Hz.
    Boards,
    /// Console lines of one board.
    BoardLog {
        /// Board id.
        board_id: String,
    },
    /// Job progress, at most 4 Hz.
    Jobs,
    /// Process status changes, including the 2 s memory and processor samples.
    Processes,
    /// Revision changes of one workshop (the virtual workshop, plan 20), at most 4 Hz.
    Workshop {
        /// Workshop id (`default` for the first one).
        workshop_id: String,
    },
    /// Snapshots of a session.
    MachineState {
        /// Session id.
        session_id: String,
        /// Rate, at most 60 (default 30).
        #[serde(default)]
        hz: Option<f64>,
    },
    /// New warnings of a session.
    Warnings {
        /// Session id.
        session_id: String,
    },
    /// Electrical input states of a session.
    Inputs {
        /// Session id.
        session_id: String,
    },
    /// Probe contact and release results of a session.
    ProbeResults {
        /// Session id.
        session_id: String,
    },
    /// Session state transitions.
    SessionEvents {
        /// Session id.
        session_id: String,
    },
    /// Tile change entries of a workpiece (spec 06 6.15); with `since`, the retained entries after it first.
    WorkpieceChanges {
        /// Session id.
        session_id: String,
        /// Workpiece id.
        workpiece_id: String,
        /// Replay the journal after this version first.
        #[serde(default)]
        #[ts(type = "number | null")]
        since: Option<u64>,
    },
    /// Flow state and resolution statistics of a session, sent when they change (at most 4 Hz).
    Resolution {
        /// Session id.
        session_id: String,
    },
}

/// Client to server message (M2 subset of spec 06 section 6.21.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    /// First message.
    Hello {
        /// Client name.
        client: String,
        /// Must be 1.
        api_version: u32,
    },
    /// Subscribe to topics.
    Subscribe {
        /// Subscription id chosen by the client.
        id: String,
        /// Topics.
        topics: Vec<Topic>,
    },
    /// Drop a subscription.
    Unsubscribe {
        /// Subscription id.
        id: String,
    },
    /// Liveness check.
    Ping {
        /// Echoed in `pong`.
        t: f64,
    },
    /// What a viewer looks at (spec 12 section 12.7); stale `seq` values are dropped.
    ViewHint {
        /// Session id.
        session_id: String,
        /// The hint.
        hint: crate::resolution::ViewHint,
    },
}

/// Server to client message (M2 subset of spec 06 section 6.21.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    /// Answer to `hello`.
    Welcome {
        /// Connection id.
        connection_id: String,
        /// API version.
        api_version: u32,
        /// RFC 3339 UTC.
        server_time: String,
    },
    /// Answer to `subscribe`.
    Subscribed {
        /// Client id of the subscription.
        id: String,
        /// Server id of the subscription.
        subscription_id: String,
    },
    /// A snapshot.
    MachineState {
        /// Subscription.
        subscription_id: String,
        /// Per-subscription sequence; a gap means messages were dropped.
        #[ts(type = "number")]
        seq: u64,
        /// The snapshot.
        snapshot: Box<Snapshot>,
    },
    /// A new warning.
    Warning {
        /// Subscription.
        subscription_id: String,
        /// Sequence.
        #[ts(type = "number")]
        seq: u64,
        /// The warning.
        warning: SessionWarning,
    },
    /// A new set of electrical input states.
    InputState {
        /// Subscription.
        subscription_id: String,
        /// Per-subscription sequence.
        #[ts(type = "number")]
        seq: u64,
        /// Electrical input states.
        inputs: Vec<crate::api::DrivenInput>,
    },
    /// Input updates were evicted or their history was replaced.
    InputGap {
        /// Subscription.
        subscription_id: String,
        /// Per-subscription sequence.
        #[ts(type = "number")]
        seq: u64,
        /// Number of missed transitions, or null when the history was replaced.
        #[ts(type = "number | null")]
        dropped: Option<u64>,
    },
    /// A probe contact or release result.
    ProbeResult {
        /// Subscription.
        subscription_id: String,
        /// Per-subscription sequence.
        #[ts(type = "number")]
        seq: u64,
        /// Measurement.
        result: crate::api::ProbeResult,
    },
    /// A session state transition.
    SessionState {
        /// Subscription.
        subscription_id: String,
        /// Sequence.
        #[ts(type = "number")]
        seq: u64,
        /// Session id.
        session_id: String,
        /// New state.
        state: SessionState,
        /// A board restarted under the `ask` policy: answer with `reset` or `keep_workpiece`.
        #[serde(default)]
        is_answer_required: bool,
    },
    /// Change entries of a subscribed workpiece.
    WorkpieceChanges {
        /// Subscription.
        subscription_id: String,
        /// Per-subscription sequence.
        #[ts(type = "number")]
        seq: u64,
        /// Session id.
        session_id: String,
        /// Workpiece id.
        workpiece_id: String,
        /// Workpiece epoch (a change drops every cached tile).
        epoch: u32,
        /// Entries, oldest first.
        changes: Vec<crate::workpiece::WorkpieceChangeEntry>,
    },
    /// Flow state and resolution statistics of a subscribed session.
    Resolution {
        /// Subscription.
        subscription_id: String,
        /// Sequence.
        #[ts(type = "number")]
        seq: u64,
        /// Session id.
        session_id: String,
        /// Flow control state.
        flow: crate::resolution::FlowStatus,
        /// Resolution statistics (`None` without a workpiece).
        stats: Option<Box<crate::resolution::ResolutionStats>>,
    },
    /// A board's status changed.
    BoardStatus {
        /// Subscription.
        subscription_id: String,
        /// Sequence.
        #[ts(type = "number")]
        seq: u64,
        /// The board as `GET /boards/{id}` shows it.
        #[ts(type = "import(\"./BoardView\").BoardView")]
        board: serde_json::Value,
    },
    /// A workshop changed (`workshop` topic): read it again with `GET /workshops/{id}`.
    WorkshopChanged {
        /// Subscription.
        subscription_id: String,
        /// Sequence.
        #[ts(type = "number")]
        seq: u64,
        /// Workshop id.
        workshop_id: String,
        /// Its revision now.
        #[ts(type = "number")]
        revision: u64,
    },
    /// One process as `GET /processes` shows it (`processes` topic).
    ProcessStatus {
        /// Subscription.
        subscription_id: String,
        /// Sequence.
        #[ts(type = "number")]
        seq: u64,
        /// The process.
        process: Box<crate::processes::ProcessStatus>,
    },
    /// A file on a board's card changed on disk (`boards` topic).
    BoardFilesChanged {
        /// Subscription.
        subscription_id: String,
        /// Sequence.
        #[ts(type = "number")]
        seq: u64,
        /// Board id.
        board_id: String,
        /// `config.ini` or `simulation.ini`.
        file: String,
        /// `sha256:<hex>`; `None` when the file is gone.
        hash: Option<String>,
        /// The running firmware started with other files.
        restart_pending: bool,
    },
    /// The compatibility report of a machine is out of date (`boards` topic).
    CompatibilityUpdated {
        /// Subscription.
        subscription_id: String,
        /// Sequence.
        #[ts(type = "number")]
        seq: u64,
        /// Machine id.
        machine_id: String,
    },
    /// New console lines of a board.
    BoardLog {
        /// Subscription.
        subscription_id: String,
        /// Sequence.
        #[ts(type = "number")]
        seq: u64,
        /// Board id.
        board_id: String,
        /// Lines, oldest first.
        #[ts(type = "Array<import(\"./FirmwareLogLine\").FirmwareLogLine>")]
        lines: serde_json::Value,
        /// Lines before this one are no longer kept.
        #[ts(type = "number | null")]
        dropped_before_seq: Option<u64>,
    },
    /// A job changed.
    JobProgress {
        /// Subscription.
        subscription_id: String,
        /// Sequence.
        #[ts(type = "number")]
        seq: u64,
        /// The job.
        job: Box<crate::resolution::JobView>,
    },
    /// An error.
    Error {
        /// Client message id, when known.
        id: Option<String>,
        /// The error.
        error: ApiErrorBody,
    },
    /// Answer to `ping`.
    Pong {
        /// Echo.
        t: f64,
    },
}

/// WebSocket close codes (spec 06 section 6.21.6).
pub mod close_code {
    /// No `hello` within 5 s.
    pub const HELLO_TIMEOUT: u16 = 4000;
    /// Unparsable or unexpected message.
    pub const BAD_MESSAGE: u16 = 4001;
    /// `hello.api_version` is not 1.
    pub const UNSUPPORTED_API_VERSION: u16 = 4002;
    /// Outbound queue stayed full.
    pub const SLOW_CONSUMER: u16 = 4008;
    /// More than 64 subscriptions.
    pub const TOO_MANY_SUBSCRIPTIONS: u16 = 4009;
}
