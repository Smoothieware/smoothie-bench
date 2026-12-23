//! Fixed pockets reserve their home even while a holder is in the spindle.
//! The checkpoint stores the transfer state. This view is rebuilt after restore.
use super::{first, Machine, ToolChangerRun};
use bench_types::snapshot::{AssemblyOwner, ToolAssemblyView};

impl ToolChangerRun {
    pub(crate) fn owns_home(&self, index: usize) -> bool {
        self.home == Some(index)
    }
}

impl Machine {
    pub(super) fn publish_assemblies(&mut self) {
        self.state.assemblies.clear();
        let Some(changer) = first(&self.def.peripherals) else { return };
        for (index, slot) in changer.slots.iter().enumerate() {
            let Some(assembly_id) = &slot.assembly_id else { continue };
            let (owner, tool) = if self.atc.owns_home(index) {
                (AssemblyOwner::Spindle, self.state.active_tool.as_ref())
            } else if let Some(position) = self.atc.detached.get(&index) {
                (AssemblyOwner::Dropped(*position), slot.tool_id.as_ref())
            } else {
                (AssemblyOwner::Pocket, self.atc.slots[index].as_ref())
            };
            let Some(tool) = tool else { continue };
            self.state.assemblies.push(ToolAssemblyView {
                assembly_id: assembly_id.clone(),
                workshop_item_id: slot.workshop_item_id.clone(),
                tool_id: tool.as_str().to_owned(),
                slot_id: slot.slot_id.clone(),
                changer_id: changer.peripheral_id.clone(),
                spindle_id: changer.spindle.clone(),
                owner,
            });
        }
    }
}
