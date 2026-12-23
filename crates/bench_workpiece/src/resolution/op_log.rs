//! The op log (spec 12 section 12.4, plan 12 AR-03): every edit of a workpiece in order, resolution
//! independent, with the box it can reach. Index 0 is the initial shape as a `Reset`.
//!
//! Ops live in chunks of [`CHUNK_OPS`]; a sealed chunk is an `Arc` so refine workers read a stable copy. When
//! the resident size passes `memory_cap_bytes`, the oldest sealed chunks are written to the spill directory as
//! JSON lines and read back on demand; when the spilled size passes `disk_cap_bytes`, the oldest chunk files
//! are deleted and `truncated_before` is set (`RES_LOG_TRUNCATED`): refinement of cells that need dropped ops
//! is refused, display continues.
//!
//! Assumed: entries keep the engine's `EditOp` (shared through `Arc`) instead of plan 12's packed 64-byte
//! record and payload arena, because the `EditOp` already is the resolution-independent description and the
//! oracle and engine must read the very same value.
use crate::error::WorkpieceError;
use crate::ops::EditOp;
use crate::types::Aabb;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Ops per chunk.
pub const CHUNK_OPS: usize = 4096;

pub use super::logged_op::{LoggedOp, LoggedOpKind};

/// Op log limits.
#[derive(Clone, Debug, PartialEq)]
pub struct OpLogConfig {
    /// Resident bytes before chunks spill.
    pub memory_cap_bytes: u64,
    /// Spilled bytes before the oldest chunks are dropped.
    pub disk_cap_bytes: u64,
    /// Where chunks spill (`None`: never spill; the memory cap then only drops when the disk cap is 0).
    pub spill_dir: Option<PathBuf>,
}

impl Default for OpLogConfig {
    fn default() -> Self {
        Self { memory_cap_bytes: 512 << 20, disk_cap_bytes: 8 << 30, spill_dir: None }
    }
}

#[derive(Debug)]
struct SpillFile(PathBuf);

impl Drop for SpillFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[derive(Clone, Debug)]
enum Slot {
    Resident { ops: Arc<Vec<LoggedOp>>, bytes: u64 },
    Spilled { file: Arc<SpillFile>, bytes: u64 },
    Dropped,
}

/// The log of one workpiece.
#[derive(Debug)]
pub struct OpLog {
    sealed: Vec<Slot>,
    open: Vec<LoggedOp>,
    open_bytes: u64,
    resident_bytes: u64,
    spilled_bytes: u64,
    truncated_before: Option<u64>,
    resets: Vec<u64>,
    cfg: OpLogConfig,
    name: String,
    cache: Mutex<Option<(usize, Arc<Vec<LoggedOp>>)>>,
}

/// Approximate heap bytes of one entry (fixed part plus the tool profile).
#[must_use]
pub fn entry_bytes(op: &EditOp) -> u64 {
    use crate::stamp::StampBody;
    let fixed = std::mem::size_of::<LoggedOp>() + std::mem::size_of::<EditOp>() + 16;
    let body = match op {
        EditOp::Subtract { sweep } | EditOp::Add { sweep, .. } => match &sweep.body {
            StampBody::Revolved { profile, .. } => profile.points.len() * 24,
            StampBody::OrientedBox { .. } | StampBody::Annulus { .. } => 0,
        },
        EditOp::LayerOp { layer } => layer.byte_estimate(),
        EditOp::SubtractBoxes { boxes } => boxes.len() * size_of::<Aabb>(),
        _ => 0,
    };
    (fixed + body) as u64
}

impl OpLog {
    /// An empty log; `name` names the spill files (`oplog-<name>-<chunk>.chunk`).
    #[must_use]
    pub fn new(name: &str, cfg: OpLogConfig) -> Self {
        Self {
            sealed: Vec::new(),
            open: Vec::with_capacity(64),
            open_bytes: 0,
            resident_bytes: 0,
            spilled_bytes: 0,
            truncated_before: None,
            resets: Vec::new(),
            cfg,
            name: name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect(),
            cache: Mutex::new(None),
        }
    }

    pub(crate) fn inspection_snapshot(&self, budget: usize) -> Option<Self> {
        let metadata = self.sealed.len() * size_of::<Slot>()
            + self.open.len() * size_of::<LoggedOp>()
            + self.resets.len() * size_of::<u64>();
        if metadata > budget {
            return None;
        }
        Some(Self {
            sealed: self.sealed.clone(),
            open: self.open.clone(),
            open_bytes: self.open_bytes,
            resident_bytes: self.resident_bytes,
            spilled_bytes: self.spilled_bytes,
            truncated_before: self.truncated_before,
            resets: self.resets.clone(),
            cfg: OpLogConfig::default(),
            name: String::new(),
            cache: Mutex::new(None),
        })
    }

