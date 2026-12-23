//! Part of `machine`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

impl Machine {
    /// Builds the machine with default options; `boards` is the fleet (only boards naming this machine count).
    ///
    /// # Errors
    /// Error findings of `validate`, or a solver or tree that cannot be built.
    pub fn new(
        def: Arc<MachineDefinition>,
        boards: &[BoardDefinition],
        logger: Arc<dyn BenchLogger>,
    ) -> Result<Self, MachineError> {
        Self::with_options(def, boards, logger, MachineOptions::default())
    }

    /// Builds the machine with explicit options.
    ///
    /// # Errors
    /// As [`Machine::new`].
    pub fn with_options(
        def: Arc<MachineDefinition>,
        boards: &[BoardDefinition],
        logger: Arc<dyn BenchLogger>,
        options: MachineOptions,
    ) -> Result<Self, MachineError> {
        let errors: Vec<DefinitionFinding> =
            validate(&def, boards).into_iter().filter(|f| f.severity == FindingSeverity::Error).collect();
        if !errors.is_empty() {
            return Err(MachineError::Invalid(errors));
        }
        let solver = build_solver(&def)?;
        let description = solver.describe();
        let tree = build_tree(&def, &description.layout.outputs)?;
        let mut board_ids: Vec<BoardId> =
            boards.iter().filter(|b| b.machine_id == def.machine_id).map(|b| b.board_id.clone()).collect();
        if board_ids.is_empty() {
            board_ids.push(BoardId::from_index(0));
        }
        let default_board = board_ids[0].clone();
        let mut solver_slot = vec![None; def.actuators.len()];
        for (slot, binding) in description.layout.inputs.iter().enumerate() {
            solver_slot[*binding] = Some(slot);
        }
        let axis_output =
            def.axes.iter().map(|a| description.layout.output_index(&a.axis_id.0.to_string())).collect();
        let extruder_of = def
            .actuators
            .iter()
            .map(|b| match &b.role {
                ActuatorRole::Extruder { extruder_id } => {
                    def.peripherals.iter().position(|p| p.peripheral_id() == extruder_id)
                }
                _ => None,
            })
            .collect();
        let mut origin_inputs = vec![0.0; description.layout.inputs.len()];
        solver.firmware_origin(&mut origin_inputs);
        let firmware_origin: Vec<f64> =
            solver_slot.iter().map(|slot| slot.map_or(0.0, |slot| origin_inputs[slot])).collect();
        let outputs = description.layout.outputs.len();
        let state = initial_state(&def, &board_ids, &default_board, &tree, outputs, &firmware_origin);
        let mut pending = Vec::new();
        if description.near_singular {
            pending.push(MachineOutput::Warning(Warning {
                code: warning::MACHINE_KINEMATICS_INVALID.to_owned(),
                severity: WarningSeverity::Caution,
                subject: Some(def.machine_id.as_str().to_owned()),
                message: format!(
                    "the kinematics matrix is near-singular (condition number {:.3e}); positions lose precision",
                    description.condition_number
                ),
            }));
        }
        let peripheral_ids: Vec<&str> =
            def.peripherals.iter().map(PeripheralDefinition::peripheral_id).collect();
        let hotend_extruders = peripheral_ids
            .iter()
            .map(|heater| {
                (0..def.peripherals.len())
                    .filter(|&p| matches!(&def.peripherals[p], PeripheralDefinition::Extruder(e) if e.hotend == *heater))
                    .collect()
            })
            .collect();
        let extruders = (0..def.peripherals.len())
            .filter(|&p| matches!(def.peripherals[p], PeripheralDefinition::Extruder(_)))
            .collect();
        let mut machine = Self {
            bindings: PinBindingTable::build(&def, &default_board, &[]),
            models: def.peripherals.iter().map(model_for).collect(),
            hotend_extruders,
            extruders,
            oracle: OracleBuffers::new(&tree, description.layout.outputs.len(), def.axes.len()),
            segmenter: Segmenter::new(options.segmentation.clone()),
            sensors: SensorTracker::new(def.endstops.len(), def.axes.len()),
            input_history: crate::sensors::inputs::InputHistory::default(),
            atc: crate::tool_changer::ToolChangerRun::new(&def.peripherals),
            declarations: vec![Declarations::default(); board_ids.len()],
            last_mismatch_warning: vec![None; board_ids.len()],
            inputs_buf: vec![0.0; description.layout.inputs.len()],
            outputs_buf: vec![0.0; description.layout.outputs.len()],
            pose: tree.new_pose(),
            def,
            solver,
            tree,
            state,
            default_board,
            solver_slot,
            firmware_origin,
            axis_output,
            extruder_of,
            pose_dirty: true,
            steps_since_pose: 0,
            last_pose_time: SimTime::ZERO,
            invalid_warned: false,
            options,
            logger,
            out: Vec::new(),
            pending,
        };
        machine.power_on_pose();
        machine.publish_loaded_slot();
        machine.state.rest_tool_in_part = machine.state.tool_in_part;
        Ok(machine)
    }

