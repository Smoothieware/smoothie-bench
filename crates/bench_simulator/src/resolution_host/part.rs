//! Part of `resolution_host`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

impl ResolutionHost {
    /// A manager with `workers` refinement threads.
    #[must_use]
    pub fn new(policy: ResolutionPolicy, workers: usize) -> Self {
        Self {
            policy,
            interests: InterestRegistry::new(),
            timers: Vec::new(),
            in_flight: BTreeMap::new(),
            workers: Workers::new(workers),
            generation: 0,
            last_plan_ms: None,
            counts: [0; 3],
            pins: BTreeMap::new(),
            estimated_bytes: 0,
            over_budget: false,
            now_ms: 0,
        }
    }

    /// The policy.
    #[must_use]
    pub fn policy(&self) -> &ResolutionPolicy {
        &self.policy
    }

    /// Starts over for a new workpiece (create, reset, delete): results of the old one are dropped, the
    /// views and pins stay (they are regions of the part frame).
    pub fn attach(&mut self, wp: Option<&TriDexelWorkpiece>, policy: ResolutionPolicy) {
        self.generation += 1;
        self.in_flight.clear();
        self.policy = policy;
        self.timers = wp.map(|w| vec![Timer::default(); w.cell_grid().len()]).unwrap_or_default();
        self.last_plan_ms = None;
        self.interests.remove_where(|s| matches!(s, InterestSource::ToolTip(_)));
    }

    /// Refinements waiting or running.
    pub(crate) fn pins(&self) -> &BTreeMap<String, PinView> {
        &self.pins
    }

    /// Takes a saved policy and the user's pins for `wp`. Tool and view interests are announced again.
    pub(crate) fn restore(
        &mut self,
        wp: Option<&TriDexelWorkpiece>,
        policy: ResolutionPolicy,
        pins: BTreeMap<String, PinView>,
    ) {
        self.attach(wp, policy);
        self.interests.remove_where(|source| matches!(source, InterestSource::UserPin(_)));
        for pin in pins.values().filter(|pin| pin.level >= 0) {
            let request = PinRequest { min: pin.min, max: pin.max, level: pin.level };
            if let Ok(region) = region_of(&request) {
                let source = InterestSource::UserPin(pin.pin_id.clone());
                self.interests.upsert(source, region, pin.level, 2, None, self.now_ms);
            }
        }
        self.pins = pins;
    }

    /// Number of cell refinements (flights) currently in progress.
    #[must_use]
    pub fn in_flight(&self) -> usize {
        self.in_flight.len()
    }

    /// Moves the tool-tip interest (part frame).
    pub fn set_tool(&mut self, wp: &TriDexelWorkpiece, tip: DVec3, radius_mm: f64, velocity: DVec3) {
        let bounds = (wp.config().bounds_min, wp.config().bounds_max);
        self.set_tip("tool".into(), tool_tip_region(tip, radius_mm, velocity, TOOL_LOOKAHEAD_MS, bounds));
    }

    /// The nozzle interest of extruder `id` (source `nozzle:<id>`): the nozzle refines its cells like a tool
    /// tip, so layer heights, support and dragging checks read exact rays where the bead lands.
    pub fn set_nozzle(
        &mut self,
        wp: &TriDexelWorkpiece,
        id: &str,
        tip: DVec3,
        nozzle_mm: f64,
        velocity: DVec3,
    ) {
        let bounds = (wp.config().bounds_min, wp.config().bounds_max);
        let region = nozzle_region(tip, nozzle_mm, velocity, TOOL_LOOKAHEAD_MS, bounds);
        self.set_tip(format!("nozzle:{id}"), region);
    }

    /// The interest under a firing laser (source `beam`): a kerf is far narrower than a coarse ray spacing, so
    /// the cells under and just ahead of the beam are refined through the whole height of the stock.
    pub fn set_beam(&mut self, wp: &TriDexelWorkpiece, head: DVec3, velocity: DVec3) {
        let (low, high) = (wp.config().bounds_min, wp.config().bounds_max);
        let ahead = head + velocity * (TOOL_LOOKAHEAD_MS / 1000.0);
        let min = head.min(ahead) - DVec3::splat(BEAM_INTEREST_MM);
        let max = head.max(ahead) + DVec3::splat(BEAM_INTEREST_MM);
        let region = clip_box(DVec3::new(min.x, min.y, low.z), DVec3::new(max.x, max.y, high.z), (low, high));
        self.set_tip("beam".into(), region);
    }

