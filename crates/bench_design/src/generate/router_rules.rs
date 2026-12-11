//! Advice rules for the first router workflow. Evidence uses checked values from the catalogue.
use super::{advice, axes::RouterAxis, DesignEstimate, ResolvedTool};
use crate::{CatalogueFrameClass, DesignFinding};
use bench_config::check::Suggestion;
use bench_config::definition::design::{MachineDesign, PlateShape};
use bench_config::definition::{HomeDirection, ProcessKind};
use serde_json::json;

#[allow(clippy::too_many_arguments)] // Each argument is a separate input of the rule set.
pub(super) fn evaluate(
    design: &MachineDesign,
    tool: &ResolvedTool<'_>,
    axes: &[RouterAxis; 3],
    frame: &CatalogueFrameClass,
    has_cutter: bool,
    has_probe: bool,
    estimates: &[DesignEstimate],
    findings: &mut Vec<DesignFinding>,
) {
    for &process in &design.purpose.processes {
        if process != ProcessKind::Milling && !(has_probe && process == ProcessKind::Probing) {
            let id = serde_json::to_value(process)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default();
            findings.push(advice::warning(
                design,
                ("WIZ_PURPOSE_TOOL_MISSING", "tools"),
                &id,
                format!("The selected tools cannot perform the requested {id} process."),
                &json!([process, tool.entry.id]),
                vec!["The supported process list follows the configured spindle and touch probe.".into()],
                None,
            ));
        }
    }
    for (index, axis) in axes.iter().enumerate() {
        if let Some(tipping) = estimates.iter().find(|row| {
            row.id == "table_tipping_acceleration"
                && row.axis.as_deref() == Some(axis.name)
                && row.margin.is_some_and(|margin| margin < 0.0)
        }) {
            let mut evidence = tipping.inputs.clone();
            if let Some(threshold) = tipping.value {
                evidence.push(format!("Tipping threshold {threshold:.2} mm/s²."));
            }
            evidence.extend(tipping.assumptions.clone());
            evidence.extend(tipping.sources.clone());
            findings.push(advice::warning(
                design, ("WIZ_PART_TIPPING", "axes"), axis.name,
                "The moving table could tip an unclamped part with these proportions. Review the workholding or lower acceleration in the expert builder.".into(),
                &json!([design.architecture.as_ref().map(|choice| &choice.catalogue_id),
                    rounded(design.purpose.part_size_mm[index]), rounded(design.purpose.part_size_mm[2]),
                    axis.axis.max_acceleration]),
                evidence, None,
            ));
        }
        let travel = axis.travel_mm;
        let part_size = design.purpose.part_size_mm[index];
        if travel < part_size {
            findings.push(advice::warning(
                design,
                ("WIZ_TRAVEL_TOO_SHORT", "axes"),
                axis.name,
                format!("{} travel is shorter than the intended part.", axis.name.to_uppercase()),
                &json!([rounded(travel), rounded(part_size)]),
                vec![format!("Travel {travel:.2} mm; part dimension {part_size:.2} mm.")],
                None,
            ));
        }
        let resolution = 1.0 / axis.steps_per_mm;
        let tolerance = design.purpose.tolerance_mm;
        if resolution > tolerance {
            findings.push(advice::warning(design, ("WIZ_PULSE_RESOLUTION", "axes"), axis.name,
                format!("One {} pulse exceeds the target tolerance.", axis.name.to_uppercase()),
                &json!({"values": [rounded(resolution), rounded(tolerance)],
                    "choices": [axis.drive_id, axis.motor_id]}),
                vec![format!("{resolution:.6} mm per pulse; target {tolerance:.6} mm. Backlash and elasticity are excluded.")], None));
        }
        if axis.axis.home_direction == HomeDirection::None {
            findings.push(advice::warning(
                design,
                ("WIZ_HOMING_DISABLED", "axes"),
                axis.name,
                format!("{} has no homing direction.", axis.name.to_uppercase()),
                &json!(axis.axis.home_direction),
                vec![],
                None,
            ));
        }
    }
    if !has_cutter {
        findings.push(advice::warning(
            design,
            ("WIZ_STARTER_CUTTER_MISSING", "tools"),
            &tool.choice.tool_instance_id,
            "The spindle has no compatible starter cutter in the guided setup.".into(),
            &json!([tool.entry.id, tool.choice.params]),
            vec!["The resulting mount starts empty.".into()],
            None,
        ));
    }
    if let Some([max_x, max_y, _]) = design.purpose.footprint_limit_mm {
        let [width, depth] = super::router::frame_footprint(design, frame, axes);
        if width > max_x || depth > max_y {
            findings.push(advice::warning(design, ("WIZ_FOOTPRINT_LIMIT", "architecture"), "frame",
                "The schematic frame exceeds the requested footprint.".into(),
                &json!([rounded(width), rounded(depth), rounded(max_x), rounded(max_y)]),
                vec![format!("Frame {width:.2} × {depth:.2} mm; limit {max_x:.2} × {max_y:.2} mm. Enclosure and cable clearance are excluded.")], None));
        }
    }
    let head = &design.heads[0];
    if !matches!(head.plate.shape, PlateShape::Rectangle { .. }) {
        findings.push(advice::blocking(
            "WIZ_ROUTER_PLATE_SHAPE",
            "layout",
            &head.head_id,
            "This router generator requires a rectangular plate.",
        ));
    }
    if let Some(placement) =
        head.placements.iter().find(|row| row.tool_instance_id == tool.choice.tool_instance_id)
    {
        if placement.side == bench_config::definition::design::PlateSide::Inside {
            findings.push(advice::blocking(
                "WIZ_MOUNT_SIDE_UNSUPPORTED",
                "layout",
                &tool.choice.tool_instance_id,
                "This router generator uses the front face of the plate.",
            ));
        }
    }
    if let Some(height) = head.heights.iter().find(|row| row.tool_instance_id == tool.choice.tool_instance_id)
    {
        if height.lifter.is_some() {
            findings.push(advice::blocking(
                "WIZ_LIFTER_GENERATOR",
                "heights",
                &tool.choice.tool_instance_id,
                "This router generator has no tooling lifter.",
            ));
        }
        if let Some([min, max]) = tool.entry.head.as_ref().and_then(|head| head.adjustment_mm) {
            if height.offset_mm < min || height.offset_mm > max {
                let clamped = height.offset_mm.clamp(min, max);
                let mut heads = design.heads.clone();
                if let Some(adjusted) =
                    heads.iter_mut().find(|row| row.head_id == head.head_id).and_then(|row| {
                        row.heights.iter_mut().find(|row| row.tool_instance_id == height.tool_instance_id)
                    })
                {
                    adjusted.offset_mm = clamped;
                    adjusted.forced = false;
                }
                findings.push(advice::warning(
                    design,
                    ("WIZ_HEIGHT_OUTSIDE_RANGE", "heights"),
                    &tool.choice.tool_instance_id,
                    "The spindle height is outside the catalogue slide range.".into(),
                    &json!([tool.entry.id, rounded(height.offset_mm), min, max]),
                    vec![format!(
                        "Offset {:.2} mm; catalogue range {min:.2} to {max:.2} mm.",
                        height.offset_mm
                    )],
                    Some(Suggestion::EditDefinition {
                        description: format!("Set spindle height to {clamped:.2} mm"),
                        patch: json!({"design": {"heads": heads}}),
                    }),
                ));
            }
        }
    }
}

fn rounded(value: f64) -> f64 {
    (value * 1_000_000.0).round() / 1_000_000.0
}
