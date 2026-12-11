//! Structural validation of a `MachineDefinition` (spec 03 3.14). `validate` is pure and returns every finding,
//! never stopping at the first. Two codes need facts the definition does not hold and have their own entry points:
//! `def.actuator_unbound` ([`check_declared_actuators`], needs a board's `Declare` records) and `def.mesh_missing`
//! ([`check_meshes`], needs the file system, injected as a predicate).
//!
//! Each rule owns its codes so one defect yields one code: references to endstops and probes through inputs are
//! `def.input_unreferenced` only, a peripheral's tool mount is `def.tool_mount_missing` only, and tree links behind
//! an unknown reference are neither cycles nor orphans.
mod camera;
mod design;
mod kinematics;
mod names;
mod pins;
mod references;
mod tree;
mod values;

use crate::board::BoardDefinition;
use crate::definition::{Attachment, MachineDefinition, PeripheralDefinition, Shape};
use crate::finding::{DefinitionFinding, DEF_ACTUATOR_UNBOUND, DEF_MESH_MISSING};
use bench_types::{ActuatorId, BoardId};
use names::Names;

pub use camera::check_camera;
pub use design::check_answers as check_design_answers;

/// Validates `definition` against the boards of the fleet (only boards whose `machine_id` names this machine
/// belong to it, spec 03 3.2.0). Returns all findings in definition order.
#[must_use]
pub fn validate(definition: &MachineDefinition, boards: &[BoardDefinition]) -> Vec<DefinitionFinding> {
    let names = Names::collect(definition);
    let mut findings = Vec::new();
    values::check(definition, &mut findings);
    design::check(definition, &mut findings);
    for (index, camera) in definition.cameras.iter().enumerate() {
        findings.extend(check_camera(camera, definition, &format!("/cameras/{index}")));
    }
    references::check(definition, &names, &mut findings);
    tree::check(definition, &names, &mut findings);
    kinematics::check(definition, &names, &mut findings);
    pins::check(definition, boards, &mut findings);
    findings
}

/// `def.actuator_unbound`: actuators that `board` declared (its `Declare` records) without a binding in the
/// definition. A binding without a board counts for the machine's only board.
#[must_use]
pub fn check_declared_actuators(
    definition: &MachineDefinition,
    board: &BoardId,
    declared: &[ActuatorId],
) -> Vec<DefinitionFinding> {
    declared
        .iter()
        .filter(|actuator| {
            !definition.actuators.iter().any(|binding| {
                binding.actuator == **actuator && binding.board.as_ref().is_none_or(|bound| bound == board)
            })
        })
        .map(|actuator| {
            DefinitionFinding::new(
                DEF_ACTUATOR_UNBOUND,
                "/actuators",
                format!(
                    "{} declares actuator {} but no binding is defined for it",
                    board.as_str(),
                    actuator.0
                ),
            )
            .with_suggestion("add an [[actuators]] entry for this actuator")
        })
        .collect()
}

/// `def.mesh_missing`: every `MeshFile` (link visuals and collision shapes, workholding footprints, the enclosure)
/// whose path `mesh_exists` rejects.
#[must_use]
pub fn check_meshes(
    definition: &MachineDefinition,
    mesh_exists: &dyn Fn(&str) -> bool,
) -> Vec<DefinitionFinding> {
    let mut shapes: Vec<(String, &Shape)> = Vec::new();
    for (l, link) in definition.tree.links.iter().enumerate() {
        shapes.extend(
            link.visual
                .iter()
                .enumerate()
                .map(|(v, x)| (format!("/tree/links/{l}/visual/{v}/shape"), &x.shape)),
        );
        shapes.extend(
            link.collision
                .iter()
                .enumerate()
                .map(|(c, x)| (format!("/tree/links/{l}/collision/{c}/shape"), &x.shape)),
        );
    }
    shapes.extend(
        definition
            .workholding
            .iter()
            .enumerate()
            .map(|(w, x)| (format!("/workholding/{w}/footprint"), &x.footprint)),
    );
    if let Some(enclosure) = &definition.environment.enclosure {
        shapes.push(("/environment/enclosure".to_owned(), enclosure));
    }
    shapes
        .into_iter()
        .filter_map(|(path, shape)| match shape {
            Shape::MeshFile { path: file, .. } if !mesh_exists(file) => Some(
                DefinitionFinding::new(DEF_MESH_MISSING, path, format!("mesh file `{file}` does not exist"))
                    .with_suggestion("a placeholder box is drawn instead"),
            ),
            _ => None,
        })
        .collect()
}

/// Ids a probe's `attached_to` may name: tree attachments and tool mounts.
fn attachment_ids(definition: &MachineDefinition) -> impl Iterator<Item = &str> {
    definition
        .tree
        .links
        .iter()
        .flat_map(|link| link.attachments.iter().map(Attachment::reference_id))
        .chain(definition.tools.iter().map(|mount| mount.mount_id.as_str()))
}

/// Peripherals that are heaters, by id.
fn is_heater(peripheral: &PeripheralDefinition) -> bool {
    matches!(peripheral, PeripheralDefinition::Heater(_))
}