    /// The current state. Pose fields are as of the last recompute (see [`Machine::refresh_pose`]).
    #[must_use]
    pub fn state(&self) -> &MachineState {
        &self.state
    }

    /// The definition.
    #[must_use]
    pub fn definition(&self) -> &MachineDefinition {
        &self.def
    }

    /// Signed turns of a workholding spindle. Cutting spindles do not drive the workpiece.
    #[must_use]
    pub fn work_turns(&self, time: SimTime) -> Option<f64> {
        self.def.peripherals.iter().zip(&self.models).find_map(|(def, model)| {
            match def {
                PeripheralDefinition::Spindle(s) if s.tool_mount == "turning" =>
                    model.spindle_curve().map(|curve| curve.turns_at(time)),
                _ => None,
            }
        })
    }

    /// The kinematic tree.
    #[must_use]
    pub fn tree(&self) -> &KinematicTree {
        &self.tree
    }

    /// The solver.
    #[must_use]
    pub fn solver(&self) -> &dyn KinematicsSolver {
        self.solver.as_ref()
    }

    /// Declarations of a board's current generation.
    #[must_use]
    pub fn declarations(&self, board: &BoardId) -> Option<&Declarations> {
        self.board_index(board).map(|b| &self.declarations[b])
    }

    /// Starts a new firmware generation of `board` with its declarations: firmware positions restart at zero,
    /// the physical position is kept, pins are rebound and every input of the board gets its initial
    /// `InputOverride` (to be written before the first `Pace` grant).
    pub fn on_generation(
        &mut self,
        board: &BoardId,
        generation: Generation,
        declarations: &Declarations,
    ) -> &[MachineOutput] {
        self.out.clear();
        self.out.append(&mut self.pending);
        if let Some(b) = self.board_index(board) {
            let time = self.state.time;
            self.begin_generation(b, generation, time);
            self.declarations[b] = declarations.clone();
            self.rebind();
            self.apply_declared_scales(b);
            self.refresh_pose();
        }
        &self.out
    }

