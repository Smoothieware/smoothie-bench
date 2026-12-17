//! Part of `workpiece_host`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;
use bench_types::resolution::ResolutionMode;

impl Active {
    /// In Full mode, sets the stock and removed volumes from level-0 measurements (assumption in the M3b
    /// report: in Optimized mode the per-edit sums are kept, measured at the level each edit ran).
    pub(super) fn remeasure_full(&mut self) {
        if self.wp.config().resolution_mode != ResolutionMode::Full {
            return;
        }
        if matches!(self.request.shape, StockShape::FromSbwp { .. }) {
            // A saved workpiece starts partly machined, and its configured stock is not what this session
            // started from: keep what this session removed and correct the starting volume, which was
            // measured on whatever coarse tiles the file was loaded with.
            self.initial_volume_mm3 = self.wp.volume().total_mm3 + self.removed_mm3 - self.added_mm3;
        } else if let Some(stock) = stock_volume_mm3(self.wp.config()) {
            self.initial_volume_mm3 = stock;
            self.removed_mm3 = stock + self.added_mm3 - self.wp.volume().total_mm3;
        }
    }
}

impl std::fmt::Debug for WorkpieceHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkpieceHost")
            .field("epoch", &self.epoch)
            .field("active", &self.workpiece.is_some())
            .finish_non_exhaustive()
    }
}

impl Default for WorkpieceHost {
    fn default() -> Self {
        // Edits are deterministic at any thread count (exit criterion), so use what the machine offers, up to 4.
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
        Self::new(MillParams::default(), threads)
    }
}

pub(super) fn invalid(message: impl Into<String>) -> CommandError {
    CommandError::new("command.invalid_argument", message)
}

pub(super) fn not_found(id: &str) -> CommandError {
    CommandError::new("workpiece.not_found", format!("no workpiece {id:?} in this session"))
}

pub(super) fn request_pitch(active: Option<&Active>) -> f64 {
    active.map_or(0.1, |a| a.wp.config().full_pitch_mm)
}

impl WorkpieceHost {
    /// Writes an export file (`sbwp`, `stl`, or `heightmap_png` with a JSON sidecar `<path>.json` holding the
    /// height range).
    pub(super) fn export(
        &self,
        id: &str,
        format: &str,
        path: &Path,
        level: Option<i8>,
    ) -> Result<(), CommandError> {
        use bench_workpiece::export::{
            encode_dose_sbhf_region, encode_heightmap_png, encode_plotter_json, encode_plotter_svg,
            encode_sbwp, encode_stl_at_level, write_atomic,
        };
        let active = match &self.workpiece {
            Some(active) if active.request.id == id => active,
            _ => return Err(not_found(id)),
        };
        if let Some(level) = level.filter(|level| !(0..=6).contains(level)) {
            return Err(invalid(format!("level {level} must be between 0 and 6")));
        }
        let failed =
            |e: bench_workpiece::WorkpieceError| CommandError::new("workpiece.export_failed", e.to_string());
        // `[@x0,y0,x1,y1]` after the mip limits a dose or mark export to that region.
        let layer = |rest: &str| -> Result<(u8, Option<[f64; 4]>), CommandError> {
            let (mip, region) =
                rest.split_once('@').map_or((rest, None), |(mip, region)| (mip, Some(region)));
            let mip = mip.parse::<u8>().map_err(|_| invalid(format!("unknown dose mip {mip:?}")))?;
            let region = region
                .map(|text| {
                    let values: Vec<f64> = text.split(',').filter_map(|value| value.parse().ok()).collect();
                    <[f64; 4]>::try_from(values)
                        .map_err(|_| invalid(format!("a region is x0,y0,x1,y1, not {text:?}")))
                })
                .transpose()?;
            Ok((mip, region))
        };
        // `mark.<mip>.sbhf`: the share of surface darkening, judged with the stock material's response.
        if let Some(mip) = format.strip_prefix("mark.").and_then(|rest| rest.strip_suffix(".sbhf")) {
            let (mip, region) = layer(mip)?;
            let response = self
                .libraries
                .materials
                .by_name(&active.request.material)
                .and_then(LaserResponse::of_material);
            let bytes = encode_dose_sbhf_region(&active.wp, mip, region, |dose| {
                response.map_or(0.0, |r| r.mark_fraction(f64::from(dose)) as f32)
            });
            return write_atomic(path, &bytes).map_err(failed);
        }
        // `dose.<mip>.sbhf`
        if let Some(mip) = format.strip_prefix("dose.").and_then(|rest| rest.strip_suffix(".sbhf")) {
            let (mip, region) = layer(mip)?;
            let bytes = encode_dose_sbhf_region(&active.wp, mip, region, |dose| dose);
            return write_atomic(path, &bytes).map_err(failed);
        }
        // `plotter.<sheet>.<json|svg>`
        if let Some((sheet, kind)) = format.strip_prefix("plotter.").and_then(|rest| rest.split_once('.')) {
            let sheet = sheet.parse::<u8>().map_err(|_| invalid(format!("unknown sheet {sheet:?}")))?;
            let bytes = match kind {
                "json" => encode_plotter_json(&active.wp, sheet),
                "svg" => encode_plotter_svg(&active.wp, sheet),
                other => return Err(invalid(format!("unknown plotter format {other:?} (json, svg)"))),
            };
            return write_atomic(path, &bytes).map_err(failed);
        }
        if format == "stl" {
            let bytes = encode_stl_at_level(&active.wp, level.unwrap_or(0)).map_err(failed)?;
            return write_atomic(path, &bytes).map_err(failed);
        }
        let copy;
        let wp = match level {
            None => &active.wp,
            Some(level) => {
                let mut config = active.wp.config().clone();
                config.resolution_mode = ResolutionMode::Optimized;
                config.background_level = level;
                copy = replay(&active.wp, config, self.epoch)?;
                &copy
            }
        };
        match format {
            "sbwp" => write_atomic(path, &encode_sbwp(wp)).map_err(failed),
            "heightmap_png" => {
                let (png, z_min, z_max) = encode_heightmap_png(wp).map_err(failed)?;
                write_atomic(path, &png).map_err(failed)?;
                let sidecar = serde_json::json!({ "z_min_mm": z_min, "z_max_mm": z_max, "pitch_mm": wp.config().full_pitch_mm });
                write_atomic(&path.with_extension("json"), sidecar.to_string().as_bytes()).map_err(failed)
            }
            other => Err(invalid(format!("unknown export format {other:?} (sbwp, stl, heightmap_png)"))),
        }
    }

