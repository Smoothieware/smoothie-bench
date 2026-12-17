//! Firmware build record and the read-only view of `firmware.lock` (plan 13 AB-04).
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// One pinned git input of `firmware.lock`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct LockedRepo {
    /// Clone URL.
    pub url: String,
    /// Pinned commit.
    pub commit: String,
    /// Digest of the staged firmware file inventory (`manifest.json` of the staging tools); only the SmoothieV2 pin has one.
    #[serde(default)]
    pub staged_inventory_sha256: String,
}

/// Digests of the repository inputs the firmware build reads besides the pinned clones.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct LockInputs {
    /// Digest of `firmware/closure.txt`.
    #[serde(default)]
    pub closure_sha256: String,
    /// Digest of `firmware/recipe/build.sh` followed by `firmware/host/Makefile.v2`.
    #[serde(default)]
    pub recipe_sha256: String,
    /// Digest of `firmware/provenance.json`.
    #[serde(default)]
    pub copied_sha256: String,
}

/// The gate section: what the pinned inputs were last proven to build and boot as.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct LockGate {
    /// SHA-256 of the firmware binary built from the pinned inputs, empty when unproven.
    #[serde(default)]
    pub binary_sha256: String,
    /// Toolchain text recorded by the build.
    #[serde(default)]
    pub toolchain: String,
    /// What the boot check showed.
    #[serde(default)]
    pub boot_check: String,
}

/// View of `firmware.lock`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct FirmwareLock {
    /// Lock format version.
    pub format: u32,
    /// SmoothieV2 pin.
    pub smoothiev2: LockedRepo,
    /// FreeRTOS kernel pin.
    pub freertos_kernel: LockedRepo,
    /// Digests of the repository inputs.
    #[serde(default)]
    pub inputs: LockInputs,
    /// Gate result.
    #[serde(default)]
    pub gate: LockGate,
}

impl FirmwareLock {
    /// Parses `firmware.lock` text.
    ///
    /// # Errors
    /// Returns the TOML error text when the lock is malformed.
    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }
}

/// Record of one firmware build, written beside the binary as `build.json`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct BuildRecord {
    /// SmoothieV2 commit built.
    pub smoothiev2_commit: String,
    /// SHA-256 of the binary.
    pub binary_sha256: String,
    /// Toolchain text from the build job.
    pub toolchain: String,
    /// ni-build job id of the compile.
    pub job_id: String,
    /// Digest of the staged inventory the build compiled (empty in records written before it was recorded).
    #[serde(default)]
    pub staged_inventory_sha256: String,
}

/// State of the firmware executable (`GET /firmware`, spec 06 section 6.7).
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum FirmwareState {
    /// The executable matches the pin.
    Ok,
    /// No executable.
    Missing,
    /// The build record differs from the pin; boards refuse to start.
    Mismatch,
    /// It differs and `--allow-unpinned-firmware` accepts it.
    UnpinnedAllowed,
}

/// The build record as the API shows it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct FirmwareBuild {
    /// SmoothieV2 commit built.
    pub firmware_revision: String,
    /// Digest of the staged files that were compiled.
    pub input_fingerprint: String,
    /// Toolchain text.
    pub compiler: String,
    /// ni-build job of the compile.
    pub job_id: String,
}

/// The pinned revisions.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct FirmwarePin {
    /// Pinned SmoothieV2 commit.
    pub firmware_revision: String,
    /// Pinned FreeRTOS kernel commit.
    pub freertos_revision: String,
}

/// Answer of `GET /firmware`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct FirmwareView {
    /// State.
    pub state: FirmwareState,
    /// Path of the executable.
    pub executable_display: String,
    /// Record beside the executable.
    pub build_record: Option<FirmwareBuild>,
    /// Pin this bench was built from.
    pub lock: Option<FirmwarePin>,
    /// Whether record, executable and pin agree.
    pub matches_lock: bool,
    /// `--allow-unpinned-firmware`.
    pub is_unpinned_allowed: bool,
    /// What to do when the state is not `ok`.
    pub how_to_fix: Option<String>,
}

/// How a board is emulated (plan 31): the real firmware compiled for the host, step by step (`exact`), or the
/// bench's own Rust board that executes G-code itself and reports whole moves (`fast`).
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq, Hash, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum BoardEmulation {
    /// The real SmoothieV2 firmware process, steps and pins as the firmware produces them.
    #[default]
    Exact,
    /// The fast board: G-code executed by the bench, motion reported as whole planned moves.
    Fast,
}

impl BoardEmulation {
    /// The settings and API spelling (`exact` or `fast`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Fast => "fast",
        }
    }

    /// Parses `exact` or `fast`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "exact" => Some(Self::Exact),
            "fast" => Some(Self::Fast),
            _ => None,
        }
    }
}
