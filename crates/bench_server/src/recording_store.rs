//! The recordings folder `<data_dir>/recordings` (spec 02 section 2.13.2, spec 06 section 6.17). Recordings are
//! only removed on request and never overwritten.
use bench_types::recording::{RecordingDetails, RecordingMarker, RecordingSummary};
use bench_wire::sbrec::{self, entry, Recording};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

const SUFFIX: &str = ".sbrec";
/// Longest recording id.
pub const MAX_ID: usize = 64;

/// Why a store operation failed.
#[derive(Debug)]
pub enum RecordingError {
    /// The id is not a safe file name.
    InvalidId(String),
    /// No such recording.
    NotFound(String),
    /// The target name is taken.
    Exists(String),
    /// The file is not a readable recording.
    Format(String),
    /// A file problem.
    Io(String),
}

/// Whether `id` can name a recording: letters, digits, `_`, `-`, `.`, not starting with a dot.
#[must_use]
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID
        && !id.starts_with('.')
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

type Cached = (u64, SystemTime, RecordingSummary);

/// The recordings of one data directory.
#[derive(Debug)]
pub struct RecordingStore {
    dir: PathBuf,
    /// Summaries by id, valid while the file's length and time are unchanged.
    cache: Mutex<BTreeMap<String, Cached>>,
}

fn failed(path: &Path, error: &io::Error) -> RecordingError {
    RecordingError::Io(format!("{}: {error}", path.display()))
}

fn summary_of(id: &str, bytes: u64, recording: &Recording) -> RecordingSummary {
    let mut records = 0;
    let mut times: BTreeMap<(u8, u32), (u64, u64)> = BTreeMap::new();
    for e in recording.entries.iter().filter(|e| e.kind == entry::FROM_FIRMWARE) {
        records += bench_wire::parse_records(&e.body).map_or(0, |r| r.len() as u64);
        if let Some(t) = sbrec::packet_time(&e.body) {
            let span = times.entry((e.board, e.generation)).or_insert((t, t));
            *span = (span.0.min(t), span.1.max(t));
        }
    }
    RecordingSummary {
        id: id.to_owned(),
        name: id.to_owned(),
        created_at: recording.meta.created.clone(),
        duration_us: times.values().map(|(first, last)| last - first).max().unwrap_or(0),
        records,
        bytes,
        machine_id: recording.meta.machine_id.clone(),
        machine_revision: recording.meta.machine_revision,
        board_ids: recording.meta.board_ids.clone(),
        is_truncated: recording.truncated,
        is_lossy: recording.lossy,
    }
}

impl RecordingStore {
    /// The store of `data_dir`.
    #[must_use]
    pub fn new(data_dir: &Path) -> Self {
        Self { dir: data_dir.join("recordings"), cache: Mutex::default() }
    }

    /// The folder, created when missing.
    ///
    /// # Errors
    /// [`RecordingError::Io`].
    pub fn folder(&self) -> Result<&Path, RecordingError> {
        std::fs::create_dir_all(&self.dir).map_err(|e| failed(&self.dir, &e))?;
        Ok(&self.dir)
    }

    /// The file of a valid id (existing or not).
    ///
    /// # Errors
    /// [`RecordingError::InvalidId`].
    pub fn path(&self, id: &str) -> Result<PathBuf, RecordingError> {
        if !is_valid_id(id) {
            return Err(RecordingError::InvalidId(id.to_owned()));
        }
        Ok(self.dir.join(format!("{id}{SUFFIX}")))
    }

    /// The file of an existing recording.
    ///
    /// # Errors
    /// [`RecordingError::NotFound`] or an invalid id.
    pub fn existing(&self, id: &str) -> Result<PathBuf, RecordingError> {
        let path = self.path(id)?;
        if path.is_file() {
            Ok(path)
        } else {
            Err(RecordingError::NotFound(id.to_owned()))
        }
    }

    /// Reads a whole recording.
    ///
    /// # Errors
    /// Not found, unreadable or not a recording.
    pub fn read(&self, id: &str) -> Result<Recording, RecordingError> {
        Self::read_file(&self.existing(id)?, id)
    }

    pub(crate) fn read_file(path: &Path, id: &str) -> Result<Recording, RecordingError> {
        let data = std::fs::read(path).map_err(|e| failed(path, &e))?;
        sbrec::parse(&data).map_err(|e| RecordingError::Format(format!("{id}: {e:?}")))
    }

