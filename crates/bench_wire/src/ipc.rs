//! Control messages between the main process and its children (spec 01 section 1.6.2): the `SBIP` envelope and
//! postcard bodies. Kind numbers are fixed in spec order so later additions never renumber; this file implements
//! the kinds M1 and M2 need (handshake, configure, attach/detach board, command and reply, snapshot, log, board
//! time, shutdown).
use bench_types::resolution::FlowCause;
use bench_types::snapshot::{CommandError, ControlCommand, Snapshot};
use bench_types::workpiece::WorkpieceChangeEntry;
use serde::{Deserialize, Serialize};
mod inspect;
mod part;
pub use inspect::{InspectBaselineReply, InspectQuery};
pub use part::{MainToRenderer, RendererToMain};

/// First four bytes of every message.
pub const MAGIC: [u8; 4] = *b"SBIP";
/// Envelope version. Version 6 adds camera phase timings to render replies.
pub const VERSION: u16 = 6;
/// Largest message the channel carries (`ipc.max_message_bytes` default).
pub const MAX_MESSAGE_BYTES: usize = 256 * 1024;
/// Envelope size: magic 4, version 2, kind 2, seq 8, request id 8.
pub const HEADER_SIZE: usize = 24;

/// What the `Hello` exchange compares: main and children come from the same workspace revision.
#[must_use]
pub fn build_id() -> String {
    format!("smoothie-bench {}", env!("CARGO_PKG_VERSION"))
}

/// Why a packet was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcError {
    /// Shorter than the envelope, or wrong magic.
    BadEnvelope,
    /// Envelope version other than [`VERSION`].
    BadVersion(u16),
    /// Kind not defined for this direction.
    UnknownKind(u16),
    /// Body does not decode (or the message is too large).
    BadBody(String),
}

impl std::fmt::Display for IpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadEnvelope => write!(f, "bad envelope"),
            Self::BadVersion(v) => write!(f, "unsupported envelope version {v}"),
            Self::UnknownKind(k) => write!(f, "unknown message kind {k}"),
            Self::BadBody(e) => write!(f, "bad body: {e}"),
        }
    }
}

impl std::error::Error for IpcError {}

/// Decoded envelope fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// Message kind (direction specific).
    pub kind: u16,
    /// Per-direction sequence number, strictly increasing.
    pub seq: u64,
    /// Request id (0 when not a request or reply).
    pub request_id: u64,
}

/// A message set of one direction.
pub trait Message: Sized {
    /// Kind number of this value.
    fn kind(&self) -> u16;
    /// Postcard body.
    ///
    /// # Errors
    /// Returns [`IpcError::BadBody`] when serialization fails.
    fn body(&self) -> Result<Vec<u8>, IpcError>;
    /// Builds the value from a kind and its body.
    ///
    /// # Errors
    /// Returns [`IpcError::UnknownKind`] or [`IpcError::BadBody`].
    fn from_parts(kind: u16, body: &[u8]) -> Result<Self, IpcError>;
}

