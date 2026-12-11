//! Crash journal of a machine session (spec 01 1.10, plan 04 WP-36, M3 subset): every input the simulation
//! applies (configure, attach, detach, event batches, idle turns, motion flushes, commands) is appended to
//! `<data_dir>/journals/<machine>/session.sbsj` **before** it is applied (`write(2)`, no `fsync`: survives a
//! simulator crash, not a machine crash). A restarted simulator replays the journal through the same code
//! with grants suppressed, which rebuilds the machine and the workpiece bit for bit (the edits are
//! deterministic), then continues.
//!
//! M3 has no checkpoints: recovery replays from the start of the session (spec PG18, recovery time, is not
//! measured). File: magic `SBSJ`, `u16` version, then frames of `u32` length, `u32` CRC-32 and a postcard
//! [`JournalItem`]. A torn last frame (crash mid-write) ends the replay; anything after it is cut off.
use bench_ingest::event::BenchEvent;
use bench_types::snapshot::{ControlCommand, Snapshot};
use bench_types::Warning;
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 4] = b"SBSJ";
const VERSION: u16 = 1;
const HEADER: usize = 6;
/// Largest frame accepted when reading (a longer length is corruption).
const MAX_FRAME: usize = 64 << 20;

/// One applied input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum JournalItem {
    /// `Configure` with its definition.
    Configure {
        /// Machine id.
        machine_id: String,
        /// Definition JSON.
        definition_json: String,
    },
    /// A board was attached.
    Attach {
        /// Board id.
        board_id: String,
        /// Record generation.
        generation: u32,
    },
    /// A board was detached.
    Detach {
        /// Board id.
        board_id: String,
    },
    /// A batch of decoded records.
    Events(Vec<BenchEvent>),
    /// A board's record generation started (pipeline `Generation` item without an end).
    Generation {
        /// Pipeline slot.
        board: u8,
        /// New generation.
        generation: u32,
    },
    /// A pipeline warning.
    Warning(Warning),
    /// The record source was empty (declarations complete).
    Idle,
    /// The open motion segment was closed (end of a replayed recording).
    Flush,
    /// A session command.
    Command(ControlCommand),
    /// A hold transition observed using the live simulator monotonic clock.
    Hold(bench_ingest::sbrec::HoldUpdate),
}

/// An open journal file being appended to.
#[derive(Debug)]
pub struct SessionJournal {
    path: PathBuf,
    file: File,
    last_idle: bool,
    items: u64,
    last_periodic: std::time::Instant,
}

/// Seconds between periodic checkpoint files.
const PERIODIC_SECONDS: u64 = 10;

/// What a periodic checkpoint file records: the intact prefix a crash left and how far the session had got.
/// The state a restart resumes from is the separate file of [`crate::session_state`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeriodicCheckpoint {
    /// Journal length that was durable when the file was written.
    pub journal_next_offset: u64,
    /// Items appended through the writing handle.
    pub items: u64,
    /// Wall clock of the write, milliseconds since the Unix epoch.
    pub written_unix_ms: u64,
}

/// Periodic checkpoint file beside the journal. The name, extension and text format differ from
/// `checkpoint-final.sbck` so that no reader can take one for the clean-shutdown marker.
#[must_use]
pub fn periodic_path(journal: &Path) -> PathBuf {
    journal.with_file_name("checkpoint-periodic.sbpk")
}

/// Bytes of journal that were durable according to the periodic checkpoint but are missing now (a torn or
/// truncated file), or `None` when the intact prefix covers the checkpoint or no checkpoint exists.
#[must_use]
pub fn periodic_gap(journal: &Path, valid_len: u64) -> Option<u64> {
    read_periodic(journal)?.journal_next_offset.checked_sub(valid_len).filter(|lost| *lost > 0)
}

