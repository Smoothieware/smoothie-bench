//! Recover only the features that can be read from an expert machine definition.
use super::{router_preset, Catalogue, DesignRequest};
use bench_config::definition::design::{ArchitectureChoice, DesignParamValue, ToolChoice, ToolMounting};
use bench_config::definition::{
    JointKind, JointValueSource, KinematicsDefinition, PeripheralDefinition, ProcessKind,
};
use bench_config::MachineDefinition;
use serde::Serialize;
use std::collections::BTreeMap;
use ts_rs::TS;

/// Guided answers inferred for a copy and the choices that still need review.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct DesignInference {
    /// The new working copy, with no provenance from the original definition.
    pub request: DesignRequest,
    /// Source information that was not represented or recoverable.
    pub unknowns: Vec<String>,
}

/// Reads a definition without writing to the machine library.
#[must_use]
pub fn infer_design(source: &MachineDefinition, catalogue: &Catalogue) -> DesignInference {
    let mut request = router_preset(catalogue);
    request.name = format!("Copy of {}", source.name);
    let design = &mut request.design;
    let mut unknowns = vec![
        "Confirm the intended part dimensions, tolerance and priorities. The source stores machine capabilities.".into(),
        "Choose the head plate, frame and drive components. Their catalogue identities are absent from the source.".into(),
        "Review pins, tool offsets and accessories. The copy uses the guided assignments.".into(),
    ];
    design.purpose.processes = if source.processes.is_empty() {
        vec![ProcessKind::Milling]
    } else {
        source.processes.iter().map(|row| row.process).collect()
    };
    design.purpose.processes.dedup();
    design.architecture = topology(source).map(|id| {
        let mut travel: BTreeMap<_, _> = source
            .axes
            .iter()
            .map(|axis| (axis.axis_id.0, axis.max - axis.min))
            .filter(|(axis, span)| matches!(axis, 'x' | 'y' | 'z') && (10.0..=15000.0).contains(span))
            .map(|(axis, span)| (format!("travel_{axis}_mm"), DesignParamValue::Number(span)))
            .collect();
        if let KinematicsDefinition::Delta(geometry) = &source.kinematics {
            travel.insert("arm_length_mm".into(), DesignParamValue::Number(geometry.arm_length));
            travel.insert("tower_radius_mm".into(), DesignParamValue::Number(geometry.tower_radius));
            unknowns.push(
                "Confirm the delta tower stroke and calibration. This guided copy uses symmetric towers."
                    .into(),
            );
        }
        ArchitectureChoice { catalogue_id: id.into(), params: travel }
    });
    if design.architecture.is_none() {
        unknowns.push("Choose an architecture. This definition has no recognised guided topology.".into());
    }
    design.tools.clear();
    let mut spindles = source.peripherals.iter().filter_map(|part| {
        if let PeripheralDefinition::Spindle(spindle) = part {
            Some(spindle)
        } else {
            None
        }
    });
    if let Some(spindle) = spindles.next().filter(|_| spindles.next().is_none()) {
        if let Some(entry) = catalogue.view().entries.iter().find(|entry| {
            entry.maps_to == crate::CatalogueMapping::Spindle
                && entry.name == spindle.name
                && entry.requires.is_empty()
                && entry.requires_any_of.is_empty()
        }) {
            design.tools.push(ToolChoice {
                tool_instance_id: "spindle".into(),
                catalogue_id: entry.id.clone(),
                params: BTreeMap::new(),
                mounting: ToolMounting::Head { head_id: "main".into() },
            });
            unknowns.push(
                "Confirm the spindle's catalogue parameters. Its label matched a catalogue entry.".into(),
            );
        }
    }
    if design.tools.is_empty() {
        unknowns
            .push("Choose a spindle. The source did not identify one matching catalogue component.".into());
    }
    DesignInference { request, unknowns }
}

fn topology(source: &MachineDefinition) -> Option<&'static str> {
    if matches!(source.kinematics, KinematicsDefinition::Delta(_))
        && source
            .tree
            .joints
            .iter()
            .any(|joint| matches!(joint.value_source, JointValueSource::DeltaCarriage { .. }))
    {
        return Some("linear_delta_tool_moving");
    }
    if !matches!(source.kinematics, KinematicsDefinition::Cartesian) {
        return None;
    }
    let joint = |link: &str| {
        let link = source.tree.links.iter().find(|item| item.link_id.as_str() == link)?;
        source.tree.joints.iter().find(|joint| Some(&joint.joint_id) == link.parent_joint.as_ref())
    };
    // Template axis directions are exact unit vectors.
    #[allow(clippy::float_cmp)]
    let moves = |link, driven, direction| {
        joint(link).is_some_and(|joint| {
            joint.kind == JointKind::Prismatic
                && matches!(joint.value_source, JointValueSource::Axis { axis } if axis.0 == driven)
                && joint.axis_in_parent == direction
        })
    };
    let fixed = |link| joint(link).is_some_and(|joint| joint.kind == JointKind::Fixed);
    if moves("table", 'x', [-1.0, 0.0, 0.0])
        && moves("saddle", 'y', [0.0, -1.0, 0.0])
        && fixed("column")
        && joint("table").is_some_and(|joint| joint.parent_link.as_str() == "saddle")
    {
        Some("c_frame_column_mill")
    } else if moves("table", 'y', [0.0, -1.0, 0.0]) && fixed("gantry") {
        Some("fixed_gantry_moving_table")
    } else if moves("gantry", 'y', [0.0, 1.0, 0.0]) && fixed("table") {
        Some("router_gantry_single_y")
    } else {
        None
    }
}
