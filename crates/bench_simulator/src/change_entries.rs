//! Journal entry helpers for the workpiece host (plan 04 WP-33): the reset entry and the wire name of a
//! change kind.
use bench_types::workpiece::WorkpieceChangeEntry;
use bench_workpiece::journal::ChangeKind;

/// A user reset entry at `version` and simulated time `sim_time_us`.
pub(crate) fn reset_entry(version: u64, sim_time_us: u64) -> WorkpieceChangeEntry {
    WorkpieceChangeEntry {
        version,
        kind: "reset".into(),
        tiles: Vec::new(),
        source: "user".into(),
        sim_time_us,
    }
}

/// The wire name of a journal change kind.
pub(crate) fn kind_name(kind: &ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Edit => "edit",
        ChangeKind::Reset => "reset",
        ChangeKind::Refixture => "refixture",
        ChangeKind::LayerEdit => "layer_edit",
        ChangeKind::Rebuild => "rebuild",
        ChangeKind::PrecisionWindowChanged => "precision_window_change",
        ChangeKind::TileLevelChanged { .. } => "level_change",
    }
}
