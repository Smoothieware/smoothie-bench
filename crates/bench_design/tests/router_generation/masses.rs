//! Part of `router_generation`: moving masses, guide carriages and motor load.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

#[test]
fn a_sourced_guide_carriage_mass_joins_the_moving_mass_of_its_axis() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    let before = evaluate(&request, &catalogue);
    request.design.axes = before.axis_choices.clone();
    assert_eq!(request.design.axes.len(), 3);
    for axis in &mut request.design.axes {
        axis.guide.catalogue_id = "linear_rail_mgn".into();
        axis.guide.params.clear();
    }
    let after = evaluate(&request, &catalogue);
    let known = |result: &DesignEvaluation, axis: &str| {
        result
            .estimates
            .iter()
            .find(|row| row.id == "moving_mass_known" && row.axis.as_deref() == Some(axis))
            .unwrap()
            .clone()
    };
    // The default MGN12 has 2 rails with 2 blocks each, 0.030 kg per HIWIN MGN12C block: 0.12 kg per axis.
    // Only the Z blocks ride on the head, so Z gains exactly one set.
    let (old_z, new_z) = (known(&before, "z"), known(&after, "z"));
    let codes: Vec<_> = after.findings.iter().map(|row| row.finding.finding_id.clone()).collect();
    // The router starts on HGR20 guides (4 × 0.300 kg of blocks); the lighter MGN12 blocks replace them (4 × 0.030 kg).
    let added = new_z.value.unwrap() - old_z.value.unwrap_or(0.0);
    assert!(
        (added - (0.12 - 1.2)).abs() < 1e-9,
        "z added {added} kg; ready {}; findings {codes:?}; inputs {:?}",
        after.ready,
        new_z.inputs
    );
    assert!(old_z.inputs.iter().any(|input| input.contains("Z guide carriage blocks (4 × 0.300 kg)")), "{:?}", old_z.inputs);
    assert!(new_z.inputs.iter().any(|input| input.contains("Z guide carriage blocks (4 × 0.030 kg)")));
    // The head rides the X carriage, so X lists its own blocks and the Z blocks too.
    let new_x = known(&after, "x");
    assert!(new_x.inputs.iter().any(|input| input.contains("X guide carriage blocks (4 × 0.030 kg)")), "{:?}", new_x.inputs);
    let new = new_z;
    assert!(new.sources.iter().any(|source| source.contains("table 3.79")));
}

#[test]
fn every_axis_with_a_known_moving_mass_gets_a_mass_by_part_chart() {
    let catalogue = Catalogue::built_in().unwrap();
    let request = router_preset(&catalogue);
    let result = evaluate(&request, &catalogue);
    let chart = result
        .charts
        .iter()
        .find(|chart| chart.id == "moving_mass_parts_z")
        .expect("the Z axis carries the spindle, a part of known mass");
    assert_eq!(chart.y_unit, "kg");
    assert!(chart.series.iter().all(|point| point[1] > 0.0), "{:?}", chart.series);
    assert!(chart.label.contains("no known mass"), "{}", chart.label);
    assert_eq!(chart.point_labels.len(), chart.series.len());
    let sum: f64 = chart.series.iter().map(|point| point[1]).sum();
    let known = result
        .estimates
        .iter()
        .find(|row| row.id == "moving_mass_known" && row.axis.as_deref() == Some("z"))
        .and_then(|row| row.value)
        .unwrap();
    assert!((sum - known).abs() < 1e-9, "chart {sum} kg against estimate {known} kg");
}

#[test]
fn heavy_profile_rail_blocks_use_the_sourced_hiwin_weight_of_their_size() {
    let catalogue = Catalogue::built_in().unwrap();
    let mut request = router_preset(&catalogue);
    let before = evaluate(&request, &catalogue);
    request.design.axes = before.axis_choices.clone();
    for axis in &mut request.design.axes {
        axis.guide.catalogue_id = "profile_rail_hgr".into();
        axis.guide.params.clear();
    }
    let after = evaluate(&request, &catalogue);
    let z = after
        .estimates
        .iter()
        .find(|row| row.id == "moving_mass_known" && row.axis.as_deref() == Some("z"))
        .unwrap();
    // The default HGR20 has 2 rails with 2 blocks each, 0.30 kg per HGH20CA block.
    assert!(
        z.inputs.iter().any(|input| input.contains("Z guide carriage blocks (4 × 0.300 kg)")),
        "inputs {:?}",
        z.inputs
    );
    assert!(z.sources.iter().any(|source| source.contains("GW-11-6-EN-2302-K")), "{:?}", z.sources);
}

#[test]
fn a_motor_that_cannot_hold_the_known_load_is_flagged_and_a_strong_one_is_not() {
    let catalogue = Catalogue::built_in().unwrap();
    let request = router_preset(&catalogue);
    let normal = evaluate(&request, &catalogue);
    let torque_rows: Vec<_> =
        normal.estimates.iter().filter(|row| row.id == "ideal_motor_torque_known").collect();
    assert!(torque_rows.iter().all(|row| row.margin.is_some_and(|margin| margin > 0.0)), "{torque_rows:?}");
    assert!(torque_rows.iter().all(|row| row.sources.iter().any(|source| source.contains("PKP266D28M2"))));
    assert!(normal.findings.iter().all(|row| row.finding.code != "WIZ_MOTOR_TORQUE_LOW"));

    // A 5 000 kg part cannot be held by a NEMA 23 on the default screw drive.
    // The part only loads the drives when the table moves, so use the moving-table architecture.
    let mut heavy = request.clone();
    heavy.design.purpose.part_mass_kg = 5000.0;
    heavy.design.architecture.as_mut().unwrap().catalogue_id = "fixed_gantry_moving_table".into();
    let result = evaluate(&heavy, &catalogue);
    assert!(
        result.findings.iter().any(|row| row.finding.code == "WIZ_MOTOR_TORQUE_LOW"),
        "{:?}",
        result.estimates.iter().filter(|row| row.id == "ideal_motor_torque_known").map(|row| (&row.axis, row.value, row.margin)).collect::<Vec<_>>()
    );
}