/// Encodes one packet.
///
/// # Errors
/// Returns an error when the body cannot be encoded or the packet would exceed [`MAX_MESSAGE_BYTES`].
pub fn encode<M: Message>(seq: u64, request_id: u64, message: &M) -> Result<Vec<u8>, IpcError> {
    let body = message.body()?;
    if HEADER_SIZE + body.len() > MAX_MESSAGE_BYTES {
        return Err(IpcError::BadBody(format!(
            "message of {} bytes exceeds the cap",
            HEADER_SIZE + body.len()
        )));
    }
    let mut out = Vec::with_capacity(HEADER_SIZE + body.len());
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&message.kind().to_le_bytes());
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(&request_id.to_le_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

/// Decodes one packet.
///
/// # Errors
/// Returns the reason the packet is a protocol error.
pub fn decode<M: Message>(packet: &[u8]) -> Result<(Header, M), IpcError> {
    if packet.len() < HEADER_SIZE || packet[..4] != MAGIC {
        return Err(IpcError::BadEnvelope);
    }
    let version = u16::from_le_bytes([packet[4], packet[5]]);
    if version != VERSION {
        return Err(IpcError::BadVersion(version));
    }
    let header = Header {
        kind: u16::from_le_bytes([packet[6], packet[7]]),
        seq: u64::from_le_bytes(packet[8..16].try_into().unwrap_or([0; 8])),
        request_id: u64::from_le_bytes(packet[16..24].try_into().unwrap_or([0; 8])),
    };
    Ok((header, M::from_parts(header.kind, &packet[HEADER_SIZE..])?))
}

fn to_body<T: Serialize>(value: &T) -> Result<Vec<u8>, IpcError> {
    postcard::to_stdvec(value).map_err(|e| IpcError::BadBody(e.to_string()))
}

fn from_body<T: for<'a> Deserialize<'a>>(body: &[u8]) -> Result<T, IpcError> {
    postcard::from_bytes(body).map_err(|e| IpcError::BadBody(e.to_string()))
}

/// `Configure` body for a simulator (first message; resent when the definition changes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigureSim {
    /// Machine this simulator serves.
    pub machine_id: String,
    /// Process generation chosen by main (grows with each restart).
    pub generation: u32,
    /// Serialized `MachineDefinition` (JSON until the definition crate lands).
    pub definition_json: String,
    /// Folder for the simulator's own files.
    pub data_dir: String,
}

/// What a restarted simulator found of its previous life.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoverySummary {
    /// True when state was recovered from the previous run.
    pub recovered: bool,
}

/// Simulator `Hello` body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimHello {
    /// Process id.
    pub pid: u32,
    /// Build identity, compared with main's.
    pub build_id: String,
    /// Machine id (empty until `Configure`).
    pub machine_id: String,
    /// Generation from the last `Configure` (0 before).
    pub generation: u32,
    /// Recovery summary.
    pub recovery: RecoverySummary,
}

/// Ingest totals sampled from a live or recorded board generation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardStreamInput {
    /// Total decoded wire records.
    pub records: u64,
    /// Total events produced by the decoder.
    pub events: u64,
    /// Total packet bytes read.
    pub bytes: u64,
    /// Simulated time of the latest decoder event.
    pub last_record_sim_time_us: Option<u64>,
    /// Simulated time of the latest full-state record.
    pub last_full_state_sim_time_us: Option<u64>,
}

/// One board's line of a `BoardTime` message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardTimeEntry {
    /// Board id.
    pub board_id: String,
    /// Generation of the firmware process being read.
    pub board_generation: u32,
    /// Sample series within the simulator process, advanced on replay seek.
    pub stream_epoch: u64,
    /// Largest simulated time seen (microseconds).
    pub sim_time_us: u64,
    /// Limit of the last grant (microseconds).
    pub paced_limit_us: u64,
    /// Records read so far.
    pub records: u64,
    /// `DROPPED` records read so far.
    pub dropped: u64,
    /// Counters from the attached live or recorded ingest source.
    pub input: Option<BoardStreamInput>,
    /// Elapsed wall time at the sample, in microseconds since simulator startup.
    pub sampled_at_us: u64,
    /// Latest full-state event seen by the session model.
    pub last_applied_full_state_us: Option<u64>,
    /// Number of actuators declared by firmware.
    pub declared_actuators: u32,
    /// Number of named pins declared by firmware.
    pub declared_pins: u32,
}

/// Renderer `Hello` body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RendererHello {
    /// Process id.
    pub pid: u32,
    /// Build identity, compared with main's.
    pub build_id: String,
    /// Selected backend name (`gpu` or `software`).
    pub backend: String,
    /// Adapter name.
    pub adapter: String,
    /// True for a software backend.
    pub software: bool,
}