    pub(super) fn set_tip(&mut self, name: String, region: Option<Region>) {
        let source = InterestSource::ToolTip(name);
        match region {
            Some(region) => {
                self.interests.upsert(source, region, 0, 1, Some(TOOL_TTL_MS), self.now_ms);
            }
            None => {
                self.interests.remove(&source);
            }
        }
    }

    /// Applies a resolution command; flow commands are handed back to the session.
    ///
    /// # Errors
    /// `command.invalid_argument` for a bad hint, policy or pin; engine codes from a mode change.
    pub fn command(
        &mut self,
        command: &ResolutionCommand,
        wp: Option<&mut TriDexelWorkpiece>,
        now_ms: u64,
        time: SimTime,
    ) -> Result<Option<FlowRequest>, CommandError> {
        self.now_ms = self.now_ms.max(now_ms);
        match command {
            ResolutionCommand::ViewHint { hint } => {
                hint.check().map_err(invalid)?;
                let region = Region::Frustum { camera: hint.camera.clone(), viewport_px: hint.viewport_px };
                let (source, ttl) = if hint.client_id.starts_with("camera:") {
                    (InterestSource::RenderCamera(hint.client_id.clone()), RENDER_TTL_MS)
                } else {
                    (InterestSource::ViewCamera(hint.client_id.clone()), VIEW_TTL_MS)
                };
                self.interests.upsert(source, region, 0, 3, Some(ttl), now_ms);
            }
            ResolutionCommand::DropView { client_id } => {
                self.interests.remove(&InterestSource::ViewCamera(client_id.clone()));
                self.interests.remove(&InterestSource::RenderCamera(client_id.clone()));
            }
            ResolutionCommand::SetPolicy { patch } => {
                let mut next = self.policy.clone();
                next.apply(patch);
                let problems = next.validate();
                if let Some(first) = problems.first() {
                    return Err(CommandError::new(
                        "command.invalid_argument",
                        format!("{}: {}", first.field, first.message),
                    ));
                }
                if next.mode != self.policy.mode {
                    if let Some(wp) = wp {
                        wp.set_mode(next.mode, time).map_err(|e| engine_error(&e))?;
                    }
                    self.in_flight.clear();
                    self.generation += 1;
                }
                self.policy = next;
            }
            ResolutionCommand::Pin { pin_id, request } => {
                let region = region_of(request)?;
                if request.level < MIN_PRECISION_LEVEL {
                    return Err(invalid(format!("a pin level must be at least {MIN_PRECISION_LEVEL}")));
                }
                let level = request.level.min(self.policy.k_max);
                let source = InterestSource::UserPin(pin_id.clone());
                if level >= 0 {
                    self.interests.upsert(source, region, level, 2, None, now_ms);
                } else {
                    self.interests.remove(&source);
                }
                self.pins.insert(
                    pin_id.clone(),
                    PinView { pin_id: pin_id.clone(), min: request.min, max: request.max, level },
                );
            }
            ResolutionCommand::Unpin { pin_id } => {
                if self.pins.remove(pin_id).is_none() {
                    return Err(CommandError::new("resolution.pin_not_found", format!("no pin {pin_id:?}")));
                }
                self.interests.remove(&InterestSource::UserPin(pin_id.clone()));
            }
            ResolutionCommand::RequestLevel { request, ttl_ms } => {
                let region = region_of(request)?;
                let level = request.level.clamp(0, self.policy.k_max);
                let id = format!("request-{now_ms}");
                self.interests.upsert(
                    InterestSource::Verification(id),
                    region,
                    level,
                    0,
                    Some((*ttl_ms).clamp(1, 600_000)),
                    now_ms,
                );
            }
            ResolutionCommand::ResumeNow => return Ok(Some(FlowRequest::ResumeNow)),
            ResolutionCommand::SetFlow { patch } => return Ok(Some(FlowRequest::Configure(*patch))),
            ResolutionCommand::SetResumeAutomatically { on } => {
                return Ok(Some(FlowRequest::ResumeAutomatically(*on)))
            }
            ResolutionCommand::Resample { .. } | ResolutionCommand::CancelJob { .. } => {
                return Err(CommandError::new(
                    "command.unsupported",
                    "resample jobs are handled by the workpiece host",
                ));
            }
        }
        Ok(None)
    }

