//! Rules for the slots of a machine's tool rack.
use super::{entry_of, Item, ItemId, Location, Refusal, RefusalCode, ShopEntry};

use bench_config::definition::{PeripheralDefinition, ToolKind};
use bench_config::machine_templates::machine_template;
use std::sync::LazyLock;

static TOOLS: LazyLock<bench_config::ToolLibrary> = LazyLock::new(bench_config::ToolLibrary::builtin);

/// A mount number is a one-based physical pocket, including a dedicated probe pocket if present.
pub(super) fn check_changer_slot<'a>(
    host: &Item,
    entry: &ShopEntry,
    n: u8,
    others: &mut impl Iterator<Item = &'a Item>,
    machine: &ItemId,
) -> Result<(), Refusal> {
    use crate::model::MachineMount;
    let unavailable = || Refusal::new(RefusalCode::LocationNotAllowed, "No unambiguous tool rack on this machine.");
    let definition = entry_of(host)?
        .machine
        .as_ref()
        .and_then(|spec| machine_template(&spec.template))
        .and_then(|template| template.definition().ok())
        .ok_or_else(unavailable)?;
    let mut racks = definition.peripherals.iter().filter_map(|device| match device {
        PeripheralDefinition::ToolChanger(rack) => Some(rack),
        _ => None,
    });
    let rack = racks.next().ok_or_else(unavailable)?;
    if racks.next().is_some() {
        return Err(unavailable());
    }
    let Some(slot) = n.checked_sub(1).and_then(|i| rack.slots.get(usize::from(i))) else {
        let message = format!("The rack has slots 1 to {}.", rack.slots.len());
        return Err(Refusal::new(RefusalCode::InvalidCommand, message));
    };
    let mount = definition.peripherals.iter()
        .find(|device| device.peripheral_id() == rack.spindle)
        .and_then(PeripheralDefinition::tool_mount)
        .and_then(|id| definition.tools.iter().find(|mount| mount.mount_id == id))
        .ok_or_else(unavailable)?;
    let tool = TOOLS.iter().find(|tool| Some(tool.id.as_str()) == entry.sim_tool.as_deref());
    let dedicated_probe = rack.slots.iter().any(|station| station.slot_id == "t0");
    let compatible = tool.is_some_and(|tool| {
        mount.accepts.contains(&tool.kind)
            && (!dedicated_probe || (slot.slot_id == "t0") == (tool.kind == ToolKind::ProbeTip))
    });
    if entry.kind != crate::catalogue::EntryKind::Tool || !compatible {
        return Err(Refusal::new(
            RefusalCode::LocationNotAllowed,
            format!("{} cannot be fitted in rack slot {n}.", entry.name),
        ));
    }
    let taken: Vec<ItemId> = others
        .filter(|o| matches!(&o.location, Location::OnMachine { machine: m, mount: MachineMount::ChangerSlot { n: slot } } if m == machine && *slot == n))
        .map(|o| o.item_id.clone())
        .collect();
    if taken.is_empty() {
        Ok(())
    } else {
        Err(Refusal::new(RefusalCode::NoRoom, format!("Slot {n} already holds a tool.")).with_items(taken))
    }
}