/// Tile store descriptors. The message carries, in order: the directory memfd when `directory`, the reader-slot
/// memfd when `slots`, then one memfd per entry of `segments` (at most 8 in all; more segments follow in further
/// `TileStore` messages with both flags false).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TileStoreAnnounce {
    /// Store id (new per simulator generation).
    pub store_id: u64,
    /// Workpiece epoch at the time of the announcement.
    pub workpiece_epoch: u32,
    /// A (new) directory descriptor comes first.
    pub directory: bool,
    /// The reader-slot descriptor follows.
    pub slots: bool,
    /// Indices of the segment descriptors that follow.
    pub segments: Vec<u16>,
}

/// Workpiece changes of one publish cycle (spec 01 1.6.2 `JournalBatch`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JournalBatch {
    /// Workpiece id.
    pub workpiece_id: String,
    /// Workpiece epoch.
    pub epoch: u32,
    /// Entries, oldest first.
    pub changes: Vec<WorkpieceChangeEntry>,
}

/// Reply to a `Command` (sent with the command's request id).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandReply {
    /// Command name.
    pub command: String,
    /// `Ok` or the typed refusal.
    pub result: Result<(), CommandError>,
}

/// A read-only request against the simulator's authoritative state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SimQuery {
    /// The tree of the machine definition currently loaded.
    KinematicTree,
    /// Completed tool motion in the supplied inclusive time range.
    ToolPath {
        /// First simulated microsecond.
        from_us: u64,
        /// Last simulated microsecond.
        to_us: u64,
        /// Maximum number of points returned.
        max_points: u16,
    },
    /// The full definition currently loaded, for the simulation view.
    MachineDefinition,
    /// Decoded record density and timeline markers.
    PlaybackDensity {
        /// Inclusive first simulated microsecond.
        from_us: u64,
        /// Inclusive last simulated microsecond.
        to_us: u64,
        /// Requested number of bins.
        bins: u16,
    },
    /// Current bench-driven input levels and sources.
    DrivenInputs,
    /// Probe transitions at or after the supplied index.
    ProbeResults {
        /// First index to include.
        since_index: u64,
    },
    /// New probe transitions and previously published rows with newer firmware evidence.
    ProbeUpdates {
        /// First new transition index to include.
        since_index: u64,
        /// Last firmware evidence revision received by the subscriber.
        after_revision: u64,
    },
    /// A page of retained electrical input changes following a revision.
    InputUpdates {
        /// Most recent revision received by the subscriber.
        after_revision: u64,
    },
    /// Read-only inspection of the stock or of executed motion (plan improve-6).
    Inspect(InspectQuery),
    /// Retained warning occurrences from the supplied cursor.
    WarningHistory {
        /// Previous simulator generation, if the consumer has a cursor.
        generation: Option<u32>,
        /// First occurrence index to include from that generation.
        from_index: u64,
    },
    /// Read-only inspection associated with one workshop client.
    InspectForClient {
        /// Client-local scheduling key; it grants no access.
        client: u32,
        /// Inspection operation to execute.
        query: InspectQuery,
    },
}

/// A page of input changes from one simulator generation and model instance.
#[derive(Debug, Serialize, Deserialize)]
pub struct InputUpdates {
    /// Simulator process generation.
    pub generation: u32,
    /// Input history epoch within that process.
    pub epoch: u64,
    /// Revisions evicted before the first returned change.
    pub dropped: u64,
    /// Retained changes in revision order.
    pub items: Vec<Vec<bench_types::api::DrivenInput>>,
}

/// A consistent probe subscription cursor and its associated rows.
#[derive(Debug, Serialize, Deserialize)]
pub struct ProbeUpdates {
    /// Exclusive upper bound of the probe result indices.
    pub next_index: u64,
    /// Most recent firmware evidence revision included in this response.
    pub evidence_revision: u64,
    /// New and revised rows, in ascending index order.
    pub items: Vec<bench_types::api::ProbeResult>,
}

