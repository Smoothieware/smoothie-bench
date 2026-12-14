//! The state file beside a session journal (`checkpoint-state.sbpk`): the simulation as it was after the
//! journal item ending at a given byte, so that recovery replays only what follows. Layout: magic, format
//! version, bench version, definition hash, journal offset, state, CRC64 of all of it. Anything that does not
//! match makes recovery replay the whole journal.
use bench_workpiece::export::{crc64, write_atomic};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 4] = b"SBST";
const FORMAT: u32 = 1;
/// Builds of one version share the format; a different version replays the journal.
const BENCH_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(serde::Serialize, serde::Deserialize)]
struct Body {
    bench_version: String,
    definition_hash: u64,
    journal_next_offset: u64,
    state: Vec<u8>,
}

/// The state file of the journal at `journal`.
#[must_use]
pub fn state_path(journal: &Path) -> PathBuf {
    journal.with_file_name("checkpoint-state.sbpk")
}

/// The state file written before the current one, used when the current one cannot be.
#[must_use]
pub fn previous_path(journal: &Path) -> PathBuf {
    journal.with_file_name("checkpoint-state.prev.sbpk")
}

/// The hash that ties a state to the setup in force when it was taken.
#[must_use]
pub fn definition_hash(setup_json: &str) -> u64 {
    crc64(setup_json.as_bytes())
}

/// Replaces the state file atomically, keeping the one it replaces as [`previous_path`].
///
/// # Errors
/// The file could not be encoded or written.
pub fn write(journal: &Path, definition_hash: u64, offset: u64, state: Vec<u8>) -> std::io::Result<u64> {
    let body = Body {
        bench_version: BENCH_VERSION.to_owned(),
        definition_hash,
        journal_next_offset: offset,
        state,
    };
    let mut bytes = MAGIC.to_vec();
    bytes.extend_from_slice(&FORMAT.to_le_bytes());
    bytes.extend(postcard::to_stdvec(&body).map_err(std::io::Error::other)?);
    let crc = crc64(&bytes);
    bytes.extend_from_slice(&crc.to_le_bytes());
    match std::fs::rename(state_path(journal), previous_path(journal)) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    write_atomic(&state_path(journal), &bytes).map_err(std::io::Error::other)?;
    Ok(bytes.len() as u64)
}

/// A state file that passed its own checks.
#[derive(Debug)]
pub struct Saved {
    /// Journal bytes the state includes.
    pub journal_next_offset: u64,
    /// [`crate::run::Simulation::save_state`].
    pub state: Vec<u8>,
}

/// Reads the state file at `path`; `Ok(None)` when there is none.
///
/// # Errors
/// Why the file cannot be used.
pub fn read(path: &Path, definition_hash: u64) -> Result<Option<Saved>, &'static str> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("it could not be read"),
    };
    let (covered, crc) = bytes.split_last_chunk::<8>().ok_or("it is too short")?;
    if crc64(covered) != u64::from_le_bytes(*crc) {
        return Err("its checksum does not match");
    }
    let body = covered.strip_prefix(MAGIC).ok_or("it is not a state file")?;
    let body = body.strip_prefix(&FORMAT.to_le_bytes()).ok_or("it has another format version")?;
    let body: Body = postcard::from_bytes(body).map_err(|_| "it could not be decoded")?;
    if body.bench_version != BENCH_VERSION {
        return Err("another bench version wrote it");
    }
    if body.definition_hash != definition_hash {
        return Err("it belongs to another machine setup");
    }
    Ok(Some(Saved { journal_next_offset: body.journal_next_offset, state: body.state }))
}
