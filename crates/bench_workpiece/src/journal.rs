//! Change journal (spec 04 4.22, plan 04 WP-17): a ring of `WorkpieceChange` entries naming the tiles each
//! version changed. The simulator keeps one to drive publication; the main process keeps a served copy fed by
//! `JournalBatch` messages. Reader half: no engine dependency.
use crate::types::TileId;
use bench_types::SimTime;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use ts_rs::TS;

/// Who caused a change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case", tag = "type", content = "id")]
pub enum ChangeSource {
    /// A machine process (`mill`, `extrude`, ...).
    Process(String),
    /// The user (UI or API).
    User,
    /// The resolution planner.
    Planner,
}

/// Kind of a change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum ChangeKind {
    /// An edit.
    Edit,
    /// Content replaced; clients drop their caches.
    Reset,
    /// Rigid transform of the part.
    Refixture,
    /// Laser layer edit.
    LayerEdit,
    /// Rebuilt from the op log.
    Rebuild,
    /// A sparse precision window changed the visible tile coverage.
    PrecisionWindowChanged,
    /// A cell changed level.
    TileLevelChanged {
        /// Cell x.
        cell_x: i32,
        /// Cell y.
        cell_y: i32,
        /// Cell z.
        cell_z: i32,
        /// Old level.
        from: i8,
        /// New level.
        to: i8,
    },
}

/// One journal entry (the API carries it as `WorkpieceChangeDto` with string tile ids).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkpieceChange {
    /// Workpiece version after this change.
    pub version: u64,
    /// Time of the edit.
    pub sim_time: SimTime,
    /// Kind.
    pub kind: ChangeKind,
    /// Cause.
    pub source: ChangeSource,
    /// Tiles whose content changed (sorted; empty for `Reset`).
    pub tiles: Vec<TileId>,
}

/// Result of `changes_since`.
#[derive(Clone, Debug, PartialEq)]
pub enum JournalRead {
    /// Entries newer than the asked version, oldest first.
    Changes(Vec<WorkpieceChange>),
    /// The asked version is older than the retained window.
    TooOld {
        /// Oldest version still answerable (`changes_since(oldest_available)` works).
        oldest_available: u64,
    },
    /// A reset happened after the asked version: drop caches and refetch the index.
    Reset {
        /// Version of the reset.
        version: u64,
    },
}

/// Result of `dirty_tiles_since`.
#[derive(Clone, Debug, PartialEq)]
pub enum DirtyRead {
    /// Deduplicated tiles with their latest version in the window, sorted by id.
    Tiles(Vec<(TileId, u64)>),
    /// The asked version is older than the retained window.
    TooOld {
        /// Oldest answerable version.
        oldest_available: u64,
    },
    /// A reset happened after the asked version.
    Reset {
        /// Version of the reset.
        version: u64,
    },
}

/// The ring of changes of one workpiece epoch.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChangeJournal {
    epoch: u32,
    entries: VecDeque<WorkpieceChange>,
    retention: usize,
    latest: u64,
    /// Versions `<= floor` cannot be answered (dropped from the ring).
    floor: u64,
}

impl ChangeJournal {
    /// An empty journal of `epoch` keeping `retention` entries (at least 1).
    #[must_use]
    pub fn new(epoch: u32, retention: u32) -> Self {
        Self { epoch, entries: VecDeque::new(), retention: retention.max(1) as usize, latest: 0, floor: 0 }
    }

    /// The epoch.
    #[must_use]
    pub fn epoch(&self) -> u32 {
        self.epoch
    }

    /// Latest version.
    #[must_use]
    pub fn latest_version(&self) -> u64 {
        self.latest
    }

    /// Time of the newest held entry (`SimTime::ZERO` when empty): the time of the last edit.
    pub fn latest_sim_time(&self) -> SimTime {
        self.entries.back().map_or(SimTime::ZERO, |e| e.sim_time)
    }

    /// Entries held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no entry is held.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Starts a new epoch: versions restart at 0 and the ring empties.
    pub fn new_epoch(&mut self, epoch: u32) {
        self.epoch = epoch;
        self.entries.clear();
        self.latest = 0;
        self.floor = 0;
    }

    /// Appends an entry (its version must exceed the latest; older ones are ignored, which makes replaying a
    /// batch twice harmless).
    pub fn push(&mut self, change: WorkpieceChange) {
        if change.version <= self.latest && !self.entries.is_empty() {
            return;
        }
        self.latest = change.version;
        self.entries.push_back(change);
        while self.entries.len() > self.retention {
            if let Some(dropped) = self.entries.pop_front() {
                self.floor = dropped.version;
            }
        }
    }

    fn check(&self, version: u64) -> Option<Result<usize, JournalRead>> {
        if version >= self.latest {
            return None;
        }
        if version < self.floor {
            return Some(Err(JournalRead::TooOld { oldest_available: self.floor }));
        }
        let start = self.entries.partition_point(|e| e.version <= version);
        if let Some(reset) = self.entries.iter().skip(start).rev().find(|e| e.kind == ChangeKind::Reset) {
            return Some(Err(JournalRead::Reset { version: reset.version }));
        }
        Some(Ok(start))
    }

    /// Entries newer than `version`.
    #[must_use]
    pub fn changes_since(&self, version: u64) -> JournalRead {
        match self.check(version) {
            None => JournalRead::Changes(Vec::new()),
            Some(Err(read)) => read,
            Some(Ok(start)) => JournalRead::Changes(self.entries.iter().skip(start).cloned().collect()),
        }
    }

    /// Deduplicated tiles changed after `version`, each with the latest version that touched it.
    #[must_use]
    pub fn dirty_tiles_since(&self, version: u64) -> DirtyRead {
        match self.check(version) {
            Some(Err(JournalRead::TooOld { oldest_available })) => DirtyRead::TooOld { oldest_available },
            Some(Err(JournalRead::Reset { version })) => DirtyRead::Reset { version },
            None | Some(Err(JournalRead::Changes(_))) => DirtyRead::Tiles(Vec::new()),
            Some(Ok(start)) => {
                let mut tiles = BTreeMap::new();
                for entry in self.entries.iter().skip(start) {
                    for tile in &entry.tiles {
                        tiles.insert(*tile, entry.version);
                    }
                }
                DirtyRead::Tiles(tiles.into_iter().collect())
            }
        }
    }
}
