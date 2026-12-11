//! The machine section of a session checkpoint: everything that applying the same events again would rebuild
//! and that the definition does not already give.
use crate::declarations::Declarations;
use crate::machine::{Machine, MachineOutput};
use crate::segmenter::Segmenter;
use crate::sensors::inputs::InputHistory;
use crate::sensors::SensorTracker;
use crate::state::MachineState;
use crate::tool_changer::ToolChangerRun;
use bench_types::SimTime;
use serde::{Deserialize, Serialize};

/// Borrowed when written, owned when read; the field order is the format.
#[derive(Serialize)]
struct Written<'a> {
    state: &'a MachineState,
    declarations: &'a [Declarations],
    firmware_origin: &'a [f64],
    segmenter: &'a Segmenter,
    sensors: &'a SensorTracker,
    atc: &'a ToolChangerRun,
    input_history: &'a InputHistory,
    pose_dirty: bool,
    steps_since_pose: u32,
    last_pose_time: SimTime,
    invalid_warned: bool,
    last_mismatch_warning: &'a [Option<SimTime>],
    pending: &'a [MachineOutput],
    models: Vec<Vec<u8>>,
    /// The solver's last inputs and outputs: probe resolution is measured around them.
    solver_inputs: &'a [f64],
    solver_outputs: &'a [f64],
}

#[derive(Deserialize)]
struct Read {
    state: MachineState,
    declarations: Vec<Declarations>,
    firmware_origin: Vec<f64>,
    segmenter: Segmenter,
    sensors: SensorTracker,
    atc: ToolChangerRun,
    input_history: InputHistory,
    pose_dirty: bool,
    steps_since_pose: u32,
    last_pose_time: SimTime,
    invalid_warned: bool,
    last_mismatch_warning: Vec<Option<SimTime>>,
    pending: Vec<MachineOutput>,
    models: Vec<Vec<u8>>,
    solver_inputs: Vec<f64>,
    solver_outputs: Vec<f64>,
}

impl Machine {
    /// The machine's changeable state; `None` if some part cannot be written.
    #[must_use]
    pub fn save_state(&self) -> Option<Vec<u8>> {
        let models = self.models.iter().map(|model| model.save_state()).collect::<Option<Vec<_>>>()?;
        postcard::to_stdvec(&Written {
            state: &self.state,
            declarations: &self.declarations,
            firmware_origin: &self.firmware_origin,
            segmenter: &self.segmenter,
            sensors: &self.sensors,
            atc: &self.atc,
            input_history: &self.input_history,
            pose_dirty: self.pose_dirty,
            steps_since_pose: self.steps_since_pose,
            last_pose_time: self.last_pose_time,
            invalid_warned: self.invalid_warned,
            last_mismatch_warning: &self.last_mismatch_warning,
            pending: &self.pending,
            models,
            solver_inputs: &self.inputs_buf,
            solver_outputs: &self.outputs_buf,
        })
        .ok()
    }

    /// Restores [`Machine::save_state`] into a machine built from the same definition and boards. On `false`
    /// the machine may be partly restored and must be rebuilt.
    #[must_use]
    pub fn load_state(&mut self, bytes: &[u8]) -> bool {
        let Ok(read) = postcard::from_bytes::<Read>(bytes) else { return false };
        let fits = read.models.len() == self.models.len()
            && read.solver_inputs.len() == self.inputs_buf.len()
            && read.solver_outputs.len() == self.outputs_buf.len()
            && read.state.actuators.len() == self.state.actuators.len()
            && read.state.joint_values.len() == self.state.joint_values.len();
        if !fits || !self.models.iter_mut().zip(&read.models).all(|(model, saved)| model.load_state(saved)) {
            return false;
        }
        self.state = read.state;
        self.declarations = read.declarations;
        self.firmware_origin = read.firmware_origin;
        self.segmenter = read.segmenter;
        self.sensors = read.sensors;
        self.atc = read.atc;
        self.input_history = read.input_history;
        self.pose_dirty = read.pose_dirty;
        self.steps_since_pose = read.steps_since_pose;
        self.last_pose_time = read.last_pose_time;
        self.invalid_warned = read.invalid_warned;
        self.last_mismatch_warning = read.last_mismatch_warning;
        self.pending = read.pending;
        self.inputs_buf = read.solver_inputs;
        self.outputs_buf = read.solver_outputs;
        self.rebind();
        // The link poses are in the state; the tree's working pose follows the joint values.
        self.tree.evaluate_incremental(&self.state.joint_values, &mut self.pose);
        true
    }
}
