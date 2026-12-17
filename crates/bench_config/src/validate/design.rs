//! Checks saved wizard answers without depending on the active catalogue.
use crate::definition::design::{MachineDesign, PlateShape, ToolMounting, DESIGN_VERSION};
use crate::definition::MachineDefinition;
use crate::finding::{DefinitionFinding, DEF_DESIGN_INVALID, DEF_DUPLICATE_ID, DEF_UNKNOWN_REFERENCE};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn check(definition: &MachineDefinition, out: &mut Vec<DefinitionFinding>) {
    let Some(design) = &definition.design else { return };
    out.extend(check_answers(design));
    for (index, accessory) in design.accessories.iter().enumerate() {
        if !definition.tree.links.iter().any(|link| link.link_id.as_str() == accessory.parent_link) {
            out.push(DefinitionFinding::new(
                DEF_UNKNOWN_REFERENCE,
                format!("/design/accessories/{index}/parent_link"),
                format!("unknown link `{}`", accessory.parent_link),
            ));
        }
    }
}

/// Validates the answer format and references between answers, including partially answered designs.
pub fn check_answers(design: &MachineDesign) -> Vec<DefinitionFinding> {
    let mut out = Vec::new();
    if design.design_version != DESIGN_VERSION {
        invalid(&mut out, "design_version", format!("supported answer version is {DESIGN_VERSION}"));
    }
    if design.catalogue_version.trim().is_empty() {
        invalid(&mut out, "catalogue_version", "a catalogue version is required");
    }
    let purpose = &design.purpose;
    if !purpose.part_size_mm.into_iter().all(positive) {
        invalid(&mut out, "purpose/part_size_mm", "part dimensions must be finite and positive");
    }
    if !purpose.part_mass_kg.is_finite() || purpose.part_mass_kg < 0.0 {
        invalid(&mut out, "purpose/part_mass_kg", "mass must be finite and nonnegative");
    }
    if !positive(purpose.tolerance_mm) {
        invalid(&mut out, "purpose/tolerance_mm", "tolerance must be finite and positive");
    }
    if purpose.footprint_limit_mm.is_some_and(|size| !size.into_iter().all(positive)) {
        invalid(&mut out, "purpose/footprint_limit_mm", "footprint limits must be finite and positive");
    }
    if purpose.mains_power_w.is_some_and(|power| !positive(power)) {
        invalid(&mut out, "purpose/mains_power_w", "power limit must be finite and positive");
    }
    check_tools(design, &mut out);
    let mut groups = BTreeSet::new();
    for (index, axis) in design.axes.iter().enumerate() {
        unique(&mut groups, &axis.axis_group, || format!("axes/{index}/axis_group"), &mut out);
        if !positive(axis.travel_mm)
            || !positive(axis.reduction)
            || axis.microsteps == 0
            || axis.motor_count == 0
        {
            invalid(
                &mut out,
                &format!("axes/{index}"),
                "travel, reduction, microsteps and motor count must be positive",
            );
        }
    }
    let mut accessories = BTreeSet::new();
    for (index, accessory) in design.accessories.iter().enumerate() {
        unique(&mut accessories, &accessory.instance_id, || format!("accessories/{index}/instance_id"), &mut out);
        if !accessory
            .transform
            .translation
            .into_iter()
            .chain(accessory.transform.rotation_euler_deg)
            .all(f64::is_finite)
        {
            invalid(&mut out, &format!("accessories/{index}/transform"), "the transform must be finite");
        }
    }
    let mut boards = BTreeSet::new();
    for (index, board) in design.electronics.board_ids.iter().enumerate() {
        unique(&mut boards, board.as_str(), || format!("electronics/board_ids/{index}"), &mut out);
    }
    let mut acknowledgements = BTreeSet::new();
    for (index, ack) in design.acknowledgements.iter().enumerate() {
        unique(
            &mut acknowledgements,
            &ack.finding_id,
            || format!("acknowledgements/{index}/finding_id"),
            &mut out,
        );
    }
    out
}