    /// Applies one event of `board`. The output is valid until the next call.
    pub fn apply(&mut self, board: &BoardId, event: &BenchEvent) -> &[MachineOutput] {
        self.out.clear();
        self.out.append(&mut self.pending);
        let Some(b) = self.board_index(board) else { return &self.out };
        let is_step = matches!(event.kind, BenchEventKind::Step { .. } | BenchEventKind::Move(_));
        if !is_step && self.pose_dirty {
            // The pose as of the last step, sampled at that step's time.
            self.refresh_pose();
        }
        self.advance_changer(event.time);
        self.state.time = event.time;
        if self.state.boards[b].generation != Some(event.generation) {
            self.begin_generation(b, event.generation, event.time);
        }
        let slot = board.index();
        let mut tool_event = false;
        match &event.kind {
            BenchEventKind::Step { actuator, positive } => {
                if !self.state.boards[b].inputs_checked {
                    self.check_inputs_read(b);
                }
                self.step(b, *actuator, *positive, event.time);
                let elapsed = event.time.saturating_since(self.last_pose_time).0;
                if self.steps_since_pose >= self.options.pose_every_steps
                    || elapsed >= self.options.pose_every_us
                {
                    self.refresh_pose();
                }
                return &self.out;
            }
            BenchEventKind::Move(piece) => {
                self.apply_move(b, piece, event.time);
                return &self.out;
            }
            BenchEventKind::PinLevel { pin, level } => {
                self.apply_level(b, slot, *pin, *level, event.time);
                tool_event = true;
            }
            BenchEventKind::Duty { channel, duty, .. } => {
                self.apply_duty(b, slot, *channel, *duty, event.time);
                tool_event = true;
            }
            BenchEventKind::Temperature { channel, celsius, heater_on } => {
                self.apply_temperature(b, slot, *channel, *celsius, *heater_on, event.time);
                tool_event = true;
            }
            BenchEventKind::ToolSelected { tool } => {
                self.state.selected_tool_number = Some(*tool);
                self.change_tool(*tool);
                tool_event = true;
            }
            BenchEventKind::InputApplied { pin, level } => self.firmware_read(slot, *pin, Some(*level)),
            BenchEventKind::InputReleased { pin } => self.firmware_read(slot, *pin, None),
            BenchEventKind::InputObservation(observation) => {
                if observation.first_read {
                    self.check_probe_level(slot, observation);
                    self.firmware_read(slot, observation.pin, Some(observation.level == 1));
                } else if observation.level == 2 {
                    self.firmware_read(slot, observation.pin, None);
                }
            }
            BenchEventKind::FullState(full) => self.verify(b, full, event.time),
            BenchEventKind::Dropped { count } => {
                let runtime = &mut self.state.boards[b];
                runtime.trust = Trust::Degraded;
                runtime.dropped += u64::from(*count);
            }
            BenchEventKind::PacketRejected { .. } => self.state.boards[b].trust = Trust::Degraded,
            BenchEventKind::HomingCycle { token, motion } => self.announce_homing(board, *token, *motion),
            BenchEventKind::HomingDebounce { token, polls } => {
                self.announce_homing_debounce(board, *token, *polls);
            }
            BenchEventKind::NetSteps { .. } | BenchEventKind::Unexpected { .. } => {
                self.state.boards[b].ignored_events += 1;
            }
            BenchEventKind::Hello { .. }
            | BenchEventKind::PaceReport { .. }
            | BenchEventKind::ProbeCycle { .. } => {}
            kind => {
                if let Some(change) = self.declarations[b].absorb(kind) {
                    self.declaration_changed(b, change);
                }
            }
        }
        if self.pose_dirty {
            self.refresh_pose();
        }
        if tool_event {
            self.follow_drawbar(event.time);
            self.update_parts(event.time);
            self.update_tool_state(event.time);
        } else {
            self.advance_motion(event.time);
        }
        self.follow_motors(event.time);
        &self.out
    }