/// Reads the periodic checkpoint file of the journal at `journal`.
#[must_use]
pub fn read_periodic(journal: &Path) -> Option<PeriodicCheckpoint> {
    let text = std::fs::read_to_string(periodic_path(journal)).ok()?;
    let mut lines = text.lines();
    (lines.next()? == "SBPK 1").then_some(())?;
    let mut field =
        |name: &str| -> Option<u64> { lines.next()?.strip_prefix(name)?.strip_prefix('=')?.parse().ok() };
    Some(PeriodicCheckpoint {
        journal_next_offset: field("journal_next_offset")?,
        items: field("items")?,
        written_unix_ms: field("written_unix_ms")?,
    })
}

/// Path of the journal of `machine_id` under `data_dir`.
#[must_use]
pub fn journal_path(data_dir: &Path, machine_id: &str) -> PathBuf {
    data_dir.join("journals").join(machine_id).join("session.sbsj")
}

/// A durable recovery boundary for the current write-ahead journal format.
#[derive(Serialize, Deserialize)]
pub(crate) struct FinalCheckpoint {
    pub version: u16,
    pub journal_next_offset: u64,
    pub op_log_len: usize,
    pub snapshot: Snapshot,
}

/// The sidecar lives beside its record journal, including in replay sessions.
pub(crate) fn checkpoint_path(path: &Path) -> PathBuf {
    path.with_file_name("checkpoint-final.sbck")
}

pub(crate) fn read_checkpoint(path: &Path, valid_len: u64) -> Option<FinalCheckpoint> {
    let checkpoint: FinalCheckpoint =
        serde_json::from_slice(&std::fs::read(checkpoint_path(path)).ok()?).ok()?;
    (checkpoint.version == VERSION && checkpoint.journal_next_offset == valid_len).then_some(checkpoint)
}

/// Reads every intact item of the journal at `path` (empty when the file is missing or not a journal) and
/// the byte length of the intact part.
#[must_use]
pub fn read_items(path: &Path) -> (Vec<JournalItem>, u64) {
    let (items, _, valid_len) = read_items_with_ends(path);
    (items, valid_len)
}

/// [`read_items`], also giving the byte offset at which each item ends.
#[must_use]
pub fn read_items_with_ends(path: &Path) -> (Vec<JournalItem>, Vec<u64>, u64) {
    let mut data = Vec::new();
    if File::open(path).and_then(|mut f| f.read_to_end(&mut data)).is_err() || data.len() < HEADER {
        return (Vec::new(), Vec::new(), 0);
    }
    if &data[..4] != MAGIC || u16::from_le_bytes([data[4], data[5]]) != VERSION {
        return (Vec::new(), Vec::new(), 0);
    }
    let mut items = Vec::new();
    let mut ends = Vec::new();
    let mut at = HEADER;
    while let Some(frame) = data.get(at..at + 8) {
        let len = u32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]) as usize;
        let crc = u32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]]);
        let Some(body) = data.get(at + 8..at + 8 + len).filter(|_| len <= MAX_FRAME) else { break };
        if crc32fast::hash(body) != crc {
            break;
        }
        let Ok(item) = postcard::from_bytes::<JournalItem>(body) else { break };
        items.push(item);
        at += 8 + len;
        ends.push(at as u64);
    }
    (items, ends, at as u64)
}

