//! Configure, validate and activate the machine definition for a simulator.
use super::{no_definition, RestartPolicy, Simulation};
use crate::definition::{self, Loaded};
use crate::sink::ReturnOp;
use bench_config::definition::ProcessKind;
use bench_machine::Machine;
use bench_types::{snapshot::CommandError, warning, LogEvent, Warning};
use std::sync::Arc;

impl Simulation {
    pub(crate) fn set_mesh_data_dir(&mut self, data_dir: &std::path::Path) {
        data_dir.clone_into(&mut self.mesh_data_dir);
    }

    fn load_collision_meshes(&mut self) {
        let Some(loaded) = self.setup.as_ref() else { return };
        let (assets, warnings) =
            super::probes::CollisionMeshes::load(&self.mesh_data_dir, &loaded.definition);
        self.collision_meshes = assets;
        for warning in warnings {
            self.warn(warning);
        }
    }

    /// Sets what a board restart does to the workpiece.
    pub fn set_restart_policy(&mut self, policy: RestartPolicy) {
        self.restart_policy = policy;
    }

    /// Applies the server's resolution defaults (a `SetPolicy` command) before the first workpiece exists.
    pub fn apply_resolution_defaults(&mut self, json: &str) -> Result<(), CommandError> {
        self.host.resolution_command(json, 0).map(|_| ())
    }

    /// Applies the server's pace defaults (a `SetFlow` command) before the first grant.
    pub fn apply_flow_defaults(&mut self, json: &str) -> Result<(), CommandError> {
        let command: bench_types::resolution::ResolutionCommand = serde_json::from_str(json)
            .map_err(|error| CommandError::new("command.invalid_argument", error.to_string()))?;
        let bench_types::resolution::ResolutionCommand::SetFlow { patch } = command else {
            return Err(CommandError::new("command.invalid_argument", "not a SetFlow command"));
        };
        let config = crate::flow_control::apply_pace_patch(*self.flow.config(), &patch)
            .map_err(|reason| CommandError::new("command.invalid_argument", reason))?;
        self.flow.set_config(config);
        Ok(())
    }

    pub(crate) fn set_strict_compatibility(&mut self, strict: bool) {
        self.strict_compatibility = strict;
    }

    pub(crate) fn set_boot_errors(&mut self, slot: u8, errors: &[String]) {
        let Some(track) = self.boards.iter_mut().find(|board| board.slot == slot) else { return };
        track.boot_compatible = Some(errors.is_empty());
        let subject = track.board.as_str().to_owned();
        self.flow_sampled_ms = None;
        self.publish.mark_dirty();
        if !errors.is_empty() {
            self.warn(Warning {
                code: warning::SESSION_CONFIG_INCOMPATIBLE.into(),
                severity: crate::snapshot::severity_of(warning::SESSION_CONFIG_INCOMPATIBLE),
                subject: Some(subject),
                message: errors.join("\n"),
            });
        } else if track.declarations_compatible {
            self.warnings.remove(warning::SESSION_CONFIG_INCOMPATIBLE, &subject);
        }
    }

    pub(super) fn compatibility_blocked(&self) -> bool {
        self.strict_compatibility
            && !self.is_replay
            && self
                .boards
                .iter()
                .any(|board| board.boot_compatible != Some(true) || !board.declarations_compatible)
    }

    pub(crate) fn reset_for_replay_seek(&mut self) -> Result<(), CommandError> {
        let loaded = self.setup.as_ref().ok_or_else(no_definition)?;
        let machine = definition::build(loaded, Arc::clone(&self.logger))
            .map_err(|reason| CommandError::new("command.definition_invalid", reason))?;
        self.host.reset_active()?;
        self.activate(machine);
        self.boards.clear();
        self.pending.clear();
        self.segments.clear();
        self.initial_motion = None;
        self.path.clear();
        self.part_trace.clear();
        self.warnings.rewind();
        self.timeline = crate::timeline::Timeline::default();
        self.probe_results = super::probes::ProbeLog::default();
        self.counters = super::SnapshotCounters::default();
        self.paused = true;
        self.publish.mark_dirty();
        Ok(())
    }

    /// Applies a `Configure`: an empty definition keeps passthrough; an invalid one leaves the session failed
    /// (no grants); a valid one builds the machine and makes every board declare again.
    pub fn configure(&mut self, machine_id: &str, generation: u32, definition_json: &str) {
        self.path.clear();
        self.part_trace.clear();
        self.machine_id = machine_id.into();
        self.generation = generation;
        self.failed = None;
        self.machine = None;
        self.input_history_epoch += 1;
        self.setup = None;
        self.collision_meshes = super::probes::CollisionMeshes::default();
        match definition::parse(definition_json) {
            Ok(None) => {}
            Ok(Some(loaded)) => {
                self.setup = Some(loaded);
                self.load_collision_meshes();
                self.rebuild();
            }
            Err(reason) => self.refuse(format!("definition JSON: {reason}")),
        }
        self.redeclare_all();
        self.publish.mark_dirty();
    }

