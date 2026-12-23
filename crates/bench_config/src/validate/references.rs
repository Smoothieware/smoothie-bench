//! `def.unknown_reference`, `def.tool_mount_missing` and `def.input_unreferenced`: every id a definition element
//! names must exist. Tree-internal references (root, parent joint, parent link) belong to the tree rule.
use super::names::Names;
use bench_types::ActuatorId;
use crate::definition::{
    ActuatorRole, Attachment, InputKind, JointValueSource, MachineDefinition, PeripheralDefinition, PinOwner,
};
use crate::finding::{
    DefinitionFinding, DEF_HEAD_WITHOUT_DEVICE, DEF_INPUT_UNREFERENCED, DEF_TOOL_MOUNT_MISSING,
    DEF_UNKNOWN_REFERENCE,
};

/// Pushes `def.unknown_reference` when `exists` is false.
fn require(exists: bool, path: String, what: &str, id: &str, out: &mut Vec<DefinitionFinding>) {
    if !exists {
        out.push(DefinitionFinding::new(
            DEF_UNKNOWN_REFERENCE,
            path,
            format!("{what} `{id}` does not exist"),
        ));
    }
}

pub(super) fn check(definition: &MachineDefinition, names: &Names<'_>, out: &mut Vec<DefinitionFinding>) {
    check_actuators(definition, names, out);
    check_tree_references(definition, names, out);
    check_peripherals(definition, names, out);
    check_sensing(definition, names, out);
    check_inputs(definition, names, out);
    for (index, process) in definition.processes.iter().enumerate() {
        if let Some(mount) = &process.tool_mount {
            let exists = names.mounts.contains(mount.as_str());
            require(exists, format!("/processes/{index}/tool_mount"), "tool mount", mount, out);
        }
    }
    for (index, binding) in definition.pin_bindings.iter().enumerate() {
        let path = format!("/pin_bindings/{index}/owner");
        match &binding.owner {
            PinOwner::Peripheral { id, .. } => {
                require(names.peripherals.contains_key(id.as_str()), path, "peripheral", id, out);
            }
            PinOwner::Input { id } => {
                require(names.inputs.contains(id.as_str()), path, "input", id.as_str(), out);
            }
            PinOwner::Unused => {}
        }
    }
}

fn check_actuators(definition: &MachineDefinition, names: &Names<'_>, out: &mut Vec<DefinitionFinding>) {
    for (index, binding) in definition.actuators.iter().enumerate() {
        let path = format!("/actuators/{index}/role");
        match &binding.role {
            ActuatorRole::Motion { axis } => {
                require(names.axes.contains(axis), path, "axis", &axis.0.to_string(), out);
            }
            ActuatorRole::Extruder { extruder_id } => require(
                matches!(
                    names.peripherals.get(extruder_id.as_str()),
                    Some(PeripheralDefinition::Extruder(_))
                ),
                path,
                "extruder",
                extruder_id,
                out,
            ),
            ActuatorRole::Coupled { .. } | ActuatorRole::Auxiliary { .. } => {}
        }
    }
    for (index, (actuator, _)) in definition.power_on.actuator_positions.iter().enumerate() {
        let path = format!("/power_on/actuator_positions/{index}");
        require(names.actuators.contains(actuator), path, "actuator", &actuator.0.to_string(), out);
    }
    if let Some(seeded) = &definition.power_on.seeded_actuator_positions {
        for (index, (actuator, ..)) in seeded.ranges.iter().enumerate() {
            let path = format!("/power_on/seeded_actuator_positions/ranges/{index}");
            require(names.actuators.contains(actuator), path, "actuator", &actuator.0.to_string(), out);
        }
    }
}

