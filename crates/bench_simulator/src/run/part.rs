//! Part of `mod`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

/// One loop turn without sockets: unless paused, handle up to 64 available items (fewer when they take long) (`next` returns `None` when
/// the source is empty, which completes pending declarations), then pace and flush. Returns the items handled.
pub fn pump(
    sim: &mut Simulation,
    next: &mut dyn FnMut() -> Option<PipelineItem>,
    sink: &mut dyn ReturnSink,
    wall_now_us: u64,
) -> usize {
    let consume = !sim.paused();
    pump_items(sim, next, sink, wall_now_us, consume)
}

pub(crate) fn pump_items(
    sim: &mut Simulation,
    next: &mut dyn FnMut() -> Option<PipelineItem>,
    sink: &mut dyn ReturnSink,
    wall_now_us: u64,
    consume: bool,
) -> usize {
    let mut handled = 0;
    if consume {
        let started = std::time::Instant::now();
        while handled < ITEMS_PER_PUMP {
            let Some(item) = next() else {
                sim.on_idle();
                break;
            };
            sim.on_item(item);
            handled += 1;
            if started.elapsed() >= PUMP_TIME_BUDGET {
                break;
            }
        }
    }
    sim.pace(wall_now_us);
    sim.flush(sink);
    handled
}

pub(super) fn dispatch(
    out: &MachineOutput,
    pending: &mut BTreeMap<u8, Vec<ReturnOp>>,
    warnings: &mut WarningLog,
    counters: &mut SnapshotCounters,
    segments: &mut Vec<ToolMotionSegment>,
    logger: &dyn BenchLogger,
    source_event: Option<EventPosition>,
) {
    match out {
        MachineOutput::InputOverride(board, o) => {
            counters.overrides += 1;
            pending.entry(board.index()).or_default().push(ReturnOp::SetInput {
                pin: o.pin,
                level: o.level,
                at_us: o.at.0,
                source_event,
            });
        }
        MachineOutput::InputRelease { board, pin, at } => {
            counters.overrides += 1;
            pending.entry(board.index()).or_default().push(ReturnOp::ReleaseInput {
                pin: *pin,
                at_us: at.0,
                source_event,
            });
        }
        MachineOutput::Warning(w) => push_warning(warnings, counters, logger, w.clone()),
        MachineOutput::WarningOccurrence(w, context) => {
            push_contextual_warning(warnings, counters, logger, w.clone(), context.clone(), true);
        }
        MachineOutput::Segment(segment) => {
            counters.segments += 1;
            segments.push(segment.as_ref().clone());
        }
        MachineOutput::PeripheralChanged(_) => {}
    }
}

pub(super) fn no_definition() -> CommandError {
    CommandError::new("command.no_definition", "this simulator has no machine definition")
}

impl Simulation {
    /// The recording shown in snapshots (the pipeline's owner records; this only reports it).
    pub fn set_recording(&mut self, recording: Option<bench_types::snapshot::RecordingStatus>) {
        if self.recording != recording {
            let lossy = |r: &Option<bench_types::snapshot::RecordingStatus>| {
                r.as_ref().filter(|r| r.is_lossy).map(|r| r.name.clone())
            };
            if let Some(name) = lossy(&recording).filter(|n| lossy(&self.recording).as_ref() != Some(n)) {
                self.warn(Warning {
                    code: warning::RECORDING_LOSSY.to_owned(),
                    severity: severity_of(warning::RECORDING_LOSSY),
                    message: format!("recording {name} lost entries: the disk was too slow"),
                    subject: Some(name),
                });
            }
            self.recording = recording;
            self.publish.mark_dirty();
        }
    }

    /// Handles a session command at wall time `wall_now_us`.
    ///
    /// # Errors
    /// `command.invalid_argument`, `command.no_definition` or `command.unsupported`.
    pub fn command(&mut self, command: &ControlCommand, wall_now_us: u64) -> Result<(), CommandError> {
        let result = self.run_command(command, wall_now_us);
        self.logger.log(LogEvent::CommandHandled {
            command: command.name().into(),
            outcome: result.as_ref().map_or_else(|e| format!("{}: {}", e.code, e.message), |()| "ok".into()),
        });
        self.publish.mark_dirty();
        result
    }

    /// Withholds grants for teardown, including when a live step is in progress.
    pub(crate) fn quiesce(&mut self) {
        self.cancel_live_step();
        self.quiesced = true;
        self.publish.mark_dirty();
    }

