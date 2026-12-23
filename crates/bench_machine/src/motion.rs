//! How the machine feeds its [`Segmenter`]: a pose sample after every pose update, the tool state after every
//! peripheral or tool event, and time after every other event. The pose oracle re-runs Stage A and Stage B on
//! interpolated actuator coordinates with its own buffers, so the machine's state is never disturbed.
use crate::machine::{Machine, MachineOutput};
use crate::segmenter::{MotionSample, PoseOracle, SegmentToolState, Segmenter, ToolMotionSegment};
use crate::solver::KinematicsSolver;
use crate::state::PeripheralData;
use crate::tree::{JointDrive, JointKind, KinematicTree, TreePose};
use bench_config::definition::{HeaterKind, PeripheralDefinition, RelayPurpose, ServoPurpose};
use bench_types::{Isometry3, SimTime};
use smallvec::SmallVec;

/// Scratch buffers of the pose oracle.
#[derive(Debug, Clone)]
pub(crate) struct OracleBuffers {
    outputs: Vec<f64>,
    axes: Vec<f64>,
    joints: Vec<f64>,
    pose: TreePose,
    /// Whether straight actuator motion is straight tool motion.
    linear: bool,
}

impl OracleBuffers {
    pub(crate) fn new(tree: &KinematicTree, outputs: usize, axes: usize) -> Self {
        // Moving revolute joints bend the tool path (so do non-linear solvers, checked by the oracle).
        let linear = !tree.joints().iter().any(|j| {
            matches!(j.kind, JointKind::Revolute { .. }) && !matches!(j.driven_by, JointDrive::Constant(_))
        });
        Self {
            outputs: vec![0.0; outputs],
            axes: vec![0.0; axes],
            joints: vec![0.0; tree.joints().len()],
            pose: tree.new_pose(),
            linear,
        }
    }
}

struct MachineOracle<'a> {
    solver: &'a dyn KinematicsSolver,
    tree: &'a KinematicTree,
    axis_output: &'a [Option<usize>],
    buffers: &'a mut OracleBuffers,
}

impl PoseOracle for MachineOracle<'_> {
    fn is_linear(&self) -> bool {
        self.buffers.linear && self.solver.is_linear()
    }

    fn pose_at(&mut self, actuators: &[f64]) -> Option<(Isometry3, Isometry3)> {
        let b = &mut *self.buffers;
        self.solver.forward(actuators, &mut b.outputs).ok()?;
        for (axis, output) in self.axis_output.iter().enumerate() {
            if let Some(output) = output {
                b.axes[axis] = b.outputs[*output];
            }
        }
        self.tree.joint_values(&b.axes, &b.outputs, actuators, &mut b.joints);
        self.tree.evaluate(&b.joints, &mut b.pose);
        let tool = self.tree.tool_tip(&b.pose);
        let part = self.tree.part_frame(&b.pose);
        Some((part.inverse().compose(&tool), tool))
    }
}

impl Machine {
    /// Runs `f` with the segmenter, an oracle over the machine's solver and tree, and a segment buffer, then
    /// moves the emitted segments to the machine's output.
    fn with_segmenter(
        &mut self,
        f: impl FnOnce(&mut Segmenter, &mut dyn PoseOracle, &mut Vec<ToolMotionSegment>),
    ) {
        let mut segments = Vec::new();
        self.oracle.axes.copy_from_slice(&self.state.axis_positions);
        let mut oracle = MachineOracle {
            solver: self.solver.as_ref(),
            tree: &self.tree,
            axis_output: &self.axis_output,
            buffers: &mut self.oracle,
        };
        f(&mut self.segmenter, &mut oracle, &mut segments);
        self.out.extend(segments.into_iter().map(|s| MachineOutput::Segment(Box::new(s))));
    }

    /// Feeds the current pose (just recomputed) to the segmenter.
    pub(crate) fn push_motion_sample(&mut self) {
        self.push_motion_sample_with_feed(&[]);
    }

    pub(crate) fn push_motion_sample_with_feed(&mut self, feeding: &[usize]) {
        let active: SmallVec<[usize; 2]> = feeding
            .iter()
            .filter_map(|id| self.extruders.iter().position(|p| p == id))
            .collect();
        let time = self.state.time;
        let extruders: SmallVec<[f64; 4]> = self
            .extruders
            .iter()
            .map(|&p| match self.state.peripherals[p].data {
                PeripheralData::Extruder { filament_fed_mm, .. } => filament_fed_mm,
                _ => 0.0,
            })
            .collect();
        let part = self.state.tool_in_part;
        let machine_pose = self.state.tool_pose;
        // Moved out and back instead of cloned: the segmenter's oracle never reads `inputs_buf`.
        let actuators = std::mem::take(&mut self.inputs_buf);
        self.with_segmenter(|segmenter, oracle, segments| {
            let sample = MotionSample {
                time,
                part,
                machine: machine_pose,
                actuators: &actuators,
                extruders: &extruders,
            };
            segmenter.push_with_feed(&sample, &active, oracle, segments);
        });
        self.inputs_buf = actuators;
    }