fn check_tree_references(
    definition: &MachineDefinition,
    names: &Names<'_>,
    out: &mut Vec<DefinitionFinding>,
) {
    for (index, joint) in definition.tree.joints.iter().enumerate() {
        let path = format!("/tree/joints/{index}/value_source");
        match &joint.value_source {
            JointValueSource::Axis { axis } => {
                require(names.axes.contains(axis), path, "axis", &axis.0.to_string(), out);
            }
            JointValueSource::Peripheral { peripheral, .. } => {
                require(
                    names.peripherals.contains_key(peripheral.as_str()),
                    path,
                    "peripheral",
                    peripheral,
                    out,
                );
            }
            JointValueSource::SolverOutput { joint } => {
                if let Some(outputs) = super::kinematics::solver_outputs(definition) {
                    require(outputs.contains(joint), path, "solver output", joint.as_str(), out);
                }
            }
            JointValueSource::DeltaCarriage { tower } => {
                let present = matches!(definition.kinematics, crate::definition::KinematicsDefinition::Delta(_))
                    && *tower < 3
                    && definition.actuators.iter().any(|binding| {
                        matches!(binding.role, crate::definition::ActuatorRole::Coupled { solver_input } if solver_input == *tower)
                    });
                require(present, path, "linear delta tower", &tower.to_string(), out);
            }
            JointValueSource::RotaryDeltaArm { arm } => {
                let present = matches!(definition.kinematics, crate::definition::KinematicsDefinition::RotaryDelta(_))
                    && *arm < 3
                    && definition.actuators.iter().any(|binding| {
                        matches!(binding.role, crate::definition::ActuatorRole::Coupled { solver_input } if solver_input == *arm)
                    });
                require(present, path, "rotary delta arm", &arm.to_string(), out);
            }
            JointValueSource::Constant { .. } => {}
        }
    }
    for (l, link) in definition.tree.links.iter().enumerate() {
        for (a, attachment) in link.attachments.iter().enumerate() {
            let path = format!("/tree/links/{l}/attachments/{a}");
            match attachment {
                Attachment::CameraMount { camera_id, .. } => require(
                    definition.cameras.iter().any(|camera| camera.id == *camera_id),
                    path,
                    "camera",
                    camera_id.as_str(),
                    out,
                ),
                Attachment::ProbeTip { probe_id, .. } => {
                    require(names.probes.contains(probe_id.as_str()), path, "probe", probe_id, out);
                }
                Attachment::ToolMount { .. }
                | Attachment::WorkpieceMount { .. }
                | Attachment::Marker { .. } => {}
            }
        }
    }
    for (index, mount) in definition.tools.iter().enumerate() {
        let id = mount.attached_to.as_str();
        require(names.links.contains(id), format!("/tools/{index}/attached_to"), "link", id, out);
        let has_device = definition
            .peripherals
            .iter()
            .any(|peripheral| peripheral.tool_mount() == Some(mount.mount_id.as_str()));
        if !has_device && mount.default_tool.is_none() {
            out.push(
                DefinitionFinding::new(
                    DEF_HEAD_WITHOUT_DEVICE,
                    format!("/tools/{index}"),
                    format!("head `{}` carries no device and no default tool", mount.mount_id),
                )
                .with_suggestion("give a spindle, extruder, laser or gripper this mount, or remove the head"),
            );
        }
    }
    for (index, holder) in definition.workholding.iter().enumerate() {
        let id = holder.attached_to.as_str();
        require(names.links.contains(id), format!("/workholding/{index}/attached_to"), "link", id, out);
    }
}

