//! Drawbar tool changes (spec 05 5.8), for a changer with `sequence_hint = drawbar_cycle`. The host software or
//! a macro does the motion; the bench watches the drawbar output and the spindle position, moves the tool
//! between spindle and slot and warns about unsafe or impossible steps. The slot position specifies the nominal tool point
//! at engagement. Horizontal and vertical errors are checked independently. The bench also drives the tool-present and tool-clamped
//! inputs from the spindle's content, for every kind of changer.
mod fork;
mod inventory;
mod stroke;

use crate::machine::Machine;
use crate::state::{InputAuthority, PeripheralData};
use bench_config::definition::{
    InputKind, PeripheralDefinition, ToolChangeSequence, ToolChangerDefinition, ToolChangerKind,
};
use bench_types::warning::WarningSeverity;
use bench_types::{BoardId, SimTime, ToolId};
use glam::DVec3;

/// Default distance from a slot's centre that still counts as at the slot, mm.
pub const SLOT_TOLERANCE_MM: f64 = 1.5;
/// Default distance an open spindle may move while a tool is inside, mm.
pub const RELEASE_MOVE_TOLERANCE_MM: f64 = 2.0;
/// How far from a slot's centre the rack's tool sensor still sees the tool, mm.
pub const SENSOR_REACH_MM: f64 = 5.0;
/// Default wait for the tool-present input after a clamp, seconds of simulated time.
pub const TOOL_PRESENT_TIMEOUT_S: f64 = 30.0;

/// Run state of the (first) tool changer of the definition.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ToolChangerRun {
    /// What each slot holds now, in definition order.
    pub slots: Vec<Option<ToolId>>,
    /// Whether the drawbar output last seen was open.
    pub open: bool,
    /// Tool number of the last `M6 T<n>` that has not been picked up yet.
    pub requested: Option<i16>,
    /// Spindle position at which the collet opened with the tool still inside.
    held_open_at: Option<DVec3>,
    /// Slot the spindle's tool came from.
    home: Option<usize>,
    /// When the tool-present input must have risen.
    present_deadline: Option<SimTime>,
    // Stored in the optional checkpoint tail so older sessions still decode.
    #[serde(skip)]
    pub(crate) stroke: Option<stroke::Stroke>,
    /// Released assemblies indexed by their reserved home.
    #[serde(skip)]
    pub(crate) detached: std::collections::BTreeMap<usize, [f64; 3]>,
    #[serde(skip)]
    pub(crate) engagement: Option<fork::Engagement>,
}

impl ToolChangerRun {
    pub(crate) fn new(peripherals: &[PeripheralDefinition]) -> Self {
        let Some(changer) = first(peripherals) else { return Self::default() };
        // A default spindle cutter has no known home. A library id describes
        // a type and can be shared by several independently occupied slots.
        let slots = changer
            .slots
            .iter()
            .map(|slot| slot.tool_id.clone().filter(|_| slot.occupied))
            .collect();
        Self { slots, ..Self::default() }
    }
}

fn first(peripherals: &[PeripheralDefinition]) -> Option<&ToolChangerDefinition> {
    peripherals.iter().find_map(|p| match p {
        PeripheralDefinition::ToolChanger(changer) => Some(changer),
        _ => None,
    })
}

/// Converts between programmed pocket coordinates and carrier-local millimetres.
/// Each translating table axis reverses that coordinate once in either direction.
#[must_use]
pub fn carrier_signs(
    definition: &bench_config::MachineDefinition,
    changer: &ToolChangerDefinition,
) -> Option<DVec3> {
    let Some(link) = &changer.attached_to else { return Some(DVec3::ONE) };
    let mut sign = DVec3::ONE;
    let mut id = link;
    let tree = &definition.tree;
    for _ in 0..tree.links.len() {
        let carrier = tree.links.iter().find(|item| &item.link_id == id)?;
        let Some(parent) = &carrier.parent_joint else { return Some(sign) };
        let joint = tree.joints.iter().find(|item| &item.joint_id == parent)?;
        if joint.kind == bench_config::definition::JointKind::Prismatic {
            for (axis, component) in joint.axis_in_parent.iter().enumerate() {
                if *component != 0.0 {
                    sign[axis] = -1.0;
                }
            }
        }
        id = &joint.parent_link;
    }
    None
}

