//! What the workpiece host reports: journal change batches, epoch, version and the snapshot summary.
use super::{WorkpieceHost, CHECKSUM_EVERY, MAX_JOURNAL_BATCH_BYTES};
use crate::change_entries::reset_entry;
use bench_types::resolution::ResolutionMode;
use bench_types::workpiece::{WorkpieceChangeEntry, WorkpieceSummary};
use std::time::Instant;

impl WorkpieceHost {
    /// Takes the change entries gathered since the last call, with the workpiece id and epoch.
    pub fn drain_changes(&mut self) -> Option<(String, u32, Vec<WorkpieceChangeEntry>)> {
        if self.changes.is_empty() {
            return None;
        }
        let active = self.workpiece.as_ref()?;
        let mut changes = std::mem::take(&mut self.changes);
        let bytes: usize = changes
            .iter()
            .map(|change| {
                64 + change.source.len()
                    + change.kind.len()
                    + change.tiles.iter().map(|id| id.len() + 4).sum::<usize>()
            })
            .sum();
        if bytes >= MAX_JOURNAL_BATCH_BYTES {
            changes = vec![reset_entry(active.wp.version(), self.sim_time.0)];
        }
        Some((active.request.id.clone(), self.epoch, changes))
    }

    /// Store epoch: changes whenever clients must drop their caches.
    #[must_use]
    pub fn epoch(&self) -> u32 {
        self.epoch
    }

    /// Current workpiece version (0 without a workpiece).
    #[must_use]
    pub fn version(&self) -> u64 {
        self.workpiece.as_ref().map_or(0, |a| a.wp.version())
    }

    /// Workpiece description for snapshots and the API. The volume comes from the edit reports; the checksum
    /// is recomputed when the workpiece went idle since the previous summary or at most every second.
    pub fn summary(&mut self, now: Instant) -> Option<WorkpieceSummary> {
        let epoch = self.epoch;
        let active = self.workpiece.as_mut()?;
        let version = active.wp.version();
        let (sum_version, _, at) = active.checksum;
        let idle = version == active.summarised;
        if sum_version != version && (idle || at.is_none_or(|t| now.duration_since(t) >= CHECKSUM_EVERY)) {
            active.checksum = (version, active.wp.checksum(), Some(now));
        }
        active.summarised = version;
        let wp = &active.wp;
        let config = wp.config();
        let stats = wp.stats();
        let mut notes = wp.notes().to_vec();
        if active.checksum.0 != version {
            notes.push(format!("checksum is of version {}", active.checksum.0));
        }
        Some(WorkpieceSummary {
            id: active.request.id.clone(),
            name: active.request.name.clone(),
            full_pitch_mm: config.full_pitch_mm,
            mode: match config.resolution_mode {
                ResolutionMode::Full => "full".into(),
                ResolutionMode::Optimized => "optimized".into(),
            },
            bounds_min_mm: config.bounds_min.to_array(),
            bounds_max_mm: config.bounds_max.to_array(),
            origin_in_machine_mm: active.request.origin_in_machine_mm,
            cell_edge_mm: config.full_pitch_mm * 256.0,
            tile_edge_nominal: 32,
            tile_count_allocated: stats.tiles,
            memory_bytes: stats.memory_bytes,
            materials_present: vec![active.request.material.clone()],
            epoch,
            version,
            volume_mm3: active.initial_volume_mm3 - active.removed_mm3 + active.added_mm3,
            removed_mm3: active.removed_mm3,
            added_mm3: Some(active.added_mm3),
            milling_removed_mm3: Some(active.milling.total_mm3),
            milling_tip_part_mm: active.milling.tip_part_mm,
            checksum: format!("{:016x}", active.checksum.1),
            frame: "part".into(),
            notes,
        })
    }
}