impl SessionJournal {
    /// Opens the journal at `path` for appending after `valid_len` intact bytes (0 starts a new file).
    ///
    /// # Errors
    /// The folder or file could not be created, truncated or written.
    pub fn open(path: &Path, valid_len: u64) -> std::io::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = OpenOptions::new().create(true).read(true).write(true).truncate(false).open(path)?;
        if valid_len < HEADER as u64 {
            file.set_len(0)?;
            let mut header = Vec::with_capacity(HEADER);
            header.extend_from_slice(MAGIC);
            header.extend_from_slice(&VERSION.to_le_bytes());
            file.write_all(&header)?;
        } else {
            file.set_len(valid_len)?;
        }
        file = OpenOptions::new().append(true).open(path)?;
        Ok(Self {
            path: path.to_owned(),
            file,
            last_idle: false,
            items: 0,
            last_periodic: std::time::Instant::now(),
        })
    }

    /// Appends `item` (consecutive `Idle` items are written once: a second one changes nothing).
    ///
    /// # Errors
    /// The write failed.
    pub fn append(&mut self, item: &JournalItem) -> std::io::Result<()> {
        let idle = matches!(item, JournalItem::Idle);
        if idle && self.last_idle {
            return Ok(());
        }
        let body = postcard::to_stdvec(item).map_err(std::io::Error::other)?;
        let mut frame = Vec::with_capacity(8 + body.len());
        frame.extend_from_slice(&u32::try_from(body.len()).unwrap_or(u32::MAX).to_le_bytes());
        frame.extend_from_slice(&crc32fast::hash(&body).to_le_bytes());
        frame.extend_from_slice(&body);
        self.file.write_all(&frame)?;
        self.last_idle = idle;
        self.items += 1;
        if self.last_periodic.elapsed().as_secs() >= PERIODIC_SECONDS {
            // A failed periodic file must never fail the journal write it follows.
            let _ = self.write_periodic();
            self.last_periodic = std::time::Instant::now();
        }
        Ok(())
    }

    /// Makes the journal durable and writes the periodic checkpoint file atomically.
    ///
    /// # Errors
    /// The journal could not be synchronized or the file could not be written.
    pub fn write_periodic(&self) -> std::io::Result<()> {
        self.sync()?;
        let written = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX));
        let text = format!(
            "SBPK 1\njournal_next_offset={}\nitems={}\nwritten_unix_ms={written}\n",
            self.file.metadata()?.len(),
            self.items
        );
        let path = periodic_path(&self.path);
        let temp = path.with_extension("sbpk.new");
        std::fs::write(&temp, text)?;
        std::fs::rename(&temp, &path)
    }

    /// Makes the intact records durable at an orderly shutdown.
    ///
    /// # Errors
    /// The file could not be synchronized.
    pub fn sync(&self) -> std::io::Result<()> {
        self.file.sync_all()
    }

    /// Commits the final state only after the referenced journal position is durable.
    pub(crate) fn checkpoint(&self, snapshot: Snapshot, op_log_len: usize) -> std::io::Result<()> {
        self.sync()?;
        let checkpoint = FinalCheckpoint {
            version: VERSION,
            journal_next_offset: self.file.metadata()?.len(),
            op_log_len,
            snapshot,
        };
        let path = checkpoint_path(&self.path);
        let temp = path.with_extension("sbck.new");
        let commit = || -> std::io::Result<()> {
            let mut file = File::create(&temp)?;
            serde_json::to_writer(&mut file, &checkpoint).map_err(std::io::Error::other)?;
            file.sync_all()?;
            std::fs::rename(&temp, &path)?;
            File::open(path.parent().unwrap())?.sync_all()
        };
        let result = commit();
        if result.is_err() {
            let _ = std::fs::remove_file(temp);
        }
        result
    }

    /// Makes the appended items durable and returns the journal's length.
    ///
    /// # Errors
    /// The file could not be synchronized.
    pub fn durable_len(&self) -> std::io::Result<u64> {
        self.file.sync_data()?;
        Ok(self.file.metadata()?.len())
    }

    /// Items appended through this handle.
    #[must_use]
    pub fn items(&self) -> u64 {
        self.items
    }

    /// The file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
mod periodic_tests {
    use super::*;

    #[test]
    fn periodic_checkpoint_is_a_distinct_file_that_the_final_reader_ignores() {
        let dir = std::env::temp_dir().join(format!("sbpk-{}", std::process::id()));
        let path = dir.join("session.sbsj");
        let mut journal = SessionJournal::open(&path, 0).unwrap();
        journal.append(&JournalItem::Flush).unwrap();
        journal.write_periodic().unwrap();
        let found = read_periodic(&path).unwrap();
        assert_eq!(found.items, 1);
        assert_eq!(found.journal_next_offset, std::fs::metadata(&path).unwrap().len());
        assert_ne!(periodic_path(&path), checkpoint_path(&path));
        assert!(read_checkpoint(&path, found.journal_next_offset).is_none());
        assert_eq!(periodic_gap(&path, found.journal_next_offset), None);
        assert_eq!(periodic_gap(&path, found.journal_next_offset - 3), Some(3));
        let _ = std::fs::remove_dir_all(dir);
    }
}
