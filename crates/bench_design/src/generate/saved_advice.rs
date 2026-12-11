//! Advice about the saved guided answers, separate from the board compatibility checker.
use super::{evaluate_design, lookup, DesignFinding, DesignRequest};
use crate::{Catalogue, CatalogueCategory, CatalogueMapping, CatalogueSupport};
use bench_config::definition::design::{Acknowledgement, MachineDesign};
use bench_config::MachineDefinition;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Guidance evaluated using the answers that belong to a saved definition revision.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct SavedDesignAdvice {
    /// Current findings, including valid and expired acknowledgements.
    pub findings: Vec<DesignFinding>,
    /// Saved acknowledgements for rules that are no longer reporting a finding.
    pub inactive_acknowledgements: Vec<Acknowledgement>,
    /// Selected catalogue tools without a simulation model. Absent for an unavailable catalogue.
    pub unmodelled_tools: Option<Vec<String>>,
}

/// Explicit opt-in or removal at a named saved definition revision.
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(tag = "action", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
#[ts(export_to = "../../../shared-types/generated/")]
pub enum DesignAcknowledgementChange {
    /// Force a current, forceable finding for the reviewed input hash.
    Force {
        /// Identity of the finding.
        finding_id: String,
        /// The exact inputs reviewed in Compatibility.
        subject_hash: String,
    },
    /// Remove acknowledgement for this finding, including an expired acknowledgement.
    Unforce {
        /// Identity of the finding.
        finding_id: String,
    },
}

/// Only current findings can be forced. Existing acknowledgements remain removable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcknowledgementError {
    /// The rule is missing or cannot be forced.
    Unavailable,
    /// The submitted hash does not describe the current rule inputs.
    InputsChanged,
}

/// Evaluate saved guided inputs without changing any simulated fields.
#[must_use]
pub fn saved_design_advice(
    definition: &MachineDefinition,
    catalogue: &Catalogue,
) -> Option<SavedDesignAdvice> {
    let design = definition.design.as_ref()?;
    let request = DesignRequest { name: definition.name.clone(), design: design.clone() };
    let findings = evaluate_design(&request, definition.machine_id.clone(), catalogue).findings;
    let inactive_acknowledgements = design
        .acknowledgements
        .iter()
        .filter(|ack| {
            !findings.iter().any(|row| {
                row.finding.finding_id == ack.finding_id
                    && row.finding.code == ack.code
                    && row.finding.acknowledgeable
            })
        })
        .cloned()
        .collect();
    let unmodelled_tools = (design.catalogue_version == catalogue.view().version).then(|| {
        design
            .tools
            .iter()
            .filter_map(|tool| {
                let entry = lookup(catalogue, &tool.catalogue_id, CatalogueCategory::Tool)?;
                (entry.maps_to == CatalogueMapping::Unmodelled
                    || matches!(entry.support, CatalogueSupport::VisualOnly | CatalogueSupport::Planned))
                .then(|| format!("{} ({})", entry.name, tool.tool_instance_id))
            })
            .collect()
    });
    Some(SavedDesignAdvice { findings, inactive_acknowledgements, unmodelled_tools })
}

/// Apply an acknowledgement against advice evaluated at the same revision. Returns true on change.
pub fn change_design_acknowledgement(
    design: &mut MachineDesign,
    advice: &SavedDesignAdvice,
    change: DesignAcknowledgementChange,
    forced_at: String,
) -> Result<bool, AcknowledgementError> {
    match change {
        DesignAcknowledgementChange::Force { finding_id, subject_hash } => {
            let finding = advice
                .findings
                .iter()
                .find(|row| row.finding.finding_id == finding_id && row.finding.acknowledgeable)
                .ok_or(AcknowledgementError::Unavailable)?;
            if finding.subject_hash.as_deref() != Some(subject_hash.as_str()) {
                return Err(AcknowledgementError::InputsChanged);
            }
            if finding.finding.acknowledged {
                return Ok(false);
            }
            design.acknowledgements.retain(|ack| ack.finding_id != finding_id);
            design.acknowledgements.push(Acknowledgement {
                finding_id,
                code: finding.finding.code.into(),
                subject_hash,
                subject_inputs: finding.subject_inputs.clone(),
                forced_at,
                note: None,
            });
            Ok(true)
        }
        DesignAcknowledgementChange::Unforce { finding_id } => {
            let previous = design.acknowledgements.len();
            design.acknowledgements.retain(|ack| ack.finding_id != finding_id);
            Ok(design.acknowledgements.len() != previous)
        }
    }
}
