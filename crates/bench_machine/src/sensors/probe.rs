//! Probe attachment pose and the input driven by the contact model.
use crate::machine::{Machine, MachineOutput};
use crate::tree::TreePose;
use bench_config::definition::ProbeDefinition;
use bench_types::{Isometry3, SimTime};
use glam::DVec3;

/// Probe attachment and its pointing direction in the part frame.
pub struct ProbePlacement<'a> {
    /// Attachment pose.
    pub pose: Isometry3,
    /// Forward probe direction.
    pub direction: DVec3,
    /// Link carrying the probe.
    pub link: &'a str,
}

impl Machine {
    /// Probe attachment frame relative to the current workpiece frame.
    #[must_use]
    pub fn probe_in_part(&self, probe_id: &str) -> Option<ProbePlacement<'_>> {
        if !self.state.pose_valid {
            return None;
        }
        let probe = self.def.probes.iter().find(|probe| probe.probe_id == probe_id)?;
        self.probe_at(probe, &self.pose)
    }

    fn probe_at(&self, probe: &ProbeDefinition, tree_pose: &TreePose) -> Option<ProbePlacement<'_>> {
        let (attachment, axis, carrier) = if let Some(frame) = self.tree.named(&probe.attached_to) {
            let named = self.tree.named_frame(frame);
            (self.tree.frame(tree_pose, frame), named.axis, named.link)
        } else {
            let mount = self.def.tools.iter().find(|mount| mount.mount_id == probe.attached_to)?;
            let carrier = self.tree.link_index(mount.attached_to.as_str())?;
            (tree_pose.link(carrier), DVec3::from_array(mount.tool_axis), carrier)
        };
        let part = self.tree.part_frame(tree_pose);
        let pose = part.inverse().compose(&attachment);
        let direction = pose.transform_vector(axis).try_normalize()?;
        let link = self.tree.links().get(usize::from(carrier.0))?.link_id.as_str();
        Some(ProbePlacement { pose, direction, link })
    }

    /// Largest local movement of the sensing point from one bound motor step, in millimetres.
    /// With a setter, the point is the tool tip relative to the setter and the argument adds the
    /// physical tip extension to the configured tool reference. Otherwise the point is on the
    /// probe attachment and the displacement is relative to the stock.
    #[must_use]
    pub fn probe_step_mm(
        &self,
        probe: &ProbeDefinition,
        setter_extension: Option<f64>,
        contact: DVec3,
    ) -> Option<f64> {
        if !self.state.pose_valid {
            return None;
        }
        let placement = self.probe_at(probe, &self.pose)?;
        let on_probe = placement.pose.inverse().transform_point(contact);
        let point = |tree_pose: &TreePose| {
            let placement = self.probe_at(probe, tree_pose)?;
            if let Some(extension) = setter_extension {
                let tool =
                    self.tree.tool_tip(tree_pose).translation + self.tree.tool_axis(tree_pose) * extension;
                let part = self.tree.part_frame(tree_pose).inverse().transform_point(tool);
                Some(placement.pose.inverse().transform_point(part))
            } else {
                Some(placement.pose.transform_point(on_probe))
            }
        };
        let nominal = point(&self.pose)?;
        let mut inputs = self.inputs_buf.clone();
        let mut outputs = self.outputs_buf.clone();
        let mut axes = self.state.axis_positions.clone();
        let mut joints = self.state.joint_values.clone();
        let mut pose = self.tree.new_pose();
        let mut max_step = None::<f64>;
        for (index, slot) in self.solver_slot.iter().enumerate() {
            let Some(slot) = *slot else { continue };
            let state = &self.state.actuators[index];
            let binding = &self.def.actuators[index];
            let scale = state.steps_per_unit * binding.gear_ratio;
            if !scale.is_finite() || scale <= 0.0 {
                return None;
            }
            let mut solved = false;
            for direction in [-1.0, 1.0] {
                inputs[slot] = state.position + direction / scale;
                if self.solver.forward(&inputs, &mut outputs).is_err() {
                    continue;
                }
                for (axis, output) in self.axis_output.iter().enumerate() {
                    if let Some(output) = *output {
                        axes[axis] = outputs[output];
                    }
                }
                self.tree.joint_values(&axes, &outputs, &inputs, &mut joints);
                self.tree.evaluate(&joints, &mut pose);
                let step = nominal.distance(point(&pose)?);
                max_step = Some(max_step.map_or(step, |max| max.max(step)));
                solved = true;
            }
            inputs[slot] = state.position;
            if !solved {
                return None;
            }
        }
        max_step
    }

    /// A moving collision or workholding link relative to the part frame.
    #[must_use]
    pub fn link_in_part(&self, link: &str) -> Option<Isometry3> {
        let index = self.tree.link_index(link)?;
        let part = self.tree.part_frame(&self.pose);
        Some(part.inverse().compose(&self.pose.link(index)))
    }

    /// Records the model's conditioned probe state, then drives its configured input at the given time.
    pub fn set_probe_contact(&mut self, probe_id: &str, triggered: bool, at: SimTime) -> &[MachineOutput] {
        self.out.clear();
        self.out.append(&mut self.pending);
        let Some(index) = self.def.probes.iter().position(|probe| probe.probe_id == probe_id) else {
            return &self.out;
        };
        let probe = &mut self.state.probes[index];
        if probe.triggered != triggered {
            probe.triggered = triggered;
            let input_id = &self.def.probes[index].input;
            if let Some(input) = self.def.inputs.iter().position(|input| &input.input_id == input_id) {
                self.drive_input(input, triggered, at);
            }
        }
        &self.out
    }
}