    /// Runs the resolution manager (finished refinements, the planner every 100 ms); collects the level
    /// changes into the pending change entries.
    pub fn tick_resolution(&mut self, now_ms: u64, logger: &dyn BenchLogger) -> TickOutcome {
        let Some(active) = &mut self.workpiece else { return TickOutcome::default() };
        let before = active.wp.version();
        let time = self.sim_time;
        let out = self.resolution.tick(&mut active.wp, now_ms, time, logger);
        self.collect_levels(before);
        out
    }

    /// Advances the display-only probe window. Any committed replacement enters the normal journal.
    pub(crate) fn tick_precision(
        &mut self,
        probes: Vec<ProbeWindowSample>,
        now_ms: u64,
        out: &mut TickOutcome,
    ) {
        let Some(active) = &mut self.workpiece else { return };
        let before = active.wp.version();
        let precision = self.precision.tick(
            &mut active.wp,
            self.resolution.policy(),
            probes,
            self.resolution.precision_pins(),
            now_ms,
            self.sim_time,
        );
        if precision.changed {
            out.changed = true;
            self.collect(before);
        }
        out.warnings.extend(precision.warning);
    }

    /// Applies a resolution command (JSON text of a `ResolutionCommand`); flow requests go back to the session.
    ///
    /// # Errors
    /// `command.invalid_argument` and the resolution manager's codes.
    pub fn resolution_command(
        &mut self,
        json: &str,
        now_ms: u64,
    ) -> Result<Option<FlowRequest>, CommandError> {
        let command: ResolutionCommand =
            serde_json::from_str(json).map_err(|e| invalid(format!("resolution command: {e}")))?;
        if let ResolutionCommand::SetPolicy { patch } = &command {
            if self.workpiece.is_none() {
                let mut next = self.defaults.clone();
                next.apply(patch);
                if let Some(problem) = next.validate().first() {
                    return Err(invalid(format!("{}: {}", problem.field, problem.message)));
                }
                self.defaults = next;
                return Ok(None);
            }
        }
        if let ResolutionCommand::Resample { job_id, pitch_mm } = &command {
            return self.resample(job_id, *pitch_mm).map(|()| None);
        }
        let origin = self.workpiece.as_ref().map_or([0.0; 3], |a| a.request.origin_in_machine_mm);
        let command = match command {
            ResolutionCommand::ViewHint { hint } => {
                ResolutionCommand::ViewHint { hint: hint.in_part_frame(origin) }
            }
            other => other,
        };
        let before = self.version();
        let active = self.workpiece.as_mut();
        let time = active.as_ref().map_or(SimTime(0), |a| a.wp.journal().latest_sim_time());
        let result = self.resolution.command(&command, active.map(|a| &mut a.wp), now_ms, time);
        self.collect_levels(before);
        result
    }