    /// Changes the limits (applied at the next append).
    pub fn set_config(&mut self, cfg: OpLogConfig) {
        self.cfg = cfg;
    }

    /// Number of ops logged (the next index).
    #[must_use]
    pub fn len(&self) -> usize {
        self.sealed.len() * CHUNK_OPS + self.open.len()
    }

    /// Whether nothing is logged.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Appends an op; returns its index. `Err` only when a spill file cannot be written (the op is kept).
    pub fn append(
        &mut self,
        op: Arc<EditOp>,
        bbox: Option<Aabb>,
        sim_time_us: u64,
    ) -> Result<u64, WorkpieceError> {
        let index = self.len() as u64;
        let kind = LoggedOpKind::of(&op);
        if kind == LoggedOpKind::Reset {
            self.resets.push(index);
        }
        let bytes = entry_bytes(&op);
        self.open.push(LoggedOp { index, sim_time_us, kind, bbox, op });
        self.open_bytes += bytes;
        self.resident_bytes += bytes;
        if self.open.len() == CHUNK_OPS {
            let ops = Arc::new(std::mem::replace(&mut self.open, Vec::with_capacity(64)));
            self.sealed.push(Slot::Resident { ops, bytes: self.open_bytes });
            self.open_bytes = 0;
            self.enforce_caps()?;
        }
        Ok(index)
    }

    /// Index of the last `Reset` at or before `index`.
    #[must_use]
    pub fn last_reset_at_or_before(&self, index: u64) -> u64 {
        let k = self.resets.partition_point(|&r| r <= index);
        if k == 0 {
            0
        } else {
            self.resets[k - 1]
        }
    }

    /// Ops before this index were dropped.
    #[must_use]
    pub fn truncated_before(&self) -> Option<u64> {
        self.truncated_before
    }

    /// Resident bytes.
    #[must_use]
    pub fn resident_bytes(&self) -> u64 {
        self.resident_bytes
    }

    /// Spilled bytes.
    #[must_use]
    pub fn spilled_bytes(&self) -> u64 {
        self.spilled_bytes
    }

    /// Entry `index` (`None` when past the end or dropped).
    #[must_use]
    pub fn get(&self, index: u64) -> Option<LoggedOp> {
        let i = usize::try_from(index).ok()?;
        let (chunk, at) = (i / CHUNK_OPS, i % CHUNK_OPS);
        if chunk == self.sealed.len() {
            return self.open.get(at).cloned();
        }
        match self.sealed.get(chunk)? {
            Slot::Resident { ops, .. } => ops.get(at).cloned(),
            Slot::Spilled { file, .. } => self.spilled(chunk, &file.0).and_then(|ops| ops.get(at).cloned()),
            Slot::Dropped => None,
        }
    }

    /// The op of entry `index`.
    #[must_use]
    pub fn op(&self, index: u64) -> Option<Arc<EditOp>> {
        self.get(index).map(|e| e.op)
    }

