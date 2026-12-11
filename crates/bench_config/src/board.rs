//! `BoardDefinition` and its port map (spec 13.3, JSON form spec 06 6.6.1). Defined here rather than in
//! `bench_boards` because definition validation needs it and `bench_config` may not depend on `bench_boards`.
use bench_types::{BoardId, MachineId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Storage behind a board's SD card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "kind", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum SdBacking {
    /// A host folder.
    Folder,
    /// A FAT32 image file.
    Image {
        /// Image size, MiB.
        size_mib: u32,
    },
}

/// One host TCP port redirected into the board's user-space network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct PortRedirect {
    /// `http` or `ws`.
    pub name: String,
    /// Host port.
    pub host_port: u16,
    /// Port inside the board's network.
    pub guest_port: u16,
}

/// Host address and redirects of one board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct PortMap {
    /// Bind address (`127.0.0.1` by default; another address is an explicit opt-in).
    pub bind: String,
    /// Redirects (default two entries, `http` and `ws`).
    pub redirects: Vec<PortRedirect>,
}

/// One emulated board, stored as `fleet/<board_id>/board.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct BoardDefinition {
    /// `board0` .. `board255`.
    pub board_id: BoardId,
    /// The machine this board drives.
    pub machine_id: MachineId,
    /// Display name.
    pub name: String,
    /// SD card storage.
    pub sd: SdBacking,
    /// Port redirects.
    pub ports: PortMap,
    /// MAC address, persisted on first start when `None`.
    #[serde(default)]
    pub mac: Option<String>,
    /// Start with the main process.
    #[serde(default)]
    pub autostart: bool,
}

/// What the main process sends a simulator in `ConfigureSim::definition_json` (plan 03 step 3.11): the machine
/// definition and the boards that drive it. Serialized as JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SimulatorSetup {
    /// The machine.
    pub definition: crate::MachineDefinition,
    /// Library revision, when the definition was selected from the library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_revision: Option<u64>,
    /// Its boards (each names the machine).
    pub boards: Vec<BoardDefinition>,
}

impl BoardDefinition {
    /// The `fleet/boardN/board.toml` text (spec 13.4).
    ///
    /// # Errors
    /// The serializer's message.
    pub fn to_toml(&self) -> Result<String, String> {
        toml::to_string(self).map_err(|e| e.to_string())
    }

    /// Parses a `board.toml`.
    ///
    /// # Errors
    /// The parser's message.
    pub fn from_toml(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }
}

impl SimulatorSetup {
    /// JSON text for `ConfigureSim::definition_json`.
    ///
    /// # Errors
    /// The serializer's message (not expected for valid definitions).
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|e| e.to_string())
    }

    /// Parses `ConfigureSim::definition_json`; `Ok(None)` for the empty text of a simulator without a machine.
    ///
    /// # Errors
    /// The parser's message.
    pub fn from_json(text: &str) -> Result<Option<Self>, String> {
        if text.trim().is_empty() {
            return Ok(None);
        }
        serde_json::from_str(text).map(Some).map_err(|e| e.to_string())
    }
}
