//! Permissible speed of a rotating screw against the length between its supports (its critical, or whirling,
//! speed), one chart per screw-driven axis, and a warning when the axis speed asks for more.
use super::{advice, axes::RouterAxis, DesignChart, DesignFinding};
use crate::{Catalogue, CatalogueValue};
use bench_config::definition::design::{AxisDesign, MachineDesign};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::sync::OnceLock;

#[derive(Deserialize)]
struct ScrewSteel {
    youngs_modulus_n_mm2: f64,
    density_kg_mm3: f64,
    safety_factor: f64,
    source: String,
    end_support_factor: BTreeMap<String, f64>,
}

fn steel() -> &'static ScrewSteel {
    static VALUE: OnceLock<ScrewSteel> = OnceLock::new();
    VALUE.get_or_init(|| {
        toml::from_str(include_str!("../../catalogue/constants/screw_steel.toml"))
            .expect("validated screw steel constants")
    })
}

/// Permissible speed in rpm of a solid round steel shaft: `60 λ² / (2π l²) · sqrt(E I / (γ A))`, times the
/// safety factor, where `sqrt(I / A)` of a round section is a quarter of its diameter.
fn permissible_rpm(factor: f64, diameter_mm: f64, length_mm: f64) -> f64 {
    let steel = steel();
    // N/mm² to kg·mm/s²/mm²: a factor of 1000 turns metres into millimetres.
    let wave = (steel.youngs_modulus_n_mm2 * 1000.0 / steel.density_kg_mm3).sqrt();
    60.0 * factor * factor / (TAU * length_mm * length_mm) * (diameter_mm / 4.0) * wave * steel.safety_factor
}

struct Screw {
    factor: f64,
    diameter_mm: f64,
    length_mm: f64,
    needed_rpm: f64,
}

/// The rotating screw of one axis, if its drive has one.
fn screw(axis: &RouterAxis, choice: &AxisDesign, catalogue: &Catalogue) -> Option<Screw> {
    // A rotating nut leaves the screw still, so it cannot whirl.
    if choice.drive.catalogue_id.contains("rotating_nut") {
        return None;
    }
    let entry = catalogue.get(&choice.drive.catalogue_id)?;
    let part = entry.evaluate(&super::values(&choice.drive.params)).ok()?;
    let Some(CatalogueValue::Text(support)) = part.values.get("end_support") else { return None };
    let lead = super::number(&part.values, "lead_mm")?;
    let diameter_mm = super::number(&part.values, "diameter_mm")?;
    // The catalogue default length says nothing about this machine; only a length the user typed counts.
    let length_mm = choice
        .drive
        .params
        .contains_key("unsupported_mm")
        .then(|| super::number(&part.values, "unsupported_mm"))
        .flatten()
        .unwrap_or(axis.rail_mm);
    Some(Screw {
        factor: *steel().end_support_factor.get(support)?,
        diameter_mm,
        length_mm,
        needed_rpm: 60.0 * axis.axis.max_speed / lead,
    })
}

/// Adds the chart of every screw-driven axis, with a warning for one that exceeds its limit.
pub(super) fn evaluate(
    design: &MachineDesign,
    axes: &[RouterAxis; 3],
    choices: &[AxisDesign],
    catalogue: &Catalogue,
    charts: &mut Vec<DesignChart>,
    findings: &mut Vec<DesignFinding>,
) {
    for axis in axes {
        let Some(choice) = choices.iter().find(|row| row.axis_group == axis.name) else { continue };
        let Some(screw) = screw(axis, choice, catalogue) else { continue };
        let limit = permissible_rpm(screw.factor, screw.diameter_mm, screw.length_mm);
        let name = axis.name.to_uppercase();
        charts.push(DesignChart {
            id: format!("screw_critical_speed_{}", axis.name),
            label: format!(
                "{name} screw: permissible speed (this axis needs {:.0} rpm)",
                screw.needed_rpm
            ),
            x_unit: "mm".into(),
            y_unit: "rpm".into(),
            series: (5..=15)
                .map(|step| {
                    let length = screw.length_mm * f64::from(step) / 10.0;
                    [length, permissible_rpm(screw.factor, screw.diameter_mm, length)]
                })
                .collect(),
            source: format!(
                "{}. Uses the nominal {} mm diameter; the thread root is smaller, so the real limit is lower.",
                steel().source, screw.diameter_mm
            ),
            operating_x: Some(screw.length_mm),
            point_labels: Vec::new(),
        });
        if screw.needed_rpm > limit {
            findings.push(advice::warning(
                design,
                ("WIZ_SCREW_CRITICAL_SPEED", "axes"),
                axis.name,
                format!(
                    "The {name} screw would turn at {:.0} rpm at full speed; over {:.0} mm it may whirl above {limit:.0} rpm.",
                    screw.needed_rpm, screw.length_mm
                ),
                &serde_json::json!([screw.diameter_mm, screw.length_mm.round(), screw.needed_rpm.round()]),
                vec![steel().source.clone()],
                None,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::permissible_rpm;

    #[test]
    fn matches_the_published_short_form_of_the_equation() {
        // THK equation (7): N1 = λ2 · d1 / l² · 10^7 with λ2 = 15.1 for fixed-supported ends.
        let published = 15.1 * 16.0 / (1000.0 * 1000.0) * 1e7;
        assert!((permissible_rpm(3.927, 16.0, 1000.0) / published - 1.0).abs() < 0.01);
    }
}