    pub(super) fn rebuild(&mut self) {
        let Some(loaded) = &self.setup else { return };
        match definition::build(loaded, Arc::clone(&self.logger)) {
            Ok(machine) => self.activate(machine),
            Err(reason) => self.refuse(reason),
        }
    }

    fn activate(&mut self, machine: Machine) {
        let Some(loaded) = &self.setup else { return };
        let tool_axis = loaded.definition.tools.first().map_or([0.0, 0.0, -1.0], |mount| mount.tool_axis);
        self.host.set_tool_axis(tool_axis);
        self.host.set_plot_sheet(loaded.definition.plot_sheet);
        self.host.set_milling(&loaded.definition.milling.clone().unwrap_or_default());
        let materials = &self.host.libraries().materials;
        let extruders = crate::process_setup::extruders(&loaded.definition, machine.tree(), materials);
        self.host.set_extruders(extruders);
        self.host.set_lasers(crate::process_setup::lasers(&loaded.definition));
        self.host.set_cutouts_fall(crate::process_setup::cutouts_fall(&loaded.definition));
        self.host.set_fixtures(crate::process_setup::fixtures(&loaded.definition, machine.tree()));
        self.logger.log(LogEvent::SimulationStarted {
            machine_id: self.machine_id.clone(),
            generation: self.generation,
            axes: loaded.definition.axes.len() as u32,
            boards: loaded.boards.len() as u32,
        });
        self.machine = Some(machine);
        self.report_unmodelled_processes();
        self.refit_tool();
        self.input_history_epoch += 1;
        self.probes.clear();
        self.failed = None;
    }

    /// A custom process has no model: its tool moves but does nothing to the work.
    fn report_unmodelled_processes(&mut self) {
        let Some(loaded) = &self.setup else { return };
        let mounts: Vec<String> = loaded
            .definition
            .processes
            .iter()
            .filter(|selection| selection.process == ProcessKind::Custom)
            .map(|selection| selection.tool_mount.clone().unwrap_or_else(|| "machine".to_owned()))
            .collect();
        for mount in mounts {
            self.warn(Warning {
                code: warning::UNSUPPORTED_FEATURE.into(),
                severity: crate::snapshot::severity_of(warning::UNSUPPORTED_FEATURE),
                subject: Some(mount),
                message: "a custom process is selected: the bench has no model for it".to_owned(),
            });
        }
    }

    pub(super) fn apply_definition(&mut self, json: &str, revision: u64) -> Result<(), CommandError> {
        let prior = self.setup.as_ref().ok_or_else(no_definition)?;
        let invalid = |reason| CommandError::new("command.definition_invalid", reason);
        let definition: bench_config::MachineDefinition =
            serde_json::from_str(json).map_err(|error| invalid(error.to_string()))?;
        if definition.machine_id != prior.definition.machine_id {
            return Err(invalid("the new definition belongs to a different machine".into()));
        }
        if prior.machine_revision.is_some_and(|loaded| revision < loaded) {
            return Err(CommandError::new(
                "command.stale_revision",
                "the simulator already loaded a newer revision",
            ));
        }
        let loaded = Loaded {
            definition: Arc::new(definition),
            machine_revision: Some(revision),
            boards: prior.boards.clone(),
        };
        let machine = definition::build(&loaded, Arc::clone(&self.logger)).map_err(invalid)?;
        if let Some(previous) = &self.machine {
            let mut releases = std::collections::BTreeSet::new();
            for input in previous
                .state()
                .inputs
                .iter()
                .filter(|input| input.authority != bench_machine::state::InputAuthority::FirmwareIdle)
            {
                let Some(pin) = input.pin.filter(|_| input.written_at.is_some()) else { continue };
                let retained = machine
                    .state()
                    .inputs
                    .iter()
                    .any(|candidate| candidate.board == input.board && candidate.pin == Some(pin));
                if !retained && releases.insert((input.board.index(), pin.0)) {
                    self.pending.entry(input.board.index()).or_default().push(ReturnOp::ReleaseInput {
                        pin,
                        at_us: previous.state().time.0,
                        source_event: None,
                    });
                }
            }
        }
        self.setup = Some(loaded);
        self.load_collision_meshes();
        self.activate(machine);
        self.path.clear();
        self.part_trace.clear();
        self.redeclare_all();
        Ok(())
    }

    fn refuse(&mut self, reason: String) {
        self.logger
            .log(LogEvent::SimulationRefused { machine_id: self.machine_id.clone(), reason: reason.clone() });
        self.machine = None;
        self.input_history_epoch += 1;
        self.failed = Some(reason);
    }
}
