//! Nominal paired-arm geometry and rigid-carriage stiffness for a triangular delta head.
use super::{advice, linear_delta, physics::estimate, DesignEvaluation, DesignRequest, ResolvedTool};
use crate::layout;
use bench_config::definition::design::{PlateShape, ToolMounting};
use bench_config::definition::{Shape, VisualDefinition};
use glam::{DVec2, DVec3};
use serde_json::json;
use std::collections::BTreeMap;
use std::f64::consts::TAU;

const TRUSS: &str = "https://ocw.mit.edu/courses/res-2-002-finite-element-procedures-for-solids-and-structures-spring-2010/resources/lecture-8-1/ (MIT OpenCourseWare, linear stiffness of a truss element)";
const LINKAGE: &str =
    "Pinned SmoothieV2 LinearDeltaSolution and the wizard's symmetric triangular head model.";
const RINGS: [f64; 2] = [0.5, 1.0];
const WORKSPACE_HEIGHT_STEPS: u8 = 12;
const RADIAL_DIRECTIONS: u8 = 24;

pub(super) fn evaluate(
    request: &DesignRequest,
    geometry: &linear_delta::Geometry,
    bottom: f64,
    tools: (&ResolvedTool<'_>, Option<&ResolvedTool<'_>>),
    result: &mut DesignEvaluation,
) {
    let Some(head) = request.design.heads.first() else { return };
    let linkage = head.delta_linkage.as_ref();
    let section = linkage.and_then(|linkage| linkage.rod_area_mm2);
    let modulus = linkage.and_then(|linkage| linkage.rod_modulus_gpa);
    let spacing = linkage.and_then(|linkage| linkage.hinge_spacing_mm);
    let diameter = linkage.and_then(|linkage| linkage.rod_diameter_mm);
    let side = match head.plate.shape {
        PlateShape::DeltaTriangle { side } => Some(side),
        _ => None,
    };
    let spacing_valid = side.zip(spacing).filter(|(side, spacing)| spacing < side);
    if side.zip(spacing).is_some_and(|(side, spacing)| spacing >= side) {
        result.findings.push(advice::blocking(
            "WIZ_DELTA_HINGE_SPACING",
            "architecture",
            &head.head_id,
            "The hinge centres must be closer together than the triangle side length.",
        ));
    }
    let rod_spring = match (section, modulus, spacing_valid) {
        (Some(section), Some(modulus), Some(_)) => Some(1_000.0 * section * modulus / geometry.arm),
        _ => None,
    };
    let ratio = geometry.radius / geometry.arm;
    let lateral = rod_spring.map(|spring| 3.0 * spring * ratio.powi(2));
    let yaw = rod_spring
        .zip(spacing)
        .map(|(spring, spacing)| 6.0 * spring * (spacing * 0.5 * ratio).powi(2) / 1_000.0);
    let missing = if side.is_none() {
        "Use a triangular delta head to specify its paired hinge geometry."
    } else {
        "Enter the actual rod section, axial modulus and a hinge spacing smaller than the plate side."
    };
    for (id, label, value, unit, formula) in [
        (
            "delta_ideal_lateral_stiffness",
            "Centred lateral stiffness from the arms",
            lateral,
            "N/mm",
            "k = 3 (EA/L) (R/L)²",
        ),
        (
            "delta_ideal_yaw_stiffness",
            "Centred yaw stiffness from the arms",
            yaw,
            "N·m/rad",
            "k = 6 (EA/L) (sR/2L)² / 1000",
        ),
    ] {
        let mut row = estimate(id, label, None, (value, unit), (id, formula));
        row.inputs = [
            format!("Arm length L = {:.2} mm; effective radius R = {:.2} mm.", geometry.arm, geometry.radius),
            format!(
                "User-entered section A = {}; axial modulus E = {}; hinge spacing s = {}.",
                input(section, "mm²"),
                input(modulus, "GPa"),
                input(spacing, "mm")
            ),
        ]
        .into();
        row.assumptions.push("Six identical pin-jointed rods. Rigid plate, rails and locked carriages. Small displacements about the centred pose, with pitch and roll constrained. Joint play, frame compliance and cutting loads are outside this estimate.".into());
        row.sources = vec![TRUSS.into(), LINKAGE.into()];
        row.unavailable_reason = value.is_none().then_some(missing);
        result.estimates.push(row);
    }
    let mut clearance = estimate(
        "delta_sampled_arm_clearance",
        "Smallest sampled arm clearance",
        None,
        (None, "mm"),
        ("delta_swept_rod_samples", "min distance(rod centreline segment, tool body) − rod outer radius"),
    );
    clearance.sources.push(LINKAGE.into());
    clearance.assumptions.push("Nominal equal-length parallel pairs. Samples use the centre and two radial rings in 24 directions at 13 heights. The result describes sampled rigid bodies and excludes joint housings, screws and cables.".into());
    let Some(((side, spacing), diameter)) = spacing_valid.zip(diameter) else {
        clearance.unavailable_reason =
            Some("Enter the actual rod diameter and hinge spacing for a triangular plate.");
        result.estimates.push(clearance);
        return;
    };
    let bodies: Vec<_> = std::iter::once(tools.0).chain(tools.1)
        .filter(|tool| matches!(&tool.choice.mounting, ToolMounting::Head { head_id } if head_id == &head.head_id))
        .flat_map(|tool| {
            let mount = layout::tool_transform(head, tool);
            let solids = tool.entry.head.iter().flat_map(|model| &model.body_profile)
                .filter_map(|index| tool.part.visuals.get(usize::from(*index)));
            solids.filter(|visual| matches!(visual.shape, Shape::Box { .. } | Shape::Cylinder { .. } | Shape::Sphere { .. } | Shape::Capsule { .. }))
                .map(move |visual| (&tool.choice.tool_instance_id, layout::place_visual(visual, mount)))
        }).collect();
    if bodies.is_empty() {
        clearance.unavailable_reason = Some("None of the head tools supplies a modelled rigid body.");
        result.estimates.push(clearance);
        return;
    }
    let centre = layout::delta_inradius(side);
    let local =
        |point: DVec3| DVec3::new(-point.x, centre - point.y, point.z - head.plate.thickness_mm / 2.0);
    let mut minimum = f64::INFINITY;
    let mut by_tool = BTreeMap::new();
    for (id, body) in &bodies {
        let sample = sample_body(geometry, bottom, spacing, centre, |a, b| {
            segment_distance_squared(body, local(a), local(b)).sqrt() - diameter * 0.5
        });
        minimum = minimum.min(sample.0);
        let closest = by_tool.entry(*id).or_insert((sample.0, sample.1, body));
        if sample.0 < closest.0 {
            *closest = (sample.0, sample.1, body);
        }
    }
    for (id, (distance, pose, body)) in by_tool {
        if distance <= 0.0 {
            result.findings.push(advice::warning(
                &request.design, ("WIZ_DELTA_ARM_INTERFERENCE", "layout"), id,
                format!("A sampled arm intersects the body of {id}. Move the tool, check its height, or change the linkage geometry."),
                &json!([geometry.arm, geometry.radius, side, spacing, diameter, body.shape, body.offset,
                    geometry.z_home, bottom]),
                vec![format!("Sampled clearance {:.2} mm at X{:.2} Y{:.2} Z{:.2}.", distance, pose.x, pose.y, pose.z)],
                None,
            ));
        }
    }
    clearance.value = minimum.is_finite().then_some(minimum);
    clearance.inputs = vec![format!(
        "Rod outer diameter {diameter:.2} mm; hinge spacing {spacing:.2} mm; plate side {side:.2} mm."
    )];
    result.estimates.push(clearance);
}