    pub(super) fn run_command(
        &mut self,
        command: &ControlCommand,
        wall_now_us: u64,
    ) -> Result<(), CommandError> {
        match command {
            ControlCommand::Pause => self.paused = true,
            ControlCommand::Resume => {
                self.cancel_live_step();
                self.paused = false;
                if self.speed_clock.is_some() {
                    self.anchor_speed(wall_now_us);
                }
            }
            ControlCommand::SetPlaybackSpeed(speed) => {
                if !(MIN_PLAYBACK_SPEED..=MAX_PLAYBACK_SPEED).contains(speed) {
                    return Err(CommandError::new(
                        "command.invalid_argument",
                        format!("speed {speed} is outside {MIN_PLAYBACK_SPEED} to {MAX_PLAYBACK_SPEED}"),
                    ));
                }
                self.is_unpaced = false;
                self.speed = if self.is_replay { *speed } else { speed.min(MAX_LIVE_PLAYBACK_SPEED) };
                if self.speed_clock.is_some() {
                    self.anchor_speed(wall_now_us);
                }
            }
            ControlCommand::SetPlaybackUnpaced => {
                self.is_unpaced = self.is_replay;
                self.speed = 1.0;
            }
            ControlCommand::StepLiveTime(duration_us) => self.arm_live_step(*duration_us)?,
            ControlCommand::ClearProbeResults => self.probe_results.clear(),
            ControlCommand::SetProbePacing(mode) => self.set_probe_pacing(*mode)?,
            ControlCommand::ClearWarnings => self.warnings.clear(),
            ControlCommand::SetInputOverride { board, pin, level } => {
                self.set_input_authority(
                    board,
                    *pin,
                    level.map_or(InputAuthority::Model, InputAuthority::User),
                )?;
            }
            ControlCommand::SetInputFirmwareIdle { board, pin } => {
                self.set_input_authority(board, *pin, InputAuthority::FirmwareIdle)?;
            }
            ControlCommand::LoadTool { tool } => self.load_tool(tool.as_deref())?,
            ControlCommand::ReplaceSpool { extruder, length_mm } => {
                self.replace_spool(extruder, *length_mm)?;
            }
            ControlCommand::KeepWorkpiece => self.restart_answer_required = false,
            ControlCommand::ResetSession { .. } | ControlCommand::ResetSessionAndStock => {
                self.restart_answer_required = false;
                let Some(machine) = &mut self.machine else { return Err(no_definition()) };
                if matches!(command, ControlCommand::ResetSessionAndStock) {
                    self.host.reset_active()?;
                }
                machine.reset(ResetReason::Requested);
                if !machine.has_physical_forks() {
                    self.refit_tool();
                }
                self.probes.clear();
                self.path.clear();
                self.part_trace.clear();
                self.redeclare_all();
            }
            ControlCommand::ApplyDefinition { definition_json, machine_revision } => {
                self.apply_definition(definition_json, *machine_revision)?;
            }
            ControlCommand::ReloadDefinition => {
                if self.setup.is_none() {
                    return Err(no_definition());
                }
                self.rebuild();
                if let Some(reason) = &self.failed {
                    return Err(CommandError::new("command.definition_invalid", reason.clone()));
                }
                self.redeclare_all();
            }
            ControlCommand::UpdateWorkpiece { id, patch } => {
                self.host.update(id, patch, self.paused)?;
                if let Some(now) = self.machine.as_ref().map(|machine| machine.state().time) {
                    self.update_probes(now);
                }
            }
            ControlCommand::Resolution(json) => {
                let now_ms = self.wall_ms.max(wall_now_us / 1000);
                match self.host.resolution_command(json, now_ms)? {
                    Some(FlowRequest::ResumeNow) => {
                        use bench_types::resolution::FlowStateKind;
                        let flow = self.flow.state();
                        if self.is_replay
                            || self.paused
                            || flow.state != FlowStateKind::Held
                            || flow.primary.is_none()
                            || !flow.primary.iter().chain(&flow.others).all(|cause| cause.allows_resume_now())
                        {
                            return Err(CommandError::new(
                                "cause_not_overridable",
                                "the session has no overridable load hold",
                            ));
                        }
                        self.flow.force_resume(now_ms);
                    }
                    Some(FlowRequest::ResumeAutomatically(on)) => self.flow.set_resume_automatically(on),
                    Some(FlowRequest::Configure(patch)) => {
                        let config = crate::flow_control::apply_pace_patch(*self.flow.config(), &patch)
                            .map_err(|reason| CommandError::new("command.invalid_argument", reason))?;
                        self.flow.set_config(config);
                    }
                    None => {}
                }
                self.flow_sampled_ms = None;
            }
            other => {
                let stock_epoch = self.host.epoch();
                if let Some(result) = self.host.command(other) {
                    // Establish the new geometry at the command boundary. Otherwise the first step
                    // discards its starting sample with the old stock revision and can miss a thin wall.
                    if result.is_ok() && self.host.epoch() != stock_epoch {
                        if let Some(now) = self.machine.as_ref().map(|machine| machine.state().time) {
                            self.update_probes(now);
                        }
                    }
                    return result;
                }
                return Err(CommandError::new(
                    "command.unsupported",
                    format!("{} is not supported by this simulator yet", other.name()),
                ));
            }
        }
        Ok(())
    }

