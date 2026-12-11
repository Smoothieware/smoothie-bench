//! Domain findings and explicit opt-in acknowledgements.
use bench_config::check::{Finding, Subject, Suggestion};
use bench_config::definition::design::MachineDesign;
use bench_config::FindingSeverity;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use ts_rs::TS;

/// A compatibility-shaped finding with its context in the guided editor.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct DesignFinding {
    /// Stable finding and actionable suggestions.
    #[serde(flatten)]
    pub finding: Finding,
    /// Step where the concern can be fixed.
    pub step: &'static str,
    /// Hash of the inputs used by this rule. Blocking findings cannot be forced.
    pub subject_hash: Option<String>,
    /// Canonical rule inputs captured with a new acknowledgement.
    pub subject_inputs: Option<String>,
    /// Values and assumptions used to show how the finding was calculated.
    pub evidence: Vec<String>,
    /// An acknowledgement exists for a previous version of the relevant inputs.
    pub acknowledgement_expired: bool,
    /// Why the acknowledgement no longer applies.
    pub acknowledgement_expiry_reason: Option<&'static str>,
}

impl DesignFinding {
    /// Whether this result prevents writing a new or regenerated definition.
    #[must_use]
    pub fn blocks_write(&self) -> bool {
        self.finding.severity == FindingSeverity::Error && !self.finding.acknowledged
    }
}

fn finding(code: &'static str, step: &'static str, subject: &str, message: String) -> DesignFinding {
    let subject = match step {
        "axes" => Subject::Axis { id: subject.into() },
        "electronics" => Subject::Pin { id: subject.into() },
        _ => Subject::Peripheral { id: subject.into() },
    };
    DesignFinding {
        finding: Finding {
            finding_id: format!("{code}:{}", subject.key()),
            code,
            severity: FindingSeverity::Error,
            board_id: None,
            title: message.clone(),
            message,
            subject,
            config_location: None,
            suggestions: Vec::new(),
            acknowledgeable: false,
            acknowledged: false,
        },
        step,
        subject_hash: None,
        subject_inputs: None,
        evidence: Vec::new(),
        acknowledgement_expired: false,
        acknowledgement_expiry_reason: None,
    }
}

pub(crate) fn blocking(
    code: &'static str,
    step: &'static str,
    subject: &str,
    message: impl Into<String>,
) -> DesignFinding {
    finding(code, step, subject, message.into())
}

pub(crate) fn warning(
    design: &MachineDesign,
    rule: (&'static str, &'static str),
    subject: &str,
    message: String,
    inputs: &Value,
    evidence: Vec<String>,
    suggestion: Option<Suggestion>,
) -> DesignFinding {
    let (code, step) = rule;
    let mut result = finding(code, step, subject, message);
    let subject_inputs = inputs.to_string();
    let hash = hash_text(&subject_inputs);
    let acknowledgement = design
        .acknowledgements
        .iter()
        .find(|ack| ack.finding_id == result.finding.finding_id && ack.code == code);
    let expiry = acknowledgement.and_then(|ack| {
        if ack.subject_hash == hash
            || (ack.subject_inputs.is_none()
                && inputs
                    .get("values")
                    .is_some_and(|values| hash_text(&values.to_string()) == ack.subject_hash))
        {
            return None;
        }
        let Some(baseline) = ack
            .subject_inputs
            .as_ref()
            .filter(|text| hash_text(text) == ack.subject_hash)
            .and_then(|text| serde_json::from_str::<Value>(text).ok())
        else {
            return Some("The inputs changed and this acknowledgement has no verifiable baseline.");
        };
        changed_input(&baseline, inputs)
    });
    result.finding.severity = FindingSeverity::Warning;
    result.finding.acknowledgeable = true;
    result.finding.acknowledged = acknowledgement.is_some() && expiry.is_none();
    result.finding.suggestions.extend(suggestion);
    result.subject_hash = Some(hash);
    result.subject_inputs = Some(subject_inputs);
    result.evidence = evidence;
    result.acknowledgement_expired = expiry.is_some();
    result.acknowledgement_expiry_reason = expiry;
    result
}

fn hash_text(text: &str) -> String {
    format!("{:x}", Sha256::digest(text))
}

fn changed_input(baseline: &Value, current: &Value) -> Option<&'static str> {
    match (baseline, current) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64()?, b.as_f64()?);
            // Accommodate IEEE rounding at the inclusive 5% boundary, even for small values.
            let scale = a.abs().max(b.abs());
            ((a - b).abs() > 0.05 * a.abs() + 4.0 * f64::EPSILON * scale)
                .then_some("A numeric input changed by more than 5% since you forced this finding.")
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            a.iter().zip(b).find_map(|(old, new)| changed_input(old, new))
        }
        (Value::Object(a), Value::Object(b)) if a.keys().eq(b.keys()) => {
            a.iter().find_map(|(key, old)| changed_input(old, &b[key]))
        }
        _ => (baseline != current).then_some("A choice used by this finding changed since you forced it."),
    }
}
