//! `GET /firmware` and the pin check before a board starts (spec 13 section 13.2): the build record beside the
//! executable against the `firmware.lock` this bench was built from.
use bench_types::firmware::{
    BuildRecord, FirmwareBuild, FirmwareLock, FirmwarePin, FirmwareState, FirmwareView,
};
use sha2::{Digest, Sha256};
use std::path::Path;

const LOCK: &str = include_str!("../../../firmware.lock");

fn matches(lock: &FirmwareLock, record: &BuildRecord, binary: &[u8]) -> bool {
    let digest = Sha256::digest(binary);
    let recorded = record.binary_sha256.as_bytes();
    let is_recorded_binary = digest
        .iter()
        .flat_map(|byte| [byte >> 4, byte & 0xf])
        .map(|nibble| b"0123456789abcdef"[usize::from(nibble)])
        .eq(recorded.iter().copied());
    is_recorded_binary
        && record.smoothiev2_commit == lock.smoothiev2.commit
        && record.staged_inventory_sha256 == lock.smoothiev2.staged_inventory_sha256
}

/// The pinned `SmoothieV2` commit (empty if the built-in lock file cannot be read).
#[must_use]
pub fn pinned_revision() -> String {
    FirmwareLock::parse(LOCK).map(|lock| lock.smoothiev2.commit).unwrap_or_default()
}

/// The state of the executable at `firmware`, whose build record is `build.json` in the same directory.
#[must_use]
pub fn firmware_status(firmware: &Path, is_unpinned_allowed: bool) -> FirmwareView {
    let lock = FirmwareLock::parse(LOCK).ok();
    let record: Option<BuildRecord> = std::fs::read_to_string(firmware.with_file_name("build.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());
    let binary = std::fs::read(firmware).ok();
    let matches_lock = match (&lock, &record, &binary) {
        (Some(lock), Some(record), Some(binary)) => matches(lock, record, binary),
        _ => false,
    };
    let state = match (&binary, matches_lock, is_unpinned_allowed) {
        (None, ..) => FirmwareState::Missing,
        (_, true, _) => FirmwareState::Ok,
        (_, false, true) => FirmwareState::UnpinnedAllowed,
        (_, false, false) => FirmwareState::Mismatch,
    };
    let how_to_fix =
        (state != FirmwareState::Ok).then(|| "run \"smoothie-bench-cli firmware-build\"".to_owned());
    FirmwareView {
        state,
        executable_display: firmware.display().to_string(),
        build_record: record.map(|r| FirmwareBuild {
            firmware_revision: r.smoothiev2_commit,
            input_fingerprint: format!("sha256:{}", r.staged_inventory_sha256),
            compiler: r.toolchain,
            job_id: r.job_id,
        }),
        lock: lock.map(|l| FirmwarePin {
            firmware_revision: l.smoothiev2.commit,
            freertos_revision: l.freertos_kernel.commit,
        }),
        matches_lock,
        is_unpinned_allowed,
        how_to_fix,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_and_an_unrecorded_executable() {
        let missing = firmware_status(Path::new("/nonexistent/firmware"), false);
        assert_eq!(missing.state, FirmwareState::Missing);
        assert!(missing.lock.is_some() && missing.how_to_fix.is_some());
        // This source file exists and has no build record beside it.
        let other = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"));
        assert_eq!(firmware_status(other, false).state, FirmwareState::Mismatch);
        assert_eq!(firmware_status(other, true).state, FirmwareState::UnpinnedAllowed);
    }
}