    /// Change who controls a live input at the current simulated instant.
    pub(super) fn set_input_authority(
        &mut self,
        board: &bench_types::BoardId,
        pin: bench_types::PinIndex,
        authority: InputAuthority,
    ) -> Result<(), CommandError> {
        if self.is_replay {
            return Err(CommandError::new("not_live", "replay inputs cannot be overridden"));
        }
        let subject = format!("{}:{}", board.as_str(), pin.name().unwrap_or_else(|| pin.0.to_string()));
        let Some(machine) = &mut self.machine else { return Err(no_definition()) };
        let written = machine.set_input_authority(board, pin, authority).ok_or_else(|| {
            CommandError::new("input_not_found", format!("{subject} is not a bench-driven firmware input"))
        })?;
        for output in written {
            dispatch(
                output,
                &mut self.pending,
                &mut self.warnings,
                &mut self.counters,
                &mut self.segments,
                self.logger.as_ref(),
                self.source_event,
            );
        }
        if let InputAuthority::User(level) = authority {
            let warning = Warning {
                code: warning::INPUT_USER_OVERRIDE.into(),
                severity: severity_of(warning::INPUT_USER_OVERRIDE),
                subject: Some(subject),
                message: format!("The input is forced {} by the user", if level { "high" } else { "low" }),
            };
            push_contextual_warning(
                &mut self.warnings,
                &mut self.counters,
                self.logger.as_ref(),
                warning,
                warning::WarningContext { board_id: Some(board.as_str().to_owned()), ..Default::default() },
                false,
            );
        } else {
            self.warnings.remove(warning::INPUT_USER_OVERRIDE, &subject);
        }
        Ok(())
    }

    /// A new spool on the machine's extruder and on its extrusion process.
    pub(super) fn load_tool(&mut self, tool: Option<&str>) -> Result<(), CommandError> {
        let id = tool.map(bench_types::ToolId::new);
        if let Some(unknown) = id.as_ref().filter(|id| self.host.libraries().tools.get(id).is_none()) {
            return Err(CommandError::new(
                "command.invalid_argument",
                format!("the tool library has no tool {:?}", unknown.as_str()),
            ));
        }
        let Some(machine) = &mut self.machine else { return Err(no_definition()) };
        if !machine.load_tool(id.clone()) {
            return Err(CommandError::new(
                "command.spindle_running",
                "stop the spindle before changing the tool",
            ));
        }
        self.hand_tool = Some(id);
        Ok(())
    }

    /// Puts the hand-fitted tool back after the machine state was set up afresh.
    pub(in super::super) fn refit_tool(&mut self) {
        if let (Some(machine), Some(tool)) = (&mut self.machine, &self.hand_tool) {
            // The spindle is off on a fresh machine state, so the change cannot be refused.
            machine.load_tool(tool.clone());
        }
    }

    pub(super) fn replace_spool(
        &mut self,
        extruder: &str,
        length_mm: Option<f64>,
    ) -> Result<(), CommandError> {
        let invalid = |message| CommandError::new("command.invalid_argument", message);
        if let Some(length) = length_mm {
            if !(length > 0.0 && length <= MAX_SPOOL_MM) {
                return Err(invalid(format!("spool length {length} mm is outside 0 to {MAX_SPOOL_MM} mm")));
            }
        }
        let Some(machine) = &mut self.machine else { return Err(no_definition()) };
        let Some(length) = machine.replace_spool(extruder, length_mm) else {
            return Err(invalid(format!("the machine has no extruder {extruder:?}")));
        };
        self.host.replace_spool(extruder, length);
        let now = self.machine_state().map_or_else(SimTime::default, |s| s.time);
        self.drive_runout(extruder, false, now);
        Ok(())
    }

    pub(super) fn anchor_speed(&mut self, wall_now_us: u64) {
        let sim = self.boards.iter().map(|t| t.sim_time_us).max().unwrap_or_default();
        self.speed_clock =
            Some(SpeedClock { speed: self.speed, wall_anchor_us: wall_now_us, sim_anchor_us: sim });
    }

    pub(super) fn redeclare_all(&mut self) {
        self.cancel_live_step();
        let gated = self.machine.is_some();
        for track in &mut self.boards {
            track.set_gated(gated);
            self.pending.entry(track.slot).or_default().push(ReturnOp::RequestHello);
        }
    }

    /// Writes every queued op, per board in order.
    pub fn flush(&mut self, sink: &mut dyn ReturnSink) {
        for (slot, ops) in std::mem::take(&mut self.pending) {
            if !ops.is_empty() {
                if let Some(generation) =
                    self.track_index(slot).and_then(|index| self.boards[index].generation)
                {
                    sink.write_generation(slot, generation, &ops);
                } else {
                    sink.write(slot, &ops);
                }
                let sets_input = ops
                    .iter()
                    .any(|op| matches!(op, ReturnOp::SetInput { .. } | ReturnOp::SetHeldInput { .. }));
                if sets_input && sink.is_closed(slot) {
                    self.report_closed_channel(slot);
                }
            }
        }
    }
}