    /// Restart the control state. A physical fork exchange survives a controller reset.
    pub fn reset(&mut self, reason: ResetReason) {
        let boards: Vec<BoardId> = self.state.boards.iter().map(|b| b.board.clone()).collect();
        let epoch = Epoch(self.state.epoch.0.wrapping_add(1));
        let fresh = initial_state(
            &self.def,
            &boards,
            &self.default_board,
            &self.tree,
            self.outputs_buf.len(),
            &self.firmware_origin,
        );
        let previous = std::mem::replace(&mut self.state, fresh);
        // Stock placement is relative to the original rest pose even when the
        // controller restarts with a holder between the jaws.
        self.state.rest_tool_in_part = previous.rest_tool_in_part;
        self.state.epoch = epoch;
        self.declarations = vec![Declarations::default(); boards.len()];
        self.rebind();
        self.models = self.def.peripherals.iter().map(model_for).collect();
        self.sensors = SensorTracker::new(self.def.endstops.len(), self.def.axes.len());
        if reason != ResetReason::DefinitionReloaded && self.has_physical_forks() {
            self.restore_fork_after_reset(previous);
        } else {
            self.atc = crate::tool_changer::ToolChangerRun::new(&self.def.peripherals);
        }
        self.segmenter.restart();
        self.power_on_pose();
        self.publish_loaded_slot();
        self.record_input_state();
        self.logger.log(LogEvent::Decision {
            topic: "machine.reset".into(),
            chosen: "power-on state".into(),
            because: format!("{reason:?}"),
        });
    }

    /// Recomputes the pose and everything that follows it at the current time: peripheral dynamics, virtual
    /// endstops (with their `InputOverride`s), homing tracking, travel checks and the motion segmenter.
    pub fn refresh_pose(&mut self) {
        self.refresh_pose_with_feed(&[]);
    }

    pub(super) fn refresh_pose_with_feed(&mut self, feeding: &[usize]) {
        let previous = self.fork_position();
        if self.recompute_pose() {
            let time = self.state.time;
            self.advance_peripherals(time);
            self.update_endstops(time);
            self.track_homing_motion();
            self.check_travel();
            self.follow_fork(previous);
            self.check_open_spindle();
            self.check_held_collisions();
            self.push_motion_sample_with_feed(feeding);
        }
    }

    /// The pose at power-on or reset: endstops settle silently (the generation's initial overrides carry
    /// them), the firmware offsets equal the physical axes and the segmenter gets its first sample.
    pub(super) fn power_on_pose(&mut self) {
        self.pose_dirty = true;
        self.recompute_pose();
        self.settle_endstops();
        self.sensors.axis_values.copy_from_slice(&self.state.axis_positions);
        for axis in 0..self.state.axis_positions.len() {
            self.state.firmware_offset[axis] = self.state.axis_positions[axis];
            self.state.homing_shift[axis] = 0.0;
        }
        let time = self.state.time;
        self.advance_peripherals(time);
        self.follow_motors(time);
        self.update_tool_state(time);
        self.push_motion_sample();
    }

    /// Recomputes solver outputs, axis values, joint values, link poses and the tool pose from the actuators;
    /// returns whether the pose is valid.
    pub(crate) fn recompute_pose(&mut self) -> bool {
        self.pose_dirty = false;
        self.steps_since_pose = 0;
        self.last_pose_time = self.state.time;
        for (binding, slot) in self.solver_slot.iter().enumerate() {
            if let Some(slot) = slot {
                self.inputs_buf[*slot] = self.state.actuators[binding].position;
            }
        }
        if let Err(error) = self.solver.forward(&self.inputs_buf, &mut self.outputs_buf) {
            self.state.pose_valid = false;
            if !self.invalid_warned {
                self.invalid_warned = true;
                let message =
                    format!("the solver rejected the actuator positions: {error}; the last pose is kept");
                self.warn(warning::MACHINE_KINEMATICS_INVALID, WarningSeverity::Problem, None, message);
            }
            return false;
        }
        self.state.pose_valid = true;
        self.state.solver_outputs.copy_from_slice(&self.outputs_buf);
        for (axis, output) in self.axis_output.iter().enumerate() {
            if let Some(output) = output {
                self.state.axis_positions[axis] = self.outputs_buf[*output];
            }
        }
        self.tree.joint_values(
            &self.state.axis_positions,
            &self.state.solver_outputs,
            &self.inputs_buf,
            &mut self.state.joint_values,
        );
        self.tree.evaluate_incremental(&self.state.joint_values, &mut self.pose);
        self.pose.write_isometries(&mut self.state.link_poses);
        let part = self.tree.part_frame(&self.pose);
        self.state.tool_pose = self.tree.tool_tip(&self.pose);
        self.state.tool_in_part = part.inverse().compose(&self.state.tool_pose);
        self.state.tool_axis_part = part.inverse().transform_vector(self.tree.tool_axis(&self.pose));
        true
    }

