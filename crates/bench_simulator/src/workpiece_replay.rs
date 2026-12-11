//! Rebuilds from the op log (plan 12 AR-15 resample, AR-16 export at a level) and the Full-mode volume
//! re-measure: ops are lattice independent, so a replay is exact at any pitch and level.
use bench_types::snapshot::CommandError;
use bench_types::SimTime;
use bench_workpiece::journal::ChangeSource;
use bench_workpiece::ops::WorkpieceConfig;
use bench_workpiece::TriDexelWorkpiece;

/// A new workpiece with `config` holding every op of `wp` since its last reset (AR-15 rebuild, AR-16 export
/// at a level): ops are lattice independent, so the replay is exact at any pitch and level.
///
/// # Errors
/// `RES_LOG_TRUNCATED` when the log no longer holds every op since the reset, and the engine's codes.
pub(crate) fn replay(
    wp: &TriDexelWorkpiece,
    config: WorkpieceConfig,
    epoch: u32,
) -> Result<TriDexelWorkpiece, CommandError> {
    let failed = |e: bench_workpiece::WorkpieceError| CommandError::new(e.code(), e.to_string());
    let mut copy = TriDexelWorkpiece::create(config, epoch).map_err(failed)?;
    let log = wp.op_log();
    let last = (log.len() as u64).saturating_sub(1);
    let reset = log.last_reset_at_or_before(last);
    if log.truncated_before().is_some_and(|t| t > reset) {
        return Err(CommandError::new(
            "RES_LOG_TRUNCATED",
            "the op log was truncated after the last reset; the workpiece cannot be rebuilt",
        ));
    }
    if !log.is_empty() {
        // Op 0 is a real op when the log holds no reset; a reset op replays harmlessly on fresh stock.
        for logged in log.range(reset, last) {
            copy.apply(&logged.op, SimTime(logged.sim_time_us), &ChangeSource::Planner).map_err(failed)?;
        }
    }
    Ok(copy)
}

/// Volume of the untouched stock of `config`, measured on a fresh workpiece (`None` when it cannot be created).
/// Used when a workpiece becomes Full: its stock and current volume are then both measured at level 0.
pub(crate) fn stock_volume_mm3(config: &WorkpieceConfig) -> Option<f64> {
    TriDexelWorkpiece::create(config.clone(), 0).ok().map(|wp| wp.volume().total_mm3)
}