impl Machine {
    /// Whether a controller restart retains the physical rack and spindle.
    #[must_use]
    pub fn has_physical_forks(&self) -> bool {
        first(&self.def.peripherals).is_some_and(|rack| rack.fork.is_some())
    }

    /// A clamp can capture the wrong physical holder. Its presence sensor
    /// still rises, but the process must wait for a matching selection.
    pub(crate) fn selection_matches_holder(&self) -> bool {
        let (Some(home), Some(number)) = (self.atc.home, self.state.selected_tool_number) else {
            return true;
        };
        first(&self.def.peripherals).is_none_or(|rack| {
            rack.fork.is_none() || rack.selected_pocket(number) == Some(home)
        })
    }

    pub(crate) fn restore_fork_after_reset(&mut self, previous: crate::state::MachineState) {
        // A new firmware generation starts counting steps at the physical position.
        // Keep the seat constraint, dropped objects and drawbar position together.
        for (axis, old) in self.state.actuators.iter_mut().zip(previous.actuators) {
            axis.position = old.position;
            axis.base_position = old.position;
        }
        self.state.active_tool = previous.active_tool;
        self.state.selected_tool_number = previous.selected_tool_number;
        self.state.drawbar_fraction = previous.drawbar_fraction;
        if let Some(stroke) = &mut self.atc.stroke {
            stroke.rebase(previous.time);
        }
        self.atc.requested = None;
        self.atc.present_deadline = None;
        let Some(rack) = self.changer() else { return };
        for (device, old) in self.state.peripherals.iter_mut().zip(previous.peripherals) {
            if device.peripheral_id == rack.peripheral_id {
                device.data = old.data;
            }
        }
        self.sync_tool_changer(&rack.peripheral_id, self.state.time);
    }

    fn changer(&self) -> Option<ToolChangerDefinition> {
        first(&self.def.peripherals).cloned()
    }

    fn atc_warn(&mut self, code: &str, severity: WarningSeverity, changer: &str, message: String) {
        self.warn(code, severity, Some(changer.to_owned()), message);
    }

    fn spindle_on(&self) -> bool {
        self.state.peripherals.iter().any(|p| {
            matches!(p.data, PeripheralData::Spindle { rpm_target, rpm_actual, .. }
                if rpm_target > 0.0 || rpm_actual.abs() >= 1.0)
        })
    }

    /// Slot coordinates are programmed in machine axes. On a moving rack the
    /// carrier travels towards the spindle, so its local coordinate has the
    /// opposite sign along each translating table axis.
    fn rack_point(&self, changer: &ToolChangerDefinition) -> Option<DVec3> {
        let tip = self.state.tool_pose.translation;
        let Some(link) = &changer.attached_to else { return Some(tip) };
        let index = self.tree.link_index(link.as_str())?;
        let local = self.pose.link(index).inverse().transform_point(tip);
        Some(local * carrier_signs(&self.def, changer)?)
    }