    /// Fine pins enter the sparse planner. Regular pins remain whole-cell interests.
    pub(crate) fn precision_pins(&self) -> impl Iterator<Item = PrecisionRequest> + '_ {
        self.pins.values().filter(|pin| pin.level < 0).map(|pin| {
            let min = DVec3::from_array(pin.min);
            let max = DVec3::from_array(pin.max);
            PrecisionRequest {
                anchor: min * 0.5 + max * 0.5,
                bounds: Aabb { min, max },
                level: pin.level,
                ray_limit: self.policy.probe_max_window_rays as usize,
            }
        })
    }

    pub(super) fn finish(
        &mut self,
        wp: &mut TriDexelWorkpiece,
        result: LevelResult,
        now_ms: u64,
        time: SimTime,
        logger: &dyn BenchLogger,
    ) -> bool {
        let cell = result.cell();
        let elapsed_us = result.elapsed_us;
        let flight = self.in_flight.remove(&cell);
        let from = wp.level_of(cell);
        match wp.finish_level_change(result, time) {
            Ok(_) => {
                self.counts[0] += 1;
                let grid = wp.cell_grid();
                if let Some(t) = self.timers.get_mut(grid.index(cell)) {
                    *t = Timer { last_changed_ms: now_ms, coarser_since_ms: None };
                }
                logger.log(LogEvent::ResolutionLevelChanged {
                    workpiece_id: wp.config().id.clone(),
                    cell: [cell.x, cell.y, cell.z],
                    from,
                    to: wp.level_of(cell),
                    class: flight.map_or(u8::MAX, |f| f.class),
                    elapsed_us,
                });
                true
            }
            Err(WorkpieceError::RefineStale(_)) => {
                self.counts[1] += 1;
                false
            }
            Err(_) => {
                self.counts[2] += 1;
                false
            }
        }
    }

    /// Takes finished refinements and, at most every [`PLAN_EVERY_MS`], plans and starts level changes.
    pub fn tick(
        &mut self,
        wp: &mut TriDexelWorkpiece,
        now_ms: u64,
        time: SimTime,
        logger: &dyn BenchLogger,
    ) -> TickOutcome {
        let mut out = TickOutcome::default();
        self.now_ms = self.now_ms.max(now_ms);
        while let Ok((generation, result)) = self.workers.results.try_recv() {
            match result {
                Ok(result) if generation == self.generation => {
                    out.changed |= self.finish(wp, result, now_ms, time, logger);
                }
                Ok(result) => drop(result),
                Err(e) => {
                    self.counts[2] += 1;
                    out.warnings.push((e.code(), e.to_string()));
                }
            }
        }
        if self.last_plan_ms.is_some_and(|t| now_ms < t + PLAN_EVERY_MS) {
            return self.outcome(out, now_ms);
        }
        self.last_plan_ms = Some(now_ms);
        self.interests.expire(now_ms);
        if self.policy.mode == ResolutionMode::Full {
            let levels = wp.cell_levels();
            if !(levels.is_uniform() && levels.default_level() == 0) {
                match wp.force_uniform_level(0, time) {
                    Ok(()) => out.changed = true,
                    Err(e) => out.warnings.push((e.code(), e.to_string())),
                }
            }
            return self.outcome(out, now_ms);
        }
        self.plan_and_start(wp, now_ms, time, logger, &mut out);
        self.outcome(out, now_ms)
    }

    pub(super) fn outcome(&self, mut out: TickOutcome, now_ms: u64) -> TickOutcome {
        out.refine_late = self
            .in_flight
            .values()
            .any(|f| f.class <= CLASS_TOOL && now_ms.saturating_sub(f.started_ms) > REFINE_LATE_MS);
        out.over_budget = self.over_budget;
        out.budget_ratio = self.estimated_bytes as f64 / self.budget_bytes().max(1) as f64;
        out
    }

    pub(super) fn budget_bytes(&self) -> u64 {
        u64::from(self.policy.memory_budget_mb) * 1_000_000
    }

    pub(super) fn cells(&mut self, wp: &TriDexelWorkpiece) -> Vec<CellInfo> {
        let grid = wp.cell_grid();
        let mut cells = wp.cell_measures();
        self.timers.resize(cells.len(), Timer::default());
        let idle = self.in_flight.is_empty();
        for (i, info) in cells.iter_mut().enumerate() {
            let t = self.timers[i];
            info.last_changed_ms = t.last_changed_ms;
            info.coarser_since_ms = t.coarser_since_ms;
            // Nothing in flight (the common case): skip the per-cell map lookup.
            info.busy = !idle && self.in_flight.contains_key(&grid.cell(i));
        }
        cells
    }

    pub(super) fn plan_and_start(
        &mut self,
        wp: &mut TriDexelWorkpiece,
        now_ms: u64,
        time: SimTime,
        logger: &dyn BenchLogger,
        out: &mut TickOutcome,
    ) {
        let grid = wp.cell_grid();
        let cells = self.cells(wp);
        let interests = self.interests.snapshot();
        let input = PlannerInput {
            now_ms,
            policy: &self.policy,
            grid: &grid,
            cells: &cells,
            interests: &interests,
            other_bytes: wp.op_log().resident_bytes() + wp.confirm_cache_bytes(),
        };
        let planned = plan(&input);
        self.estimated_bytes = planned.estimated_memory_bytes;
        if planned.over_budget && !self.over_budget {
            out.warnings.push((
                "RES_BUDGET_EXCEEDED",
                format!(
                    "the cells the tool, probe and pins need take {} MB, more than the {} MB budget",
                    planned.estimated_memory_bytes / 1_000_000,
                    self.policy.memory_budget_mb
                ),
            ));
        }
        self.over_budget = planned.over_budget;
        let mut pending = vec![false; cells.len()];
        for &i in &planned.coarser_pending {
            pending[i] = true;
        }
        for (i, t) in self.timers.iter_mut().enumerate() {
            if pending[i] {
                t.coarser_since_ms.get_or_insert(now_ms);
            } else {
                t.coarser_since_ms = None;
            }
        }
        for order in &planned.coarsen {
            match wp.set_cell_level_now(order.cell, order.to, time) {
                Ok(Some(_)) => {
                    out.changed = true;
                    self.timers[grid.index(order.cell)] =
                        Timer { last_changed_ms: now_ms, coarser_since_ms: None };
                    logger.log(LogEvent::ResolutionLevelChanged {
                        workpiece_id: wp.config().id.clone(),
                        cell: [order.cell.x, order.cell.y, order.cell.z],
                        from: order.from,
                        to: order.to,
                        class: order.class,
                        elapsed_us: 0,
                    });
                }
                Ok(None) => {}
                Err(e) => out.warnings.push((e.code(), e.to_string())),
            }
        }
        let cap = self.workers.len() * IN_FLIGHT_PER_WORKER;
        for order in &planned.refine {
            if self.in_flight.len() >= cap {
                break;
            }
            if self.in_flight.contains_key(&order.cell) {
                continue;
            }
            match wp.prepare_level_change(order.cell, order.to) {
                Ok(Some(job)) if job.is_refine() => {
                    let sent =
                        self.workers.jobs.as_ref().is_some_and(|tx| tx.send((self.generation, job)).is_ok());
                    if sent {
                        self.in_flight.insert(order.cell, Flight { started_ms: now_ms, class: order.class });
                    }
                }
                Ok(Some(job)) => match job.run() {
                    Ok(result) => out.changed |= self.finish(wp, result, now_ms, time, logger),
                    Err(e) => out.warnings.push((e.code(), e.to_string())),
                },
                Ok(None) => {}
                Err(e) => out.warnings.push((e.code(), e.to_string())),
            }
        }
        if !planned.refine.is_empty() || !planned.coarsen.is_empty() {
            logger.log(LogEvent::ResolutionPlanned {
                refine: planned.refine.len() as u32,
                coarsen: planned.coarsen.len() as u32,
                estimated_bytes: planned.estimated_memory_bytes,
                over_budget: planned.over_budget,
            });
        }
    }

    /// Statistics for `GET .../resolution` (cells listed only where they differ from the default level).
    #[must_use]
    pub fn stats(
        &self,
        wp: &TriDexelWorkpiece,
        id: &str,
        flow: FlowStatus,
        flow_history: Vec<FlowEvent>,
        now_ms: u64,
        probe_windows: u32,
    ) -> ResolutionStats {
        let grid = wp.cell_grid();
        let levels = wp.cell_levels();
        let mut histogram: BTreeMap<String, u64> = BTreeMap::new();
        let mut cells = Vec::new();
        let exceptions: BTreeMap<CellId, i8> = levels.exceptions().collect();
        let default = levels.default_level();
        *histogram.entry(default.to_string()).or_default() += (grid.len() - exceptions.len()) as u64;
        for (cell, level) in exceptions {
            *histogram.entry(level.to_string()).or_default() += 1;
            cells.push(CellLevel { cell, level });
        }
        let ops = wp.op_log();
        let precision_window = wp.precision_window().and_then(|window| {
            let bounds = window.plan().bounds()?;
            let level = window.plan().leaves().map(|id| id.level).min()?;
            let mut replaced_tiles: Vec<_> = window.plan().replaced().map(|id| id.to_string()).collect();
            replaced_tiles.sort_unstable();
            let regions = window
                .plan()
                .regions()
                .iter()
                .map(|region| PrecisionRegionView {
                    bounds_min_mm: region.bounds.min.to_array(),
                    bounds_max_mm: region.bounds.max.to_array(),
                    level: region.level,
                })
                .collect();
            Some(PrecisionWindowView {
                bounds_min_mm: bounds.min.to_array(),
                bounds_max_mm: bounds.max.to_array(),
                level,
                pitch_mm: wp.dims().pitch_at(level),
                ray_capacity: window.plan().rays() as u64,
                tile_bytes: window.tile_bytes() as u64,
                replaced_tiles,
                regions,
            })
        });
        let mut interests = self.interests.counts();
        if probe_windows > 0 {
            interests.insert("probe_window".into(), probe_windows);
        }
        let fine_pins = self.pins.values().filter(|pin| pin.level < 0).count() as u32;
        if fine_pins > 0 {
            *interests.entry("user_pin".into()).or_default() += fine_pins;
        }
        ResolutionStats {
            workpiece_id: id.to_owned(),
            policy: self.policy.clone(),
            level_histogram: histogram,
            default_level: default,
            cells,
            cell_edge_mm: grid.cell_edge_mm,
            origin_mm: grid.origin.to_array(),
            cell_counts: grid.counts,
            memory_bytes: wp.stats().memory_bytes
                + ops.resident_bytes()
                + wp.confirm_cache_bytes()
                + precision_window.as_ref().map_or(0, |window| window.tile_bytes),
            budget_bytes: self.budget_bytes(),
            over_budget: self.over_budget,
            refine_queue: 0,
            refine_running: self.in_flight.len() as u32,
            refine_oldest_ms: self
                .in_flight
                .values()
                .map(|f| now_ms.saturating_sub(f.started_ms))
                .max()
                .unwrap_or(0),
            refine_counts: self.counts,
            interests,
            pins: self.pins.values().cloned().collect(),
            op_log: OpLogStats {
                ops: ops.len() as u64,
                mem_bytes: ops.resident_bytes(),
                spilled_bytes: ops.spilled_bytes(),
                truncated_before: ops.truncated_before(),
            },
            flow,
            flow_history,
            precision_window,
        }
    }
}