fn input(value: Option<f64>, unit: &str) -> String {
    value.map_or_else(|| "unknown".into(), |value| format!("{value:.2} {unit}"))
}

fn sample_body(
    geometry: &linear_delta::Geometry,
    bottom: f64,
    spacing: f64,
    centre: f64,
    clearance: impl Fn(DVec3, DVec3) -> f64,
) -> (f64, DVec3) {
    let mut minimum = (f64::INFINITY, DVec3::ZERO);
    let headings =
        (0..RADIAL_DIRECTIONS).map(|i| DVec2::from_angle(TAU * f64::from(i) / f64::from(RADIAL_DIRECTIONS)));
    let directions: Vec<_> = std::iter::once(DVec2::ZERO)
        .chain(headings.flat_map(|heading| RINGS.map(|radius| radius * heading)))
        .collect();
    let towers = linear_delta::ANGLES.map(|angle| DVec2::from_angle(angle.to_radians()));
    for index in 0..=WORKSPACE_HEIGHT_STEPS {
        let z = geometry.z_home * f64::from(index) / f64::from(WORKSPACE_HEIGHT_STEPS);
        let radius = geometry.working_radius(z, bottom);
        for direction in &directions {
            let xy = radius * direction;
            for tower in towers {
                let separation = geometry.radius * tower - xy;
                let rise_squared = geometry.arm.powi(2) - separation.length_squared();
                if rise_squared < -1e-8 {
                    continue;
                }
                let arm = separation.extend(rise_squared.max(0.0).sqrt());
                for sign in [-1.0, 1.0] {
                    let pivot = (centre * tower + sign * spacing * 0.5 * tower.perp()).extend(0.0);
                    let value = clearance(pivot, pivot + arm);
                    if value < minimum.0 {
                        minimum = (value, xy.extend(z));
                    }
                }
            }
        }
    }
    minimum
}

fn segment_distance_squared(body: &VisualDefinition, a: DVec3, b: DVec3) -> f64 {
    let origin = DVec3::from_array(body.offset.translation);
    let rotation = DVec2::from_angle(-body.offset.rotation_euler_deg[2].to_radians());
    let distance = |t| {
        let p = a.lerp(b, t) - origin;
        let xy = rotation.rotate(p.truncate());
        let radial = xy.length();
        match body.shape {
            Shape::Box { size } => {
                (xy.extend(p.z).abs() - 0.5 * DVec3::from_array(size)).max(DVec3::ZERO).length_squared()
            }
            Shape::Cylinder { radius, height } => {
                (radial - radius).max(0.0).powi(2) + (p.z.abs() - height * 0.5).max(0.0).powi(2)
            }
            Shape::Sphere { radius } => (p.length() - radius).max(0.0).powi(2),
            Shape::Capsule { radius, height } => {
                let axis = DVec3::Z * p.z.clamp(-height * 0.5, height * 0.5);
                ((p - axis).length() - radius).max(0.0).powi(2)
            }
            _ => f64::INFINITY,
        }
    };
    // Distance squared to a convex solid is convex along a line.
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..28 {
        let left = (2.0 * lo + hi) / 3.0;
        let right = (lo + 2.0 * hi) / 3.0;
        if distance(left) <= distance(right) {
            hi = right;
        } else {
            lo = left;
        }
    }
    distance(f64::midpoint(lo, hi)).min(distance(0.0)).min(distance(1.0))
}