    fn slot_under_spindle(&mut self, changer: &ToolChangerDefinition) -> Result<Option<usize>, ()> {
        // A magazine pocket can meet the spindle only through an indexed
        // transfer station. Legacy slot coordinates describe no such motion.
        if changer.kind == ToolChangerKind::Carousel {
            self.atc_warn(
                "ATC_INDEX_UNAVAILABLE",
                WarningSeverity::Problem,
                &changer.peripheral_id,
                format!("{}: no indexed pocket at spindle {}", changer.peripheral_id, changer.spindle),
            );
            return Err(());
        }
        let Some(tip) = self.rack_point(changer) else { return Ok(None) };
        let tolerance = changer.slot_tolerance_mm.unwrap_or(SLOT_TOLERANCE_MM);
        let mut nearest = None;
        for (index, slot) in changer.slots.iter().enumerate() {
            let error = tip - DVec3::from_array(slot.position_mm);
            let radial = error.x.hypot(error.y);
            if radial <= tolerance && nearest.is_none_or(|(_, distance, _)| radial < distance) {
                nearest = Some((index, radial, error.z));
            }
        }
        let Some((index, _, depth)) = nearest else { return Ok(None) };
        let tolerance = changer.fork.map_or(tolerance, |fork| fork.axial_mm);
        if depth.abs() <= tolerance {
            return Ok(Some(index));
        }
        let slot = &changer.slots[index].slot_id;
        let message = format!("slot {slot}: axial error {depth} mm exceeds ±{tolerance} mm");
        self.atc_warn("ATC_DEPTH", WarningSeverity::Problem, &changer.peripheral_id, message);
        Err(())
    }

    /// Physical changes require a drawbar transition. Logical changers act on the record itself.
    pub(crate) fn change_tool(&mut self, number: i16) {
        let Some(changer) = self.changer() else { return };
        let id = changer.peripheral_id.clone();
        let unload = changer.is_unload(number);
        let slot = changer.selected_pocket(number);
        if changer.kind == ToolChangerKind::ManualPause {
            self.atc.requested = (!unload).then_some(number);
            let message = format!(
                "manual change to tool {number}: waiting for the drawbar to clamp it or for a hand load"
            );
            self.atc_warn("ATC_MANUAL_CHANGE_WAIT", WarningSeverity::Info, &id, message);
            return;
        }
        if changer.sequence_hint == ToolChangeSequence::DrawbarCycle {
            let held =
                slot.is_some_and(|index| self.atc.home == Some(index) && self.state.active_tool.is_some());
            let stored = slot.is_some_and(|index| self.atc.slots[index].is_some());
            if !unload && !held && !stored {
                let message = format!("tool {number} is not in the changer");
                self.atc_warn("ATC_TOOL_NOT_FOUND", WarningSeverity::Problem, &id, message);
                return;
            }
            self.atc.requested = (!unload && !held).then_some(number);
            return;
        }
        let tool = if unload {
            None
        } else {
            let stored = slot.map(|index| &changer.slots[index]).filter(|slot| slot.occupied);
            let Some(tool) = stored.and_then(|slot| slot.tool_id.clone()) else {
                let message = format!("tool {number} is not in the changer; the loaded tool stays");
                self.atc_warn("ATC_TOOL_NOT_FOUND", WarningSeverity::Problem, &id, message);
                return;
            };
            Some(tool)
        };
        if self.spindle_on() && tool != self.state.active_tool {
            let message = format!("tool {number} selected while the spindle is on");
            self.atc_warn("ATC_SPINDLE_RUNNING", WarningSeverity::Problem, &id, message);
        }
        self.atc.home = slot.filter(|_| tool.is_some());
        self.state.active_tool = tool;
        let time = self.state.time;
        self.sync_tool_changer(&id, time);
    }

    /// A hand tool change. Returns false, changing nothing, while the spindle runs.
    pub fn load_tool(&mut self, tool: Option<bench_types::ToolId>) -> bool {
        if self.spindle_on() || self.atc.engagement.is_some() || self.atc.stroke.is_some()
            || (self.has_physical_forks() && self.atc.home.is_some())
        {
            return false;
        }
        // A hand change has no board event. Finish outstanding steps with the old
        // tool and queue only the new outputs for the next apply or flush.
        let start = self.out.len();
        if self.pose_dirty {
            self.refresh_pose();
        }
        self.atc.home = None;
        self.state.active_tool = tool;
        self.atc.requested = None;
        if let Some(id) = self.changer().map(|changer| changer.peripheral_id.clone()) {
            let time = self.state.time;
            self.sync_tool_changer(&id, time);
        }
        self.update_tool_state(self.state.time);
        self.pending.extend(self.out.drain(start..));
        true
    }

