//! Drawbar tool changes (spec 05 5.8), for a changer with `sequence_hint = drawbar_cycle`. The host software or
//! a macro does the motion; the bench watches the drawbar output and the spindle position, moves the tool
//! between spindle and slot and warns about unsafe or impossible steps. Positions are compared in the machine
//! XY plane: the height over a slot is not checked. The bench also drives the tool-present and tool-clamped
//! inputs from the spindle's content, for every kind of changer.
use crate::machine::Machine;
use crate::state::{InputAuthority, PeripheralData};
use bench_config::definition::{
    InputKind, PeripheralDefinition, ToolChangeSequence, ToolChangerDefinition, ToolChangerKind,
};
use bench_types::warning::WarningSeverity;
use bench_types::{SimTime, ToolId};
use glam::DVec3;

/// Default distance from a slot's centre that still counts as at the slot, mm.
pub const SLOT_TOLERANCE_MM: f64 = 1.5;
/// Default distance an open spindle may move while a tool is inside, mm.
pub const RELEASE_MOVE_TOLERANCE_MM: f64 = 2.0;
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
}

impl ToolChangerRun {
    pub(crate) fn new(peripherals: &[PeripheralDefinition], loaded: Option<&ToolId>) -> Self {
        let Some(changer) = first(peripherals) else { return Self::default() };
        let mut home = None;
        let slots = changer
            .slots
            .iter()
            .enumerate()
            .map(|(index, slot)| {
                if loaded.is_some() && slot.tool_id.as_ref() == loaded {
                    home = Some(index);
                    None
                } else {
                    slot.tool_id.clone().filter(|_| slot.occupied)
                }
            })
            .collect();
        Self { slots, home, ..Self::default() }
    }
}

fn first(peripherals: &[PeripheralDefinition]) -> Option<&ToolChangerDefinition> {
    peripherals.iter().find_map(|p| match p {
        PeripheralDefinition::ToolChanger(changer) => Some(changer),
        _ => None,
    })
}

impl Machine {
    fn changer(&self) -> Option<ToolChangerDefinition> {
        first(&self.def.peripherals).cloned()
    }

    fn atc_warn(&mut self, code: &str, severity: WarningSeverity, changer: &str, message: String) {
        self.warn(code, severity, Some(changer.to_owned()), message);
    }

    fn spindle_on(&self) -> bool {
        self.state
            .peripherals
            .iter()
            .any(|p| matches!(p.data, PeripheralData::Spindle { rpm_target, .. } if rpm_target > 0.0))
    }