fn check_peripherals(definition: &MachineDefinition, names: &Names<'_>, out: &mut Vec<DefinitionFinding>) {
    let mut assemblies = std::collections::BTreeSet::new();
    let mut items = std::collections::BTreeSet::new();
    for (index, peripheral) in definition.peripherals.iter().enumerate() {
        let base = format!("/peripherals/{index}");
        if let Some(link) = peripheral.attached_to() {
            require(
                names.links.contains(link.as_str()),
                format!("{base}/attached_to"),
                "link",
                link.as_str(),
                out,
            );
        }
        if let Some(mount) = peripheral.tool_mount() {
            if !names.mounts.contains(mount) {
                out.push(
                    DefinitionFinding::new(
                        DEF_TOOL_MOUNT_MISSING,
                        format!("{base}/tool_mount"),
                        format!(
                            "{} names tool mount `{mount}`, which does not exist",
                            peripheral.peripheral_id()
                        ),
                    )
                    .with_suggestion("add a [[tools]] mount with this mount_id"),
                );
            }
        }
        match peripheral {
            PeripheralDefinition::Extruder(extruder) => {
                let actuator = extruder.actuator;
                let path = format!("{base}/actuator");
                require(names.actuators.contains(&actuator), path, "actuator", &actuator.0.to_string(), out);
                require(
                    names.peripherals.get(extruder.hotend.as_str()).is_some_and(|p| super::is_heater(p)),
                    format!("{base}/hotend"),
                    "heater",
                    &extruder.hotend,
                    out,
                );
            }
            PeripheralDefinition::ToolChanger(changer) => {
                require(
                    matches!(
                        names.peripherals.get(changer.spindle.as_str()),
                        Some(PeripheralDefinition::Spindle(_))
                    ),
                    format!("{base}/spindle"),
                    "spindle",
                    &changer.spindle,
                    out,
                );
                for (i, slot) in changer.slots.iter().enumerate() {
                    let identified = slot.assembly_id.is_some() || slot.workshop_item_id.is_some();
                    if !identified {
                        continue;
                    }
                    let assembly = slot.assembly_id.as_deref().unwrap_or_default();
                    let unique_item = slot.workshop_item_id.as_deref().is_none_or(|id| {
                        !id.trim().is_empty() && items.insert(id)
                    });
                    if !slot.occupied || slot.tool_id.is_none() || assembly.trim().is_empty()
                        || !assemblies.insert(assembly) || !unique_item
                    {
                        out.push(DefinitionFinding::new(
                            crate::finding::DEF_CHANGER_PARAMS,
                            format!("{base}/slots/{i}"),
                            "A fitted assembly and workshop item must each occupy exactly one pocket".to_owned(),
                        ));
                    }
                }
                if let Some(map) = &changer.selection {
                    let mut seen = std::collections::BTreeSet::new();
                    let valid = changer.slots.len() == map.numbers.len()
                        && !changer.slots.is_empty()
                        && changer.slots.iter().all(|slot| {
                            map.numbers.get(&slot.slot_id).is_some_and(|&n| {
                                n >= 0 && n != map.unload && seen.insert(n)
                            })
                        });
                    if !valid {
                        out.push(DefinitionFinding::new(
                            crate::finding::DEF_CHANGER_PARAMS,
                            format!("{base}/selection"),
                            "Map every pocket to a distinct non-negative tool number and reserve a separate unload value".to_owned(),
                        ));
                    }
                }
                check_fork(changer, &base, out);
                if let Some(motor) = &changer.drawbar_motor {
                    require(
                        names.actuators.contains(&ActuatorId(motor.actuator)),
                        format!("{base}/drawbar_motor/actuator"),
                        "actuator",
                        &motor.actuator.to_string(),
                        out,
                    );
                }
            }
            PeripheralDefinition::Sensor(sensor) => {
                let id = sensor.input.as_str();
                require(names.inputs.contains(id), format!("{base}/input"), "input", id, out);
            }
            _ => {}
        }
    }
}

fn check_sensing(definition: &MachineDefinition, names: &Names<'_>, out: &mut Vec<DefinitionFinding>) {
    for (index, endstop) in definition.endstops.iter().enumerate() {
        let axis = endstop.axis;
        require(
            names.axes.contains(&axis),
            format!("/endstops/{index}/axis"),
            "axis",
            &axis.0.to_string(),
            out,
        );
        if let Some(actuator) = endstop.actuator {
            let path = format!("/endstops/{index}/actuator");
            require(names.actuators.contains(&actuator), path, "actuator", &actuator.0.to_string(), out);
        }
        if !names.inputs.contains(endstop.input.as_str()) {
            out.push(input_unreferenced(
                format!("/endstops/{index}/input"),
                format!(
                    "endstop {} names input `{}`, which is not in inputs",
                    endstop.endstop_id,
                    endstop.input.as_str()
                ),
            ));
        }
    }
    for (index, probe) in definition.probes.iter().enumerate() {
        let id = probe.attached_to.as_str();
        let path = format!("/probes/{index}/attached_to");
        require(names.attachments.contains(id), path, "attachment or tool mount", id, out);
        if !names.inputs.contains(probe.input.as_str()) {
            out.push(input_unreferenced(
                format!("/probes/{index}/input"),
                format!(
                    "probe {} names input `{}`, which is not in inputs",
                    probe.probe_id,
                    probe.input.as_str()
                ),
            ));
        }
    }
}