    /// Follows the drawbar output after an event that may have switched a pin.
    pub(crate) fn follow_drawbar(&mut self, time: SimTime) {
        let Some(changer) = self.changer() else { return };
        let id = changer.peripheral_id.clone();
        let open = matches!(
            self.state.peripheral(&id),
            Some(PeripheralData::ToolChanger { drawbar_open: true, .. })
        );
        if changer.fork.is_some() && changer.drawbar_pin.is_some() {
            self.command_stroke(open, time, &id);
            self.check_tool_present(&changer, time);
            return;
        }
        self.finish_drawbar(&changer, open, time);
    }

    fn finish_drawbar(&mut self, changer: &ToolChangerDefinition, open: bool, time: SimTime) {
        let id = changer.peripheral_id.clone();
        if open != self.atc.open {
            self.atc.open = open;
            if changer.sequence_hint == ToolChangeSequence::DrawbarCycle
                && changer.kind != ToolChangerKind::ManualPause
            {
                if let Some(recovery) = self.fork_recovery() {
                    self.atc_warn("ATC_INTERFERENCE", WarningSeverity::Problem, &id, recovery.to_owned());
                } else if self.spindle_on() {
                    let step = if open { "released" } else { "clamped" };
                    let message = format!("drawbar {step} while the spindle is on");
                    self.atc_warn("ATC_SPINDLE_RUNNING", WarningSeverity::Problem, &id, message);
                    if open && self.state.active_tool.is_some() {
                        self.atc.held_open_at = Some(self.state.tool_pose.translation);
                    } else if !open {
                        self.atc.held_open_at = None;
                    }
                } else if open {
                    self.release_tool(&changer);
                } else {
                    self.clamp_tool(&changer, time);
                }
            }
            if changer.kind == ToolChangerKind::ManualPause && !open {
                self.finish_manual_change(&changer);
            }
            self.sync_tool_changer(&id, time);
        }
        self.check_tool_present(&changer, time);
    }

    fn release_tool(&mut self, changer: &ToolChangerDefinition) {
        self.atc.present_deadline = None;
        let Some(tool) = self.state.active_tool.clone() else { return };
        let id = &changer.peripheral_id;
        let tip = self.state.tool_pose.translation;
        let Ok(candidate) = self.slot_under_spindle(changer) else {
            self.atc.held_open_at = Some(tip);
            return;
        };
        let Some(slot) = candidate else {
            let message = format!("{} released away from every slot", tool.as_str());
            self.atc_warn("ATC_WRONG_SLOT", WarningSeverity::Caution, id, message);
            self.atc.held_open_at = Some(tip);
            return;
        };
        let name = &changer.slots[slot].slot_id;
        if self.atc.slots[slot].is_some() || self.atc.detached.contains_key(&slot) {
            let message = format!("{} released into slot {name}, which is occupied", tool.as_str());
            self.atc_warn("ATC_SLOT_OCCUPIED", WarningSeverity::Problem, id, message);
            self.atc.held_open_at = Some(tip);
        } else if self.atc.home.is_some_and(|home| home != slot) {
            let message = format!("{} released at slot {name}, which is not its slot", tool.as_str());
            self.atc_warn("ATC_WRONG_SLOT", WarningSeverity::Caution, id, message);
            self.atc.held_open_at = Some(tip);
        } else {
            self.engage_fork(changer, slot, true);
            self.atc.slots[slot] = Some(tool);
            self.atc.home = None;
            self.state.active_tool = None;
        }
    }

