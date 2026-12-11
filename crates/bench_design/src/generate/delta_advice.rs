//! Horizontal rod reach before a linear delta can be generated.
use super::{advice, number, physics::estimate, DesignEvaluation};
use crate::CatalogueValue;
use bench_config::definition::design::MachineDesign;
use serde_json::json;
use std::collections::BTreeMap;

const SOLVER: &str =
    "Pinned SmoothieV2 LinearDeltaSolution::cartesian_to_actuator and machine model specification, Linear delta.";

pub(super) fn evaluate(
    design: &MachineDesign,
    settings: &BTreeMap<String, CatalogueValue>,
    result: &mut DesignEvaluation,
) {
    let (Some(arm), Some(radius)) = (number(settings, "arm_length_mm"), number(settings, "tower_radius_mm"))
    else {
        return;
    };
    let [width, depth, _] = design.purpose.part_size_mm;
    // The part is centred. Each tower's farthest rectangle corner lies on the opposite side in X and Y.
    // The two front towers have the same maximum for a centred rectangle.
    let front = (radius * 3.0_f64.sqrt() / 2.0 + width / 2.0).hypot(radius / 2.0 + depth / 2.0);
    let back = (width / 2.0).hypot(radius + depth / 2.0);
    let reach = front.max(back);
    let margin = arm - reach;
    let inputs = vec![
        format!("Arm length {arm:.2} mm"),
        format!("Tower radius {radius:.2} mm"),
        format!("Centred part {width:.2} × {depth:.2} mm"),
        format!("Farthest corner {reach:.2} mm from a tower"),
    ];
    let assumptions = vec![
        "Nominal tower positions, with no trims or tool offsets. Carriage travel, collisions and tool loads need separate checks.".into(),
    ];
    let mut row = estimate(
        "delta_horizontal_reach",
        "Distance to the farthest part corner",
        None,
        (Some(reach), "mm"),
        ("linear_delta_rod_projection", "d = max hypot(x − tower X, y − tower Y)"),
    );
    row.inputs.clone_from(&inputs);
    row.assumptions.clone_from(&assumptions);
    row.sources.push(SOLVER.into());
    row.margin = Some(margin);
    result.estimates.push(row);

    let gain = (margin > 0.0).then(|| reach / ((arm - reach) * (arm + reach)).sqrt());
    let mut row = estimate(
        "delta_horizontal_gain",
        "Worst horizontal tower-to-tool speed ratio",
        None,
        (gain, "×"),
        ("linear_delta_horizontal_gain", "gain = d / √(L² − d²)"),
    );
    row.inputs.clone_from(&inputs);
    row.assumptions.clone_from(&assumptions);
    row.sources.push(SOLVER.into());
    if gain.is_none() {
        row.unavailable_reason = Some("The farthest corner is at or beyond the horizontal rod limit.");
    }
    result.estimates.push(row);

    if margin <= 0.0 {
        let mut evidence = inputs;
        evidence.push(format!("Remaining horizontal reach {margin:.2} mm."));
        evidence.extend(assumptions);
        evidence.push(SOLVER.into());
        let dimensions = [arm, radius, width, depth].map(|value| (value * 100.0).round() / 100.0);
        result.findings.push(advice::warning(
            design,
            ("WIZ_DELTA_REACH", "architecture"),
            "part",
            "At least one part corner is at or beyond the rod limit. Review the arm length, tower radius or part footprint.".into(),
            &json!([design.architecture.as_ref().map(|choice| &choice.catalogue_id), dimensions]),
            evidence,
            None,
        ));
    }
}