    /// The summary of one recording.
    ///
    /// # Errors
    /// As [`RecordingStore::read`].
    pub fn summary(&self, id: &str) -> Result<RecordingSummary, RecordingError> {
        let path = self.existing(id)?;
        let meta = path.metadata().map_err(|e| failed(&path, &e))?;
        let key = (meta.len(), meta.modified().map_err(|e| failed(&path, &e))?);
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((len, time, summary)) = cache.get(id) {
            if (*len, *time) == key {
                return Ok(summary.clone());
            }
        }
        let summary = summary_of(id, key.0, &self.read(id)?);
        cache.insert(id.to_owned(), (key.0, key.1, summary.clone()));
        Ok(summary)
    }

    /// Every readable recording, newest first; unreadable files are skipped.
    ///
    /// # Errors
    /// The folder cannot be read.
    pub fn list(&self) -> Result<Vec<RecordingSummary>, RecordingError> {
        let files = std::fs::read_dir(self.folder()?).map_err(|e| failed(&self.dir, &e))?;
        let mut items: Vec<RecordingSummary> = files
            .filter_map(Result::ok)
            .filter_map(|f| f.file_name().to_str()?.strip_suffix(SUFFIX).map(str::to_owned))
            .filter_map(|id| self.summary(&id).ok())
            .collect();
        items.sort_by(|a, b| (&b.created_at, &b.id).cmp(&(&a.created_at, &a.id)));
        Ok(items)
    }

    /// Header, board files, definition and markers.
    ///
    /// # Errors
    /// As [`RecordingStore::read`].
    pub fn details(&self, id: &str) -> Result<RecordingDetails, RecordingError> {
        let summary = self.summary(id)?;
        let recording = self.read(id)?;
        let json = |body: &[u8]| serde_json::from_slice::<serde_json::Value>(body).ok();
        let generations = recording
            .entries
            .iter()
            .filter(|e| e.kind == entry::GENERATION_START)
            .filter_map(|e| json(&e.body))
            .collect();
        let markers = recording
            .entries
            .iter()
            .filter(|e| e.kind == entry::MARKER)
            .filter_map(|e| {
                let body = json(&e.body)?;
                let label = body.get("label")?.as_str()?.to_owned();
                let sim_time_us = body.get("sim_time_us").and_then(serde_json::Value::as_u64);
                Some(RecordingMarker { label, wall_offset_us: e.wall_offset_us, sim_time_us })
            })
            .collect();
        Ok(RecordingDetails {
            summary,
            bench_version: recording.meta.bench_version,
            note: recording.meta.note,
            definition: recording.meta.definition,
            generations,
            markers,
        })
    }

    /// Renames a recording without replacing another.
    ///
    /// # Errors
    /// Not found, invalid id, or the new name is taken.
    pub fn rename(&self, id: &str, new_id: &str) -> Result<(), RecordingError> {
        let from = self.existing(id)?;
        let to = self.path(new_id)?;
        self.adopt(&from, &to, new_id)
    }

    /// Moves a complete file to `to` without replacing an existing one.
    ///
    /// # Errors
    /// The name is taken or the move failed.
    pub fn adopt(&self, from: &Path, to: &Path, id: &str) -> Result<(), RecordingError> {
        // A hard link fails on an existing target, unlike a rename.
        std::fs::hard_link(from, to).map_err(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists {
                RecordingError::Exists(id.to_owned())
            } else {
                failed(to, &e)
            }
        })?;
        std::fs::remove_file(from).map_err(|e| failed(from, &e))
    }

    /// Deletes a recording.
    ///
    /// # Errors
    /// Not found or not removable.
    pub fn delete(&self, id: &str) -> Result<(), RecordingError> {
        let path = self.existing(id)?;
        std::fs::remove_file(&path).map_err(|e| failed(&path, &e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_cannot_leave_the_folder() {
        for bad in ["", "..", ".hidden", "a/b", "a\\b", "x y", &"a".repeat(65)] {
            assert!(!is_valid_id(bad), "{bad:?}");
        }
        assert!(is_valid_id("2026-11-28_10-00-00_mill.v2"));
    }
}