    fn clamp_tool(&mut self, changer: &ToolChangerDefinition, time: SimTime) {
        let id = &changer.peripheral_id;
        self.atc.held_open_at = None;
        if self.state.active_tool.is_none() {
            let Ok(candidate) = self.slot_under_spindle(changer) else { return };
            let Some(slot) = candidate else {
                let message = "drawbar clamped away from every slot with an empty spindle".to_owned();
                self.atc_warn("ATC_CLAMP_WITHOUT_TOOL", WarningSeverity::Problem, id, message);
                return;
            };
            let name = &changer.slots[slot].slot_id;
            let Some(tool) = self.atc.slots[slot].take() else {
                let message = format!("drawbar clamped at slot {name}, which is empty");
                self.atc_warn("ATC_TOOL_NOT_FOUND", WarningSeverity::Problem, id, message);
                return;
            };
            let pending = self.atc.requested.take();
            let selection = if changer.fork.is_some() { self.state.selected_tool_number } else { pending };
            if let Some(number) = selection {
                if changer.selected_pocket(number) != Some(slot) {
                    let message = format!("tool {number} was selected but slot {name} was picked up");
                    self.atc_warn("ATC_WRONG_SLOT", WarningSeverity::Caution, id, message);
                }
            }
            self.engage_fork(changer, slot, false);
            self.atc.home = Some(slot);
            self.state.active_tool = Some(tool);
        }
        let timeout = changer.tool_present_timeout_s.unwrap_or(TOOL_PRESENT_TIMEOUT_S);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let wait_us = (timeout.max(0.0) * 1e6) as u64;
        self.atc.present_deadline = Some(SimTime(time.0.saturating_add(wait_us)));
    }

    /// A manual change ends when the drawbar clamps: the operator put in the requested tool.
    fn finish_manual_change(&mut self, changer: &ToolChangerDefinition) {
        let Some(number) = self.atc.requested.take() else { return };
        let tool = changer
            .selected_pocket(number)
            .and_then(|index| changer.slots.get(index))
            .and_then(|slot| slot.tool_id.clone());
        if let Some(tool) = tool {
            self.state.active_tool = Some(tool);
        } else {
            let message = format!("tool {number} has no entry in the changer; load it by hand");
            self.atc_warn("ATC_TOOL_NOT_FOUND", WarningSeverity::Problem, &changer.peripheral_id, message);
        }
    }

    /// The tool-present input normally follows the spindle at once; it stays low only when a user holds it.
    fn check_tool_present(&mut self, changer: &ToolChangerDefinition, time: SimTime) {
        let Some(deadline) = self.atc.present_deadline else { return };
        let held_low = self.def.inputs.iter().zip(&self.state.inputs).any(|(definition, state)| {
            matches!(&definition.kind, InputKind::ToolPresent { changer_id } if changer_id == &changer.peripheral_id)
                && matches!(state.authority, InputAuthority::User(level) if level != definition.active_level)
        });
        if !held_low {
            self.atc.present_deadline = None;
        } else if time >= deadline {
            self.atc.present_deadline = None;
            let message = "the tool-present input did not rise after the clamp".to_owned();
            self.atc_warn(
                "ATC_NO_TOOL_PRESENT_SIGNAL",
                WarningSeverity::Caution,
                &changer.peripheral_id,
                message,
            );
        }
    }

    /// Reports an open spindle that carried its tool away.
    pub(crate) fn check_open_spindle(&mut self) {
        let Some(from) = self.atc.held_open_at else { return };
        let Some(changer) = self.changer() else { return };
        let tolerance = changer.release_move_tolerance_mm.unwrap_or(RELEASE_MOVE_TOLERANCE_MM);
        if self.state.tool_pose.translation.distance(from) <= tolerance {
            return;
        }
        let Some(tool) = self.state.active_tool.take() else { return };
        let id = &changer.peripheral_id;
        if let Some(peripheral) = self.state.peripherals.iter_mut().find(|p| &p.peripheral_id == id) {
            if let PeripheralData::ToolChanger { dropped, .. } = &mut peripheral.data {
                dropped.push((tool.clone(), from.to_array()));
            }
        }
        self.atc.held_open_at = None;
        if let Some(home) = self.atc.home.take() {
            self.atc.detached.insert(home, from.to_array());
        }
        let message = format!("moved with the collet open: {} dropped", tool.as_str());
        self.atc_warn("ATC_MOVE_WHILE_RELEASED", WarningSeverity::Problem, &changer.peripheral_id, message);
        let time = self.state.time;
        self.sync_tool_changer(&changer.peripheral_id, time);
        self.update_tool_state(time);
    }