    /// Entries `first..=last` that are still available, in order.
    pub fn range(&self, first: u64, last: u64) -> impl Iterator<Item = LoggedOp> + '_ {
        let len = self.len() as u64;
        (first..=last).take_while(move |&i| i < len).filter_map(move |i| self.get(i))
    }

    /// Every op in order (for `.sbwp` export and tests; reads spilled chunks).
    pub fn iter(&self) -> impl Iterator<Item = Arc<EditOp>> + '_ {
        (0..self.len() as u64).filter_map(move |i| self.op(i))
    }

    /// Every op, cloned (for tests and comparisons).
    #[must_use]
    pub fn to_vec(&self) -> Vec<EditOp> {
        self.iter().map(|op| (*op).clone()).collect()
    }

    fn spilled(&self, chunk: usize, path: &PathBuf) -> Option<Arc<Vec<LoggedOp>>> {
        let mut cache = self.cache.lock().ok()?;
        if let Some((held, ops)) = cache.as_ref() {
            if *held == chunk {
                return Some(ops.clone());
            }
        }
        let file = std::fs::File::open(path).ok()?;
        let ops: Vec<LoggedOp> = std::io::BufReader::new(file)
            .lines()
            .map_while(Result::ok)
            .filter_map(|line| serde_json::from_str(&line).ok())
            .collect();
        let ops = Arc::new(ops);
        *cache = Some((chunk, ops.clone()));
        Some(ops)
    }

    fn enforce_caps(&mut self) -> Result<(), WorkpieceError> {
        let Some(dir) = self.cfg.spill_dir.clone() else { return Ok(()) };
        let mut k = 0;
        while self.resident_bytes > self.cfg.memory_cap_bytes && k < self.sealed.len() {
            if let Slot::Resident { ops, bytes } = &self.sealed[k] {
                let path = dir.join(format!("oplog-{}-{k}.chunk", self.name));
                std::fs::create_dir_all(&dir)?;
                let mut file = std::io::BufWriter::new(std::fs::File::create(&path)?);
                for entry in ops.iter() {
                    serde_json::to_writer(&mut file, entry).map_err(|e| WorkpieceError::Io(e.to_string()))?;
                    file.write_all(b"\n")?;
                }
                file.flush()?;
                let bytes = *bytes;
                self.resident_bytes -= bytes;
                self.spilled_bytes += bytes;
                self.sealed[k] = Slot::Spilled { file: Arc::new(SpillFile(path)), bytes };
            }
            k += 1;
        }
        let mut k = 0;
        while self.spilled_bytes > self.cfg.disk_cap_bytes && k < self.sealed.len() {
            if let Slot::Spilled { bytes, .. } = &self.sealed[k] {
                self.spilled_bytes -= *bytes;
                self.sealed[k] = Slot::Dropped;
                self.truncated_before = Some(((k + 1) * CHUNK_OPS) as u64);
                if let Ok(mut cache) = self.cache.lock() {
                    *cache = None;
                }
            }
            k += 1;
        }
        Ok(())
    }

    /// Deletes this log's spill files (session close).
    pub fn remove_spill_files(&mut self) {
        for slot in &mut self.sealed {
            if matches!(slot, Slot::Spilled { .. }) {
                *slot = Slot::Dropped;
            }
        }
    }
}

impl Drop for OpLog {
    fn drop(&mut self) {
        self.remove_spill_files();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::InitialShape;
    use glam::DVec3;

    fn boxed(i: u64) -> Arc<EditOp> {
        let x = i as f64 * 0.001;
        Arc::new(EditOp::SubtractBox { min: DVec3::splat(x), max: DVec3::splat(x + 1.0) })
    }

    #[test]
    fn append_and_read_back_by_index_and_range() {
        let mut log = OpLog::new("t", OpLogConfig::default());
        log.append(Arc::new(EditOp::Reset { shape: InitialShape::Empty }), None, 0).expect("reset");
        for i in 1..10_000u64 {
            assert_eq!(log.append(boxed(i), None, i).expect("append"), i);
        }
        assert_eq!(log.len(), 10_000);
        assert_eq!(log.get(5000).expect("op").sim_time_us, 5000);
        let range: Vec<u64> = log.range(4090, 4100).map(|e| e.index).collect();
        assert_eq!(range, (4090..=4100).collect::<Vec<_>>());
        assert_eq!(log.last_reset_at_or_before(9999), 0);
        assert!(log.get(10_000).is_none());
    }

    #[test]
    fn spill_reads_back_and_truncation_drops_oldest() {
        let dir = std::env::temp_dir().join(format!("oplog-test-{}", std::process::id()));
        let cfg = OpLogConfig { memory_cap_bytes: 1, disk_cap_bytes: u64::MAX, spill_dir: Some(dir.clone()) };
        let mut log = OpLog::new("spill", cfg);
        for i in 0..(3 * CHUNK_OPS as u64 + 5) {
            log.append(boxed(i), None, i).expect("append");
        }
        assert!(log.spilled_bytes() > 0);
        assert_eq!(*log.op(17).expect("spilled op"), *boxed(17));
        let snapshot = log.inspection_snapshot(1 << 20).expect("bounded snapshot");
        let cfg = OpLogConfig { memory_cap_bytes: 1, disk_cap_bytes: 1, spill_dir: Some(dir.clone()) };
        log.set_config(cfg);
        for i in 0..CHUNK_OPS as u64 {
            log.append(boxed(i), None, i).expect("append");
        }
        assert!(log.truncated_before().is_some());
        assert!(log.get(0).is_none());
        drop(log);
        assert_eq!(*snapshot.op(17).expect("snapshot retains spilled op"), *boxed(17));
        assert_eq!(snapshot.len(), 3 * CHUNK_OPS + 5);
        drop(snapshot);
        let _ = std::fs::remove_dir(&dir);
    }
}
