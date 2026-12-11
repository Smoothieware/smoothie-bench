//! Id sets of one definition, built once and shared by the rules.
use crate::definition::{MachineDefinition, PeripheralDefinition};
use bench_types::{ActuatorId, AxisId};
use std::collections::{BTreeMap, BTreeSet};

/// Every id a reference may name.
pub(super) struct Names<'a> {
    pub axes: BTreeSet<AxisId>,
    pub actuators: BTreeSet<ActuatorId>,
    pub links: BTreeSet<&'a str>,
    pub mounts: BTreeSet<&'a str>,
    pub attachments: BTreeSet<&'a str>,
    pub peripherals: BTreeMap<&'a str, &'a PeripheralDefinition>,
    pub inputs: BTreeSet<&'a str>,
    pub endstops: BTreeSet<&'a str>,
    pub probes: BTreeSet<&'a str>,
}

impl<'a> Names<'a> {
    pub(super) fn collect(definition: &'a MachineDefinition) -> Self {
        let mut peripherals = BTreeMap::new();
        for peripheral in &definition.peripherals {
            peripherals.entry(peripheral.peripheral_id()).or_insert(peripheral);
        }
        Self {
            axes: definition.axes.iter().map(|a| a.axis_id).collect(),
            actuators: definition.actuators.iter().map(|a| a.actuator).collect(),
            links: definition.tree.links.iter().map(|l| l.link_id.as_str()).collect(),
            mounts: definition.tools.iter().map(|m| m.mount_id.as_str()).collect(),
            attachments: super::attachment_ids(definition).collect(),
            peripherals,
            inputs: definition.inputs.iter().map(|i| i.input_id.as_str()).collect(),
            endstops: definition.endstops.iter().map(|e| e.endstop_id.as_str()).collect(),
            probes: definition.probes.iter().map(|p| p.probe_id.as_str()).collect(),
        }
    }
}