    /// Follows the motors and positions that drive inputs and the drawbar: motor switches, the rack's tool
    /// sensor and a motor-driven collet.
    pub(crate) fn follow_motors(&mut self, time: SimTime) {
        for index in 0..self.def.inputs.len() {
            let active = match &self.def.inputs[index].kind {
                InputKind::MotorSwitch { actuator, at_or_above } => {
                    let board = &self.state.inputs[index].board;
                    match self.motor_travel(board, *actuator) {
                        Some(travel) => travel >= *at_or_above,
                        None => continue,
                    }
                }
                InputKind::SlotOccupied { .. } => {
                    let Some(changer) = self.changer() else { continue };
                    let Some(tip) = self.rack_point(&changer) else { continue };
                    changer.slots.iter().zip(&self.atc.slots).any(|(slot, tool)| {
                        tool.is_some()
                            && (slot.position_mm[0] - tip.x).hypot(slot.position_mm[1] - tip.y) <= SENSOR_REACH_MM
                    })
                }
                _ => continue,
            };
            if self.state.inputs[index].active != active {
                self.drive_input(index, active, time);
            }
        }
        let Some(changer) = self.changer() else { return };
        let Some(motor) = changer.drawbar_motor else { return };
        let Some(spindle_board) = self.state.actuators.iter().find(|a| a.actuator.0 == motor.actuator) else {
            return;
        };
        let open = spindle_board.position - spindle_board.base_position < motor.released_below;
        if open == self.atc.open {
            return;
        }
        if let Some(PeripheralData::ToolChanger { drawbar_open, .. }) =
            self.state.peripherals.iter_mut().find(|p| p.peripheral_id == changer.peripheral_id).map(|p| &mut p.data)
        {
            *drawbar_open = open;
        }
        self.follow_drawbar(time);
        self.update_tool_state(time);
    }

    fn motor_travel(&self, board: &BoardId, actuator: u8) -> Option<f64> {
        self.state
            .actuators
            .iter()
            .find(|a| a.board == *board && a.actuator.0 == actuator)
            .map(|a| a.position - a.base_position)
    }

    pub(crate) fn publish_loaded_slot(&mut self) {
        self.state.loaded_slot = self.atc.home.and_then(|index| u16::try_from(index + 1).ok());
        self.publish_assemblies();
    }

    /// Publishes the spindle's content: the changer's state and the inputs that follow it.
    fn sync_tool_changer(&mut self, changer: &str, time: SimTime) {
        self.publish_loaded_slot();
        let loaded = self.state.active_tool.clone();
        if let Some(index) = self.state.peripherals.iter().position(|p| p.peripheral_id == changer) {
            if let PeripheralData::ToolChanger { loaded_tool, .. } = &mut self.state.peripherals[index].data {
                loaded_tool.clone_from(&loaded);
            }
        }
        for index in 0..self.def.inputs.len() {
            let active = match &self.def.inputs[index].kind {
                InputKind::ToolPresent { changer_id } if changer_id == changer => loaded.is_some(),
                InputKind::ToolClamped { changer_id } if changer_id == changer => !self.atc.open && self.atc.stroke.is_none(),
                _ => continue,
            };
            if self.state.inputs[index].active != active {
                self.drive_input(index, active, time);
            }
        }
    }
}
