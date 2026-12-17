//! The bodies of the board routes (spec 06 sections 6.6.1 to 6.6.3, spec 13 section 13.3).
use crate::board::{BoardDefinition, PortMap, SdBacking};
use bench_types::{BoardId, MachineId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Lifecycle state of a board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum BoardState {
    /// No firmware process.
    Stopped,
    /// Spawned, no hello yet.
    Starting,
    /// Running.
    Running,
    /// Stopping and starting again.
    Restarting,
    /// The firmware exited unexpectedly.
    Crashed,
    /// The crash limit was reached.
    Failed,
}

/// Run-time facts of a board.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct BoardStatus {
    /// Board.
    pub board_id: BoardId,
    /// State.
    pub state: BoardState,
    /// Firmware process.
    pub pid: Option<u32>,
    /// `YYYY-MM-DD HH:mm:ss` (UTC).
    pub started_at: Option<String>,
    /// Restarts since the main process started.
    pub restarts: u32,
    /// How the firmware last exited.
    pub last_exit: Option<String>,
    /// The ports in use, or those the next start uses.
    pub ports: PortMap,
    /// How the running board is emulated (plan 31); `None` while stopped.
    pub emulation: Option<bench_types::firmware::BoardEmulation>,
}

/// `GET /boards/{id}/network`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct BoardNetwork {
    /// The running firmware answered on its HTTP port.
    pub is_ready: bool,
}

/// One URL of a redirect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct BoardUrl {
    /// Redirect name.
    pub name: String,
    /// URL.
    pub url: String,
    /// Reachable from other computers.
    pub is_lan: bool,
}

/// What list and get return.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct BoardView {
    /// Stored definition.
    pub definition: BoardDefinition,
    /// Run-time facts.
    pub status: BoardStatus,
    /// One URL per redirect.
    pub urls: Vec<BoardUrl>,
    /// The bind address is not loopback.
    pub is_lan_exposed: bool,
    /// Live session that reads this board.
    pub session_id: Option<String>,
}

/// What a new card receives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum InitialFiles {
    /// `config.ini` and `simulation.ini` generated from the machine.
    #[default]
    Generate,
    /// An empty card (the first start generates the files).
    None,
}

/// Body of `POST /boards`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct CreateBoardRequest {
    /// `None`: the lowest free `boardN`.
    #[serde(default)]
    pub board_id: Option<BoardId>,
    /// Machine the board drives.
    pub machine_id: MachineId,
    /// Display name.
    pub name: String,
    /// Card storage (default: a folder).
    #[serde(default)]
    pub sd: Option<SdBacking>,
    /// `None`: the default ports of the board number.
    #[serde(default)]
    pub ports: Option<PortMap>,
    /// Start with the main process.
    #[serde(default)]
    pub autostart: bool,
    /// Card content.
    #[serde(default)]
    pub initial_files: InitialFiles,
    /// Opt-in for a bind address that is not loopback.
    #[serde(default)]
    pub acknowledge_lan_exposure: bool,
}

/// Why a port map cannot or should not be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum PortIssueCode {
    /// A process listens on the port.
    PortInUse,
    /// Another board's definition uses it.
    PortConflictBoard,
    /// It is the API port.
    PortConflictApi,
    /// Below 1024.
    PortPrivileged,
    /// Two redirects share a name or a port.
    DuplicateRedirectName,
    /// No local interface has the address.
    BindAddressUnavailable,
    /// Reachable from the network without authentication.
    BindNotLoopback,
    /// `http` or `ws` not forwarded to port 80.
    GuestPortUnusual,
}

/// How bad a port issue is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum PortSeverity {
    /// The map is refused.
    Error,
    /// Accepted.
    Warning,
}

/// One problem of a port map.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PortIssue {
    /// Redirect name (`None`: the bind address).
    pub redirect: Option<String>,
    /// Code.
    pub code: PortIssueCode,
    /// Severity.
    pub severity: PortSeverity,
    /// Explanation.
    pub message: String,
    /// Process holding the port, when readable.
    pub owner_pid: Option<u32>,
}

/// Body of `POST /boards/validate_ports`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct ValidatePortsRequest {
    /// The board whose own ports do not conflict.
    #[serde(default)]
    pub board_id: Option<BoardId>,
    /// The map to check.
    pub ports: PortMap,
}

/// Answer of `POST /boards/validate_ports`.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PortValidation {
    /// No error.
    pub is_ok: bool,
    /// Errors and warnings.
    pub issues: Vec<PortIssue>,
}

/// Body of `PUT /boards/{id}/ports`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct SetPortsRequest {
    /// The new map.
    pub ports: PortMap,
    /// Opt-in for a bind address that is not loopback.
    #[serde(default)]
    pub acknowledge_lan_exposure: bool,
}

/// One line of the firmware console.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct FirmwareLogLine {
    /// Position in the process's output.
    #[ts(type = "number")]
    pub seq: u64,
    /// RFC 3339 time.
    pub at: String,
    /// Always `stderr` (one terminal carries both streams).
    pub stream: String,
    /// Text.
    pub text: String,
    /// The line was cut at 4 KiB.
    pub is_truncated: bool,
}

/// Answer of `GET /boards/{id}/firmware_log`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct FirmwareLogPage {
    /// Lines, oldest first.
    pub items: Vec<FirmwareLogLine>,
    /// Lines before this one are no longer kept.
    #[ts(type = "number")]
    pub dropped_before_seq: u64,
}

/// Kind of an SD entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum SdEntryKind {
    /// A file.
    File,
    /// A folder.
    Directory,
}

/// One entry of an SD folder listing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct SdEntry {
    /// Name.
    pub name: String,
    /// Path from the card root.
    pub path: String,
    /// File or folder.
    pub kind: SdEntryKind,
    /// File size (0 for folders).
    #[ts(type = "number")]
    pub size_bytes: u64,
    /// RFC 3339 time of the last change.
    pub modified_at: String,
}

/// Body of `POST /boards/{id}/sd/directories`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct SdDirectoryRequest {
    /// Folder to create.
    pub path: String,
}

/// Answer of `GET /boards/{id}/sd/image`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct SdImageInfo {
    /// Folder or image.
    pub backing: SdBacking,
    /// Time the image was last written (image backing).
    pub last_writeback_at: Option<String>,
    /// A stopped board's working folder is newer than the image; the next start or download writes it back.
    pub is_recovery_pending: bool,
    /// Image size minus the files of the working folder rounded up to 4 KiB: an estimate.
    #[ts(type = "number | null")]
    pub free_bytes_estimate: Option<u64>,
}

/// Body of `POST /boards/{id}/sd/image`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct SdImageCreateRequest {
    /// Image size, MiB.
    pub size_mib: u32,
}

/// Body of `POST /boards/{id}/sd/image/extract`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct SdImageExtractRequest {
    /// Make the card folder-backed afterwards.
    pub switch_to_folder: bool,
}

/// JSON form of `POST /boards/{id}/sd/image/attach`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct SdImageAttachRequest {
    /// Image file under the data directory.
    pub data_path: String,
}
