//! The product's processes and what the first run still needs (spec 06 sections 6.4 and 6.7, spec 13 13.3).
use crate::firmware::FirmwareState;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// What a process is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum SupervisedProcessKind {
    /// The API server.
    Main,
    /// One board's firmware.
    Firmware,
    /// One machine's simulator.
    Simulator,
    /// The camera renderer.
    Renderer,
}

/// Where a process stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum SupervisedProcessState {
    /// Spawned, not answering yet.
    Starting,
    /// Running.
    Running,
    /// Being started again.
    Restarting,
    /// Not running.
    Stopped,
    /// Exited unexpectedly.
    Crashed,
    /// Given up on.
    Failed,
}

/// One supervised process.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct ProcessStatus {
    /// `main`, `fw_<board>` or `sim_<machine>`.
    pub process_id: String,
    /// Kind.
    pub kind: SupervisedProcessKind,
    /// Board id (firmware) or machine id (simulator).
    pub subject: Option<String>,
    /// State.
    pub state: SupervisedProcessState,
    /// Process id, while there is a process.
    pub pid: Option<u32>,
    /// `YYYY-MM-DD HH:mm:ss` (UTC), when known.
    pub started_at: Option<String>,
    /// Restarts since the main process started.
    pub restarts: u32,
    /// How the last one ended.
    pub last_exit: Option<String>,
    /// Resident memory.
    #[ts(type = "number")]
    pub rss_bytes: u64,
    /// Processor use over the last sample, in percent of one core.
    pub cpu_percent: f32,
}

/// The first thing still missing before a board runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum SetupStep {
    /// No usable firmware executable.
    BuildFirmware,
    /// No machine.
    CreateMachine,
    /// No board.
    CreateBoard,
    /// No board runs.
    StartBoard,
    /// Nothing is missing.
    None,
}

/// `GET /setup_status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct SetupStatus {
    /// There is no machine or no board.
    pub is_first_run: bool,
    /// Saved machines.
    pub machine_count: u32,
    /// Stored boards.
    pub board_count: u32,
    /// Firmware state.
    pub firmware_state: FirmwareState,
    /// Where the API listens.
    pub api_bind: String,
    /// The data folder, with the home folder written as `~`.
    pub data_dir_display: String,
    /// What to do next.
    pub next_step: SetupStep,
}

/// The first missing thing.
#[must_use]
pub fn next_step(firmware: FirmwareState, machines: u32, boards: u32, is_any_running: bool) -> SetupStep {
    if matches!(firmware, FirmwareState::Missing | FirmwareState::Mismatch) {
        SetupStep::BuildFirmware
    } else if machines == 0 {
        SetupStep::CreateMachine
    } else if boards == 0 {
        SetupStep::CreateBoard
    } else if !is_any_running {
        SetupStep::StartBoard
    } else {
        SetupStep::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_step_is_the_first_missing_thing() {
        use FirmwareState::{Mismatch, Missing, Ok, UnpinnedAllowed};
        let table = [
            (Missing, 1, 1, true, SetupStep::BuildFirmware),
            (Mismatch, 0, 0, false, SetupStep::BuildFirmware),
            (Ok, 0, 3, false, SetupStep::CreateMachine),
            (Ok, 1, 0, false, SetupStep::CreateBoard),
            (UnpinnedAllowed, 1, 1, false, SetupStep::StartBoard),
            (Ok, 1, 1, true, SetupStep::None),
        ];
        for (firmware, machines, boards, running, expected) in table {
            assert_eq!(next_step(firmware, machines, boards, running), expected);
        }
    }
}