    fn slot_under_spindle(&self, changer: &ToolChangerDefinition) -> Option<usize> {
        let tip = self.state.tool_pose.translation;
        let tolerance = changer.slot_tolerance_mm.unwrap_or(SLOT_TOLERANCE_MM);
        changer
            .slots
            .iter()
            .map(|slot| (slot.position_mm[0] - tip.x).hypot(slot.position_mm[1] - tip.y))
            .enumerate()
            .filter(|(_, distance)| *distance <= tolerance)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(index, _)| index)
    }

    /// A tool change on a machine with a changer (spec 05 5.8): tool number `n` is the changer's `n`th slot and
    /// 0 empties the spindle. With the default completion rule the change is immediate; with `drawbar_cycle`
    /// the number is only remembered and the tool moves when the drawbar is cycled over a slot. Machines
    /// without a changer use tool numbers for their extruders, so nothing changes for them.
    pub(crate) fn change_tool(&mut self, number: i16) {
        let Some(changer) = self.changer() else { return };
        let id = changer.peripheral_id.clone();
        if changer.kind == ToolChangerKind::ManualPause {
            self.atc.requested = (number > 0).then_some(number);
            let message = format!(
                "manual change to tool {number}: waiting for the drawbar to clamp it or for a hand load"
            );
            self.atc_warn("ATC_MANUAL_CHANGE_WAIT", WarningSeverity::Info, &id, message);
            return;
        }
        let slot = usize::try_from(number - 1).ok().filter(|index| *index < changer.slots.len());
        if changer.sequence_hint == ToolChangeSequence::DrawbarCycle {
            let held =
                slot.is_some_and(|index| self.atc.home == Some(index) && self.state.active_tool.is_some());
            let stored = slot.is_some_and(|index| self.atc.slots[index].is_some());
            if number != 0 && !held && !stored {
                let message = format!("tool {number} is not in the changer");
                self.atc_warn("ATC_TOOL_NOT_FOUND", WarningSeverity::Problem, &id, message);
                return;
            }
            self.atc.requested = (number != 0 && !held).then_some(number);
            return;
        }
        let tool = if number == 0 {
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
        self.state.active_tool = tool;
        let time = self.state.time;
        self.sync_tool_changer(&id, time);
    }

    /// A hand tool change. Returns false, changing nothing, while the spindle runs.
    pub fn load_tool(&mut self, tool: Option<bench_types::ToolId>) -> bool {
        if self.spindle_on() {
            return false;
        }
        self.state.active_tool = tool;
        self.atc.requested = None;
        if let Some(id) = self.changer().map(|changer| changer.peripheral_id.clone()) {
            let time = self.state.time;
            self.sync_tool_changer(&id, time);
        }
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
        if open != self.atc.open {
            self.atc.open = open;
            if changer.sequence_hint == ToolChangeSequence::DrawbarCycle
                && changer.kind != ToolChangerKind::ManualPause
            {
                if self.spindle_on() {
                    let step = if open { "released" } else { "clamped" };
                    let message = format!("drawbar {step} while the spindle is on");
                    self.atc_warn("ATC_SPINDLE_RUNNING", WarningSeverity::Problem, &id, message);
                }
                if open {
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
        let Some(slot) = self.slot_under_spindle(changer) else {
            let message = format!("{} released away from every slot", tool.as_str());
            self.atc_warn("ATC_WRONG_SLOT", WarningSeverity::Caution, id, message);
            self.atc.held_open_at = Some(tip);
            return;
        };
        let name = &changer.slots[slot].slot_id;
        if self.atc.slots[slot].is_some() {
            let message = format!("{} released into slot {name}, which is occupied", tool.as_str());
            self.atc_warn("ATC_SLOT_OCCUPIED", WarningSeverity::Problem, id, message);
            self.atc.held_open_at = Some(tip);
        } else if self.atc.home.is_some_and(|home| home != slot) {
            let message = format!("{} released at slot {name}, which is not its slot", tool.as_str());
            self.atc_warn("ATC_WRONG_SLOT", WarningSeverity::Caution, id, message);
            self.atc.held_open_at = Some(tip);
        } else {
            self.atc.slots[slot] = Some(tool);
            self.atc.home = None;
            self.state.active_tool = None;
        }
    }

    fn clamp_tool(&mut self, changer: &ToolChangerDefinition, time: SimTime) {
        let id = &changer.peripheral_id;
        self.atc.held_open_at = None;
        if self.state.active_tool.is_none() {
            let Some(slot) = self.slot_under_spindle(changer) else {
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
            if let Some(number) = self.atc.requested.take() {
                if usize::try_from(number - 1).ok() != Some(slot) {
                    let message = format!("tool {number} was selected but slot {name} was picked up");
                    self.atc_warn("ATC_WRONG_SLOT", WarningSeverity::Caution, id, message);
                }
            }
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
        let tool = usize::try_from(number - 1)
            .ok()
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
        self.atc.home = None;
        let message = format!("moved with the collet open: {} dropped", tool.as_str());
        self.atc_warn("ATC_MOVE_WHILE_RELEASED", WarningSeverity::Problem, &changer.peripheral_id, message);
        let time = self.state.time;
        self.sync_tool_changer(&changer.peripheral_id, time);
        self.update_tool_state(time);
    }

    /// Publishes the spindle's content: the changer's state and the inputs that follow it.
    fn sync_tool_changer(&mut self, changer: &str, time: SimTime) {
        let loaded = self.state.active_tool.clone();
        if let Some(index) = self.state.peripherals.iter().position(|p| p.peripheral_id == changer) {
            if let PeripheralData::ToolChanger { loaded_tool, .. } = &mut self.state.peripherals[index].data {
                loaded_tool.clone_from(&loaded);
            }
        }
        for index in 0..self.def.inputs.len() {
            let active = match &self.def.inputs[index].kind {
                InputKind::ToolPresent { changer_id } if changer_id == changer => loaded.is_some(),
                InputKind::ToolClamped { changer_id } if changer_id == changer => !self.atc.open,
                _ => continue,
            };
            if self.state.inputs[index].active != active {
                self.drive_input(index, active, time);
            }
        }
    }
}