    /// Lets time pass in the segmenter (a pause longer than the idle gap becomes a `Dwell`).
    pub(crate) fn advance_motion(&mut self, time: SimTime) {
        self.with_segmenter(|segmenter, oracle, segments| segmenter.advance(time, oracle, segments));
    }

    /// Gives the segmenter the tool state after a peripheral or tool event at `time`; a change closes the open
    /// segment at `time` with the previous state.
    pub(crate) fn update_tool_state(&mut self, time: SimTime) {
        // Unsupported release can leave a tool in the bore until it falls.
        // Presence alone must never supply a cutter to the milling process.
        let mut tool = SegmentToolState::default();
        if !self.atc.open && self.atc.stroke.is_none() && self.atc.engagement.is_none()
            && self.selection_matches_holder()
        {
            tool.tool.clone_from(&self.state.active_tool);
            if tool.tool.is_some() {
                tool.assembly_id = self.state.assemblies.iter()
                    .find(|a| a.owner == bench_types::snapshot::AssemblyOwner::Spindle)
                    .map(|a| a.assembly_id.clone());
            }
        }
        if let Some(curve) = self.models.iter().find_map(|m| m.spindle_curve()) {
            tool.spindle = curve;
        }
        for peripheral in &self.state.peripherals {
            if let PeripheralData::Laser { firing: true, power_w, .. } = peripheral.data {
                #[allow(clippy::cast_possible_truncation)]
                let power = power_w as f32;
                tool.laser_power = power;
                break;
            }
        }
        tool.pen_down = self.pen_down();
        let (hotend_c, bed_c) = self.temperatures();
        self.segmenter.set_thermal(hotend_c, bed_c);
        self.with_segmenter(|segmenter, oracle, segments| {
            segmenter.set_tool_state(time, tool, oracle, segments);
        });
    }

    /// The state of the first pen actuator: a pen-lift servo with a down range (an unpowered servo holds the pen
    /// up) or a pen solenoid.
    fn pen_down(&self) -> Option<bool> {
        self.def.peripherals.iter().zip(&self.state.peripherals).find_map(|(definition, state)| {
            match (definition, &state.data) {
                (PeripheralDefinition::Servo(servo), PeripheralData::Servo { angle_deg, duty }) => {
                    let [low, high] = servo.pen_down_range_deg?;
                    let angle = *angle_deg;
                    (servo.purpose == ServoPurpose::PenLift)
                        .then_some(*duty > 0.0 && angle >= low && angle <= high)
                }
                (PeripheralDefinition::Relay(relay), PeripheralData::Relay { on }) => {
                    (relay.purpose == RelayPurpose::PenSolenoid).then_some(*on)
                }
                _ => None,
            }
        })
    }

    /// Reported hot-end temperature per extruder (definition order) and bed temperature.
    fn temperatures(&self) -> (SmallVec<[Option<f32>; 2]>, Option<f32>) {
        let reading = |id: &str| match self.state.peripheral(id) {
            Some(PeripheralData::Heater { celsius, reported: true, .. }) => Some(*celsius),
            _ => None,
        };
        let hotend = self
            .extruders
            .iter()
            .map(|&p| match &self.def.peripherals[p] {
                PeripheralDefinition::Extruder(e) => reading(&e.hotend),
                _ => None,
            })
            .collect();
        let bed = self.def.peripherals.iter().find_map(|p| match p {
            PeripheralDefinition::Heater(h) if h.kind == HeaterKind::Bed => Some(reading(&h.peripheral_id)),
            _ => None,
        });
        (hotend, bed.flatten())
    }

    /// Closes the open motion segment (end of stream, before a jump), after bringing a pose left stale by the
    /// last steps up to date. The output is valid until the next call.
    pub fn flush_motion(&mut self) -> &[MachineOutput] {
        self.out.clear();
        self.out.append(&mut self.pending);
        if self.pose_dirty {
            self.refresh_pose();
        }
        self.with_segmenter(|segmenter, oracle, segments| segmenter.flush(oracle, segments));
        &self.out
    }
}