/// Maximum bytes in an out-of-line query response.
pub const MAX_QUERY_BYTES: usize = 8 * 1024 * 1024;

/// Transport used for a JSON query result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueryData {
    /// JSON in the control packet.
    Inline(String),
    /// JSON in one file descriptor attached to the packet.
    File {
        /// Exact byte length.
        bytes: u32,
    },
}

/// A query result encoded as JSON for its HTTP consumer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryReply {
    /// JSON text or a typed refusal.
    pub result: Result<QueryData, CommandError>,
}

/// Main to simulator. Kinds follow spec 01 order: Configure 1, AttachBoard 2, DetachBoard 3, Command 4,
/// Query 5, Quiesce 6, Shutdown 9.
#[derive(Debug, Clone, PartialEq)]
pub enum MainToSim {
    /// First message.
    Configure(ConfigureSim),
    /// Start reading a board; a descriptor (the record-channel end) travels with the message.
    AttachBoard {
        /// Board id.
        board_id: String,
        /// Firmware generation (a new one means the firmware restarted).
        board_generation: u32,
        /// Compatibility errors from the files the firmware booted with.
        boot_errors: Vec<String>,
    },
    /// Stop reading a board.
    DetachBoard {
        /// Board id.
        board_id: String,
    },
    /// A session command; answered by `CommandReply` with the same request id.
    Command(ControlCommand),
    /// Read-only query, answered by `QueryReply` with the same request id.
    Query(SimQuery),
    /// Cancel an abandoned stock inspection request.
    CancelInspection {
        /// The request whose caller disconnected or timed out.
        request_id: u64,
    },
    /// Freeze the clock for shutdown without saving an operator pause in the recovery journal.
    Quiesce,
    /// Orderly exit.
    Shutdown {
        /// Time the simulator has before it is killed.
        deadline_ms: u32,
    },
}

/// Cumulative metric samples since this simulator process started.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SimulatorMetrics {
    /// Decoded wire records by board slot.
    pub records: Vec<(u8, u64)>,
    /// Recorded losses by board slot.
    pub dropped: Vec<(u8, u64)>,
    /// Actual wall-clock time held by cause, in milliseconds.
    pub held_ms: Vec<(FlowCause, u64)>,
}

/// Simulator to main. Kinds: Hello 1, TileStore 2, Snapshot 4, JournalBatch 5, BoardTime 6, CommandReply 7 (the
/// original query reply slot), QueryReply 8, Log 9, Exiting 10, Metrics 11.
#[derive(Debug, Clone, PartialEq)]
pub enum SimToMain {
    /// Handshake.
    Hello(SimHello),
    /// Latest machine snapshot (sent without blocking; a full socket drops it, the next one replaces it).
    Snapshot(Box<Snapshot>),
    /// Answer to a `Command`.
    CommandReply(CommandReply),
    /// Answer to a `Query`.
    QueryReply(QueryReply),
    /// A log event, as its JSON text (postcard cannot carry the adjacently tagged `LogEvent`).
    Log(String),
    /// Per-board progress.
    BoardTime(Vec<BoardTimeEntry>),
    /// Latest cumulative metrics, sent without waiting for main.
    Metrics(SimulatorMetrics),
    /// Tile store descriptors (spec 01 1.6.2 `TileStore` and `SegmentAdded`, one message kind).
    TileStore(TileStoreAnnounce),
    /// Workpiece change entries of one publish cycle, sent after the tiles are in the store.
    JournalBatch(JournalBatch),
    /// Sent before a clean exit.
    Exiting {
        /// Reason text.
        reason: String,
    },
}