fn check_inputs(definition: &MachineDefinition, names: &Names<'_>, out: &mut Vec<DefinitionFinding>) {
    for (index, input) in definition.inputs.iter().enumerate() {
        let path = format!("/inputs/{index}/kind");
        let peripheral_is = |id: &str, want: fn(&PeripheralDefinition) -> bool| {
            names.peripherals.get(id).is_some_and(|p| want(p))
        };
        match &input.kind {
            InputKind::MotorSwitch { actuator, at_or_above } => {
                let bound = definition.actuators.iter().any(|a| {
                    a.board == input.pin.board && a.actuator.0 == *actuator
                });
                require(bound, path.clone(), "actuator on input board", &actuator.to_string(), out);
                if !at_or_above.is_finite() {
                    out.push(input_unreferenced(path, "Motor switch needs a finite threshold".into()));
                }
            }
            InputKind::SlotOccupied { changer_id } => require(
                peripheral_is(changer_id, |p| matches!(p, PeripheralDefinition::ToolChanger(_))),
                path,
                "tool changer",
                changer_id,
                out,
            ),
            InputKind::ServoAlarm { actuators } => {
                let valid = input.active_level
                    && !input.pin.pin.contains('!')
                    && !actuators.is_empty()
                    && actuators.iter().all(|id| {
                        definition.actuators.iter().any(|a| {
                            a.board == input.pin.board
                                && a.actuator.0 == *id
                                && matches!(
                                    a.role,
                                    crate::definition::ActuatorRole::Motion { .. }
                                        | crate::definition::ActuatorRole::Coupled { .. }
                                )
                        })
                    })
                    && !definition.inputs[..index].iter().any(|other| {
                        other.pin.board == input.pin.board
                            && matches!(other.kind, InputKind::ServoAlarm { .. })
                    });
                if !valid {
                    out.push(input_unreferenced(
                        path,
                        "Use one active-high servo alarm per board with a plain pin and bound motion drives"
                            .into(),
                    ));
                }
            }
            InputKind::Endstop { endstop_id } if !names.endstops.contains(endstop_id.as_str()) => {
                out.push(input_unreferenced(
                    path,
                    format!(
                        "input {} names endstop `{endstop_id}`, which does not exist",
                        input.input_id.as_str()
                    ),
                ));
            }
            InputKind::Probe { probe_id } if !names.probes.contains(probe_id.as_str()) => {
                out.push(input_unreferenced(
                    path,
                    format!(
                        "input {} names probe `{probe_id}`, which does not exist",
                        input.input_id.as_str()
                    ),
                ));
            }
            InputKind::ToolPresent { changer_id } | InputKind::ToolClamped { changer_id } => require(
                peripheral_is(changer_id, |p| matches!(p, PeripheralDefinition::ToolChanger(_))),
                path,
                "tool changer",
                changer_id,
                out,
            ),
            InputKind::FilamentRunout { extruder_id } => require(
                peripheral_is(extruder_id, |p| matches!(p, PeripheralDefinition::Extruder(_))),
                path,
                "extruder",
                extruder_id,
                out,
            ),
            InputKind::VacuumPressure { gripper_id } => require(
                peripheral_is(gripper_id, |p| matches!(p, PeripheralDefinition::Gripper(_))),
                path,
                "gripper",
                gripper_id,
                out,
            ),
            _ => {}
        }
    }
}

fn input_unreferenced(path: String, message: String) -> DefinitionFinding {
    DefinitionFinding::new(DEF_INPUT_UNREFERENCED, path, message)
}

fn check_fork(changer: &crate::definition::ToolChangerDefinition, base: &str, out: &mut Vec<DefinitionFinding>) {
    use crate::definition::{ToolChangeSequence, ToolChangerKind};
    use crate::finding::DEF_CHANGER_PARAMS;
    let Some(fork) = changer.fork else { return };
    let radial = changer.slot_tolerance_mm.unwrap_or(1.5);
    let valid = [radial, fork.axial_mm, fork.escape_mm, fork.withdraw_mm]
        .iter()
        .all(|v| v.is_finite() && *v > 0.0);
    if !valid || fork.escape_mm <= radial || fork.withdraw_mm <= fork.axial_mm
        || changer.kind != ToolChangerKind::RackLinear
        || changer.sequence_hint != ToolChangeSequence::DrawbarCycle
        || changer.drawbar_pin.is_some() == changer.drawbar_motor.is_some()
        || changer.slots.is_empty()
    {
        out.push(DefinitionFinding::new(
            DEF_CHANGER_PARAMS,
            format!("{base}/fork"),
            "A fork rack needs slots, one drawbar drive and clearance beyond its seating tolerances".to_owned(),
        ));
    }
    for (i, slot) in changer.slots.iter().enumerate() {
        let [x, y, z] = slot.position_mm;
        let conflict = changer.slots[..i].iter().any(|other| {
            let [a, b, c] = other.position_mm;
            other.slot_id == slot.slot_id
                || ((x - a).hypot(y - b) <= 2.0 * radial && (z - c).abs() <= 2.0 * fork.axial_mm)
        });
        if conflict || slot.slot_id.is_empty() || !slot.position_mm.iter().all(|v| v.is_finite())
            || (slot.occupied && slot.tool_id.is_none())
        {
            out.push(DefinitionFinding::new(
                DEF_CHANGER_PARAMS,
                format!("{base}/slots/{i}"),
                format!("Fork {} has an invalid or overlapping seat or missing tool", slot.slot_id),
            ));
        }
    }
}