    /// After level changes: collects them; a workpiece that became Full re-measures its volumes.
    pub(super) fn collect_levels(&mut self, before: u64) {
        if self.version() == before {
            return;
        }
        self.collect(before);
        if let Some(active) = self.workpiece.as_mut() {
            active.remeasure_full();
        }
    }

    /// Rebuilds the workpiece at `pitch_mm` from its op log (AR-15): a new lattice, the same stock and every
    /// op since the last reset replayed in order; the epoch increments (clients drop their caches).
    ///
    /// Assumed: the rebuild runs on the simulation thread and the job is done when the command returns, because
    /// a replay of a typical session takes well under the command timeout (AR-15 progress and cancel are moot).
    pub(super) fn resample(&mut self, job_id: &str, pitch_mm: f64) -> Result<(), CommandError> {
        let Some(active) = &mut self.workpiece else {
            return Err(CommandError::new("workpiece.not_found", "no workpiece in this session"));
        };
        if job_id.is_empty() {
            return Err(invalid("job_id must not be empty"));
        }
        let mut request = active.request.clone();
        request.pitch_mm = pitch_mm;
        // A saved workpiece has no configuration to derive: it is rebuilt from the one its file brought.
        let mut config = if matches!(request.shape, StockShape::FromSbwp { .. }) {
            request.check().map_err(invalid)?;
            bench_workpiece::ops::WorkpieceConfig { full_pitch_mm: pitch_mm, ..active.wp.config().clone() }
        } else {
            engine_config_with(&request, &self.defaults, &self.libraries.materials)?
        };
        config.resolution_mode = active.wp.config().resolution_mode;
        let (mut wp, _) = active
            .wp
            .resample_into(config, glam::DAffine3::IDENTITY)
            .map_err(|e| CommandError::new(e.code(), e.to_string()))?;
        wp.set_threads(self.threads).map_err(|e| CommandError::new(e.code(), e.to_string()))?;
        request.resolution_mode = match wp.config().resolution_mode {
            ResolutionMode::Full => "full".into(),
            ResolutionMode::Optimized => "optimized".into(),
        };
        active.request = request;
        active.wp = wp;
        active.remeasure_full();
        active.checksum = (active.wp.version(), active.wp.checksum(), None);
        active.summarised = 0;
        self.epoch += 1;
        self.changes.clear();
        self.push_reset(self.sim_time);
        let policy = ResolutionPolicy { full_pitch_mm: pitch_mm, ..self.resolution.policy().clone() };
        self.precision.reset();
        self.resolution.attach(self.workpiece.as_ref().map(|a| &a.wp), policy);
        Ok(())
    }

    /// Resolution statistics of the workpiece (`None` without one).
    #[must_use]
    pub fn resolution_stats(
        &self,
        flow: FlowStatus,
        history: Vec<FlowEvent>,
        now_ms: u64,
    ) -> Option<ResolutionStats> {
        let active = self.workpiece.as_ref()?;
        let mut stats = self.resolution.stats(
            &active.wp,
            &active.request.id,
            flow,
            history,
            now_ms,
            self.precision.published_probe_count(&active.wp),
        );
        stats.refine_running += u32::from(self.precision.is_refining());
        Some(stats)
    }

    /// The session's resolution defaults.
    #[must_use]
    pub fn resolution_defaults(&self) -> &ResolutionPolicy {
        &self.defaults
    }

    /// Process counters as JSON.
    #[must_use]
    pub fn stats_json(&self) -> serde_json::Value {
        self.dispatcher.stats_json()
    }

    /// A new spool of `length_mm` on `extruder`'s process.
    pub fn replace_spool(&mut self, extruder: &str, length_mm: f64) {
        self.dispatcher.replace_spool(extruder, length_mm);
    }

    /// What the processes have used up.
    #[must_use]
    pub fn consumables(&self) -> Vec<bench_types::consumable::ConsumableView> {
        self.dispatcher.consumables()
    }

    /// The expected cut width of a `spot_diameter_mm` laser spot in the stock's material, mm; `None` without
    /// a stock the beam can remove.
    #[must_use]
    pub fn laser_kerf_mm(&self, spot_diameter_mm: f64) -> Option<f64> {
        let material = &self.workpiece.as_ref()?.request.material;
        let response = self.libraries.materials.by_name(material).and_then(LaserResponse::of_material)?;
        Some(response.kerf_width_mm(spot_diameter_mm))
    }

    /// The extruders' consumables and readings (snapshot `extruders`).
    #[must_use]
    pub fn extruder_views(&self) -> Vec<bench_types::snapshot::ExtruderView> {
        self.dispatcher.extruder_views()
    }
}