/// A submitted camera job, encoded as JSON in the first sealed descriptor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderInput {
    /// Server data directory for the machine's authored meshes, tools and materials.
    pub data_dir: std::path::PathBuf,
    /// Mounted tool, when its pose is valid.
    pub tool: Option<bench_types::snapshot::ToolView>,
    /// Complete definition associated with the published machine snapshot.
    pub definition: String,
    /// Optional unsaved or overridden camera definition.
    pub camera: Option<String>,
    /// Camera-relative translation in millimetres and XYZ intrinsic rotation in degrees.
    pub camera_offset: Option<[[f64; 3]; 2]>,
    /// Request-local sRGB material colours indexed by material ID.
    #[serde(default)]
    pub material_colors: std::collections::BTreeMap<u8, [u8; 3]>,
    /// Publication time used to seed deterministic sensor noise.
    pub sim_time_us: u64,
    /// Joint values at the selected snapshot.
    pub joint_values: Vec<f64>,
    /// Workpiece description when one is present.
    pub workpiece: Option<bench_types::workpiece::WorkpieceSummary>,
    /// One or more attachment names.
    pub outputs: Vec<String>,
    /// Requested JPEG quality.
    pub quality: u8,
    /// Depth image mapping in millimetres.
    pub depth_range_mm: Option<[f32; 2]>,
    /// Request the full source pitch throughout the camera's frustum.
    pub full_resolution: bool,
    /// Target projected ray pitch in pixels.
    pub target_pixels: f64,
}

/// Metadata for the attachments in the single reply descriptor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderOutput {
    /// End-exclusive offsets in request order.
    pub ends: Vec<u64>,
    /// Renderer backend.
    pub backend: String,
    /// Elapsed rendering and encoding time in milliseconds.
    pub milliseconds: u64,
    /// Renderer-side phases for diagnosis. Excludes transport, queue wait and HTTP response handling.
    pub timings: RenderTimings,
    /// Segmentation objects, if requested.
    pub labels: Vec<(u32, String)>,
    /// Camera frustum in the part frame for the simulator's refinement planner.
    pub view: Option<RenderView>,
    /// Workpiece metadata, if stock was rendered.
    pub workpiece: Option<RenderWorkpiece>,
}

/// Renderer-side elapsed microseconds measured with the process's monotonic clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderTimings {
    /// Read the request, load its definition and resolve poses.
    pub prepare_us: u64,
    /// Scan/copy stock records and prepare their meshes.
    pub tiles_us: u64,
    /// Prepare render resources, submit Vulkan work and read back pixels.
    pub raster_and_readback_us: u64,
    /// Encode attachments and prepare the metadata.
    pub encode_us: u64,
    /// Write and seal the attachment descriptor.
    pub seal_us: u64,
}

/// Camera frustum in part coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderView {
    /// Camera position in millimetres.
    pub position: [f64; 3],
    /// A target along the optical axis, millimetres.
    pub target: [f64; 3],
    /// Unit image-up vector.
    pub up: [f64; 3],
    /// Vertical field of view, in degrees.
    pub fov_deg: Option<f64>,
    /// Vertical span of an orthographic camera, in millimetres.
    pub height_mm: Option<f64>,
    /// Output dimensions in pixels.
    pub size: [u32; 2],
}

/// Tile phase metadata for a rendered workpiece.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderWorkpiece {
    /// Workpiece epoch.
    pub epoch: u32,
    /// Minimum and maximum source versions.
    pub versions: [u64; 2],
    /// Publication was unchanged across tile copy.
    pub stable: bool,
    /// Minimum and maximum source levels.
    pub levels: [i8; 2],
    /// Surface extraction level.
    pub mesh_level: i8,
    /// Visible tiles and the contour met the requested projected pitch.
    pub resolution_complete: bool,
    /// Bounds of stock cells intersecting the frustum, in millimetres in the part frame.
    pub visible_bounds_mm: Option<[[f64; 3]; 2]>,
    /// Private tile cache hits.
    pub tile_cache_hits: u64,
    /// Bytes copied from the shared store for the request.
    pub tile_bytes_copied: u64,
    /// A matching cached workpiece contour supplied the geometry.
    pub mesh_cache_hit: bool,
}

#[cfg(test)]
mod tests;
