//! A rack or carousel of cutters that a drawbar spindle swaps with, and the tool-changing process.
//!
//! The changer is a design accessory whose catalogue entry maps to a changer; the drawbar spindle is the
//! `spindle_atc` tool. The change is recognised from the firmware's tool-change record, so no extra switch pin
//! is asked for. Slot positions come from the same proposal the machine editor offers.
use super::advice;
use super::tools::{Device, ToolRole};
use super::DesignFinding;
use crate::EvaluatedCataloguePart;
use bench_config::definition::design::AccessoryPlacement;
use bench_config::definition::{
    PeripheralDefinition, ProcessKind, ProcessSelection, ToolChangeSequence, ToolChangerDefinition,
    ToolChangerKind, ToolSlot, Transform,
};
use bench_config::slot_layout::{suggest_slot_layout, MAX_SLOTS};
use bench_config::tool_library::ToolLibrary;
use bench_config::MachineDefinition;
use bench_types::{LinkId, ToolId};

/// Catalogue id of the linear rack.
pub(super) const RACK: &str = "atc_linear_rack_tool_posts";
/// Catalogue id of the umbrella carousel.
pub(super) const CAROUSEL: &str = "atc_carousel_umbrella";
/// The tool whose drawbar the changer serves.
pub(super) const DRAWBAR_SPINDLE: &str = "spindle_atc";

/// The mechanism a catalogue changer is written as, or `None` when this generator cannot write it.
pub(super) fn kind(catalogue_id: &str) -> Option<ToolChangerKind> {
    match catalogue_id {
        RACK => Some(ToolChangerKind::RackLinear),
        CAROUSEL => Some(ToolChangerKind::Carousel),
        _ => None,
    }
}

/// One changer accessory of the design with its evaluated catalogue part.
pub(super) struct Changer<'a> {
    pub placement: &'a AccessoryPlacement,
    pub kind: ToolChangerKind,
    pub name: String,
    pub part: EvaluatedCataloguePart,
}

/// Adds the changer peripheral, its slot rows and the tool-changing process to the definition.
///
/// Slot 1 is left empty for the cutter that is in the spindle; the other slots hold distinct built-in cutters
/// that fit the collet, as many as there are.
pub(super) fn install(
    definition: &mut MachineDefinition,
    changers: &[Changer<'_>],
    devices: &[Device<'_, '_>],
    findings: &mut Vec<DesignFinding>,
) {
    let Some(changer) = changers.first() else { return };
    let id = changer.placement.instance_id.as_str();
    let drawbar = devices.iter().find(|row| row.role == ToolRole::Spindle && row.tool.entry.id == DRAWBAR_SPINDLE);
    let Some(spindle) = drawbar else {
        findings.push(advice::blocking(
            "WIZ_CHANGER_SPINDLE",
            "accessories",
            id,
            "A tool changer needs the automatic tool-change spindle on the head.",
        ));
        return;
    };
    let wanted = super::number(&changer.part.values, "slots").unwrap_or(0.0);
    let count = if wanted.fract() == 0.0 && (1.0..=f64::from(MAX_SLOTS)).contains(&wanted) {
        wanted as u32
    } else {
        findings.push(advice::blocking(
            "WIZ_CHANGER_SLOTS",
            "accessories",
            id,
            format!("The changer needs between 1 and {MAX_SLOTS} stations."),
        ));
        return;
    };
    let layout = match suggest_slot_layout(definition, changer.kind, count) {
        Ok(layout) => layout,
        Err(error) => {
            findings.push(advice::blocking("WIZ_CHANGER_SLOTS", "accessories", id, error.to_string()));
            return;
        }
    };
    let collet = spindle.limits.map_or(0.0, |limits| limits.collet_mm);
    let library = ToolLibrary::builtin();
    let mut cutters: Vec<&ToolId> = library
        .iter()
        .filter(|tool| tool.is_cutter() && tool.shank_diameter_mm.is_some_and(|shank| shank <= collet))
        .map(|tool| &tool.id)
        .collect();
    cutters.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    let mut stored = cutters.into_iter();
    let slots: Vec<ToolSlot> = layout
        .slots
        .iter()
        .enumerate()
        .map(|(index, proposal)| {
            let tool_id = if index == 0 { None } else { stored.next().cloned() };
            ToolSlot {
                assembly_id: None,
                workshop_item_id: None,
                slot_id: format!("slot_{}", index + 1),
                position_mm: proposal.position_mm,
                occupied: tool_id.is_some(),
                tool_id,
            }
        })
        .collect();
    let link = LinkId::new("frame");
    if let Some(frame) = definition.tree.links.iter_mut().find(|row| row.link_id == link) {
        let table_top = definition.workholding.first().map_or(0.0, |row| row.mount_offset.translation[2]);
        let centre = centre(&layout.slots.iter().map(|slot| slot.position_mm).collect::<Vec<_>>());
        let mount = Transform { translation: [centre[0], centre[1], table_top], ..Transform::default() };
        frame.visual.extend(changer.part.visuals.iter().map(|visual| crate::layout::place_visual(visual, mount)));
    }
    definition.peripherals.push(PeripheralDefinition::ToolChanger(ToolChangerDefinition {
        peripheral_id: id.to_owned(),
        name: changer.name.clone(),
        attached_to: Some(link),
        kind: changer.kind,
        selection: Some(bench_config::definition::ToolSelection {
            numbers: slots.iter().zip(1_i16..).map(|(slot, n)| (slot.slot_id.clone(), n)).collect(),
            unload: 0,
        }),
        slots,
        drawbar_pin: None,
        tool_present_input: None,
        drawbar_motor: None,
        spindle: spindle.tool.choice.tool_instance_id.clone(),
        sequence_hint: ToolChangeSequence::ToolChangeRecord,
        fork: None,
        slot_tolerance_mm: None,
        release_move_tolerance_mm: None,
        tool_present_timeout_s: None,
    }));
    definition.processes.push(ProcessSelection {
        process: ProcessKind::ToolChanging,
        tool_mount: Some(spindle.tool.choice.tool_instance_id.clone()),
    });
}

/// Midpoint of the bounding box of the positions, in X and Y.
fn centre(positions: &[[f64; 3]]) -> [f64; 2] {
    let range = |axis: usize| {
        positions.iter().fold((f64::MAX, f64::MIN), |(low, high), row| (low.min(row[axis]), high.max(row[axis])))
    };
    let (x, y) = (range(0), range(1));
    [f64::midpoint(x.0, x.1), f64::midpoint(y.0, y.1)]
}