    pub(crate) fn board_index(&self, board: &BoardId) -> Option<usize> {
        self.state.boards.iter().position(|b| &b.board == board)
    }

    pub(crate) fn binding_index(&self, b: usize, actuator: bench_types::ActuatorId) -> Option<usize> {
        let board = &self.state.boards[b].board;
        self.state.actuators.iter().position(|a| a.actuator == actuator && &a.board == board)
    }

    /// Recomputes an actuator's physical position from its steps.
    pub(crate) fn update_position(&mut self, index: usize) {
        let binding = &self.def.actuators[index];
        let a = &mut self.state.actuators[index];
        a.position = a.base_position
            + steps_to_units(
                a.steps,
                a.steps_per_unit,
                f64::from(binding.direction_sign),
                binding.gear_ratio,
            );
    }

    pub(super) fn step(
        &mut self,
        b: usize,
        actuator: bench_types::ActuatorId,
        positive: bool,
        time: SimTime,
    ) {
        let Some(index) = self.binding_index(b, actuator) else {
            self.state.boards[b].unbound_steps += 1;
            return;
        };
        self.state.boards[b].steps_since_check += 1;
        let before = self.state.actuators[index].position;
        {
            let a = &mut self.state.actuators[index];
            a.last_direction_forward = positive;
            if positive {
                a.steps += 1;
                a.step_total_forward += 1;
            } else {
                a.steps -= 1;
                a.step_total_backward += 1;
            }
        }
        self.update_position(index);
        if let Some(extruder) = self.extruder_of[index] {
            let delta = self.state.actuators[index].position - before;
            self.feed_extruder(extruder, delta, time);
        } else {
            self.constrain_pulse(index, before);
            self.pose_dirty = true;
            self.steps_since_pose += 1;
        }
    }

    /// A first read of the latest probe command must return the level that command wrote.
    pub(super) fn check_probe_level(&mut self, slot: u8, observation: &InputObservation) {
        let wrong = self.state.inputs.iter().find(|input| {
            input.board.index() == slot
                && input.pin == Some(observation.pin)
                && input.written_at == Some(observation.requested_at)
                && input.authority != InputAuthority::FirmwareIdle
                && observation.level <= 1
                && u8::from(input.level) != observation.level
                && self.def.probes.iter().any(|probe| probe.input == input.input_id)
        });
        let Some(input) = wrong else { return };
        let subject = input.input_id.as_str().to_owned();
        let message = format!(
            "the firmware read level {} on probe pin {} after the bench wrote {}",
            observation.level,
            observation.pin.0,
            u8::from(input.level)
        );
        self.warn(PROBE_FALSE_TRIGGER, WarningSeverity::Caution, Some(subject), message);
    }

    pub(super) fn firmware_read(&mut self, slot: u8, pin: PinIndex, level: Option<bool>) {
        for input in self.state.inputs.iter_mut().filter(|i| i.board.index() == slot && i.pin == Some(pin)) {
            input.firmware_read = level;
        }
    }

    /// Pushes a warning output and logs it.
    pub(crate) fn warn(
        &mut self,
        code: &str,
        severity: WarningSeverity,
        subject: Option<String>,
        message: String,
    ) {
        let warning = Warning { code: code.to_owned(), severity, subject, message };
        self.log_warning(&warning);
        self.out.push(MachineOutput::Warning(warning));
    }

    pub(crate) fn log_warning(&self, warning: &Warning) {
        self.logger.log(LogEvent::ProcessWarning {
            code: warning.code.clone(),
            subject: warning.subject.clone(),
            message: warning.message.clone(),
        });
    }
}