fn check_tools(design: &MachineDesign, out: &mut Vec<DefinitionFinding>) {
    let mut heads = BTreeSet::new();
    for (index, head) in design.heads.iter().enumerate() {
        unique(&mut heads, &head.head_id, || format!("heads/{index}/head_id"), out);
    }
    let mut tool_ids = BTreeSet::new();
    let mut tools = BTreeMap::new();
    let mut slots = BTreeSet::new();
    for (index, tool) in design.tools.iter().enumerate() {
        let path = format!("tools/{index}");
        unique(&mut tool_ids, &tool.tool_instance_id, || format!("{path}/tool_instance_id"), out);
        tools.insert(tool.tool_instance_id.as_str(), &tool.mounting);
        match &tool.mounting {
            ToolMounting::Head { head_id } if !heads.contains(head_id.as_str()) => {
                unknown(out, &format!("{path}/mounting/head/head_id"), head_id);
            }
            ToolMounting::Changer { changer_id, slot } => {
                if !design.accessories.iter().any(|item| item.instance_id == *changer_id) {
                    unknown(out, &format!("{path}/mounting/changer/changer_id"), changer_id);
                }
                if !slots.insert((changer_id, slot)) {
                    out.push(DefinitionFinding::new(
                        DEF_DUPLICATE_ID,
                        format!("/design/{path}/mounting/changer/slot"),
                        format!("slot {slot} of `{changer_id}` is already occupied"),
                    ));
                }
            }
            _ => {}
        }
    }
    for (index, head) in design.heads.iter().enumerate() {
        let path = format!("heads/{index}");
        let shape_valid = match head.plate.shape {
            PlateShape::Rectangle { width, depth } => positive(width) && positive(depth),
            PlateShape::DeltaTriangle { side } => positive(side),
            PlateShape::RoundEnd { radius } => positive(radius),
            PlateShape::Coupler => true,
        };
        if !shape_valid || !positive(head.plate.thickness_mm) {
            invalid(out, &format!("{path}/plate"), "plate dimensions must be finite and positive");
        }
        if let Some(linkage) = &head.delta_linkage {
            for (name, value) in [
                ("rod_diameter_mm", linkage.rod_diameter_mm),
                ("hinge_spacing_mm", linkage.hinge_spacing_mm),
                ("rod_area_mm2", linkage.rod_area_mm2),
                ("rod_modulus_gpa", linkage.rod_modulus_gpa),
            ] {
                if value.is_some_and(|value| !positive(value)) {
                    invalid(
                        out,
                        &format!("{path}/delta_linkage/{name}"),
                        "linkage inputs must be finite and positive when known",
                    );
                }
            }
        }
        let lists = [
            (
                "placements",
                head.placements
                    .iter()
                    .map(|p| {
                        (
                            p.tool_instance_id.as_str(),
                            p.rotation_deg.is_finite() && p.position_mm.into_iter().all(f64::is_finite),
                        )
                    })
                    .collect::<Vec<_>>(),
            ),
            (
                "heights",
                head.heights.iter().map(|h| (h.tool_instance_id.as_str(), h.offset_mm.is_finite())).collect(),
            ),
        ];
        for (list, items) in lists {
            let mut placed = BTreeSet::new();
            for (item_index, (id, finite)) in items.into_iter().enumerate() {
                let item_path = || format!("{path}/{list}/{item_index}");
                unique(&mut placed, id, || format!("{}/tool_instance_id", item_path()), out);
                if !matches!(tools.get(id), Some(ToolMounting::Head { head_id }) if *head_id == head.head_id)
                {
                    unknown(out, &format!("{}/tool_instance_id", item_path()), id);
                }
                if !finite {
                    invalid(out, &item_path(), "tool placement and height values must be finite");
                }
            }
        }
    }
}

fn positive(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

fn invalid(out: &mut Vec<DefinitionFinding>, path: &str, message: impl Into<String>) {
    out.push(DefinitionFinding::new(DEF_DESIGN_INVALID, format!("/design/{path}"), message));
}

fn unknown(out: &mut Vec<DefinitionFinding>, path: &str, id: &str) {
    out.push(DefinitionFinding::new(
        DEF_UNKNOWN_REFERENCE,
        format!("/design/{path}"),
        format!("unknown answer instance `{id}`"),
    ));
}

/// `path` is only built when a finding is reported.
fn unique<'a>(
    ids: &mut BTreeSet<&'a str>,
    id: &'a str,
    path: impl FnOnce() -> String,
    out: &mut Vec<DefinitionFinding>,
) {
    if id.trim().is_empty() {
        invalid(out, &path(), "an id is required");
    } else if !ids.insert(id) {
        out.push(DefinitionFinding::new(
            DEF_DUPLICATE_ID,
            format!("/design/{}", path()),
            format!("answer id `{id}` is used twice"),
        ));
    }
}
