//! Which board files changed on disk (spec 08 8.14). The card folder is read, not watched: a poll sees bench
//! writes, hand edits and uploads through the firmware alike.
use bench_config::smoothie::{read_board_files, BoardFolder};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// `(file name, sha256 of its bytes)` for the two files the checker reads; `None`: absent or unreadable.
pub type FileHashes = [(&'static str, Option<[u8; 32]>); 2];

/// The hashes on disk now.
#[must_use]
pub fn hashes(folder: &BoardFolder) -> FileHashes {
    let files = read_board_files(folder);
    [
        ("config.ini", files.config.document().map(|d| d.source_hash)),
        ("simulation.ini", files.simulation.document().map(|d| d.source_hash)),
    ]
}

/// The files of `now` that differ from `before`.
#[must_use]
pub fn changed(before: &FileHashes, now: &FileHashes) -> Vec<(&'static str, Option<[u8; 32]>)> {
    now.iter().zip(before).filter(|(now, before)| now.1 != before.1).map(|(now, _)| *now).collect()
}

/// What each board's files looked like at its last compatibility check.
#[derive(Default)]
pub struct CheckedFiles(Mutex<BTreeMap<u8, FileHashes>>);

impl CheckedFiles {
    /// Records `now` as checked and returns what changed since the previous check (nothing on the first).
    pub fn checked(&self, board: u8, now: FileHashes) -> Vec<&'static str> {
        let mut seen = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let before = seen.insert(board, now);
        before.map_or_else(Vec::new, |before| changed(&before, &now).into_iter().map(|(f, _)| f).collect())
    }

    /// Records the bench's own write, which the user does not need to be told about.
    pub fn accept(&self, board: u8, now: FileHashes) {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(board, now);
    }
}
