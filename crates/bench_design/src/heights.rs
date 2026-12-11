//! Solves schematic tool elevations using catalogue bounds and difference constraints.
use crate::generate::{blocking, resolve_tools, DesignFinding, ResolvedTool};
use crate::{Catalogue, CatalogueHeight, CataloguePlane, DesignRequest};
use bench_config::definition::design::{HeadDesign, ToolHeight, ToolMounting};
use bench_config::definition::Shape;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use ts_rs::TS;

const CLEARANCE_MM: f64 = 2.0;
const EPSILON: f64 = 1e-8;

/// Increments and preserved pinning for a specific head.
#[derive(Debug, Clone, Deserialize, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct DesignHeightRequest {
    /// Current editor answers.
    pub request: DesignRequest,
    /// Head whose tool offsets should be solved.
    pub head_id: String,
    /// Tools whose current offset the solver must preserve.
    #[serde(default)]
    pub pinned: Vec<String>,
}

/// The elevation bands used by a working tool or sensor.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct DesignHeightPlane {
    /// Tool instance on this head.
    pub tool_instance_id: String,
    /// Catalogue plane type.
    pub kind: &'static str,
    /// Lower and upper Z relative to the plate datum, including the proposed offset.
    pub range_mm: [f64; 2],
}

/// A feasible offset proposal or the names in a conflicting cycle.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct DesignHeightProposal {
    /// Head being arranged.
    pub head_id: String,
    /// True if all measured constraints can be met.
    pub feasible: bool,
    /// Proposed offsets. Empty on infeasible requests.
    pub heights: Vec<ToolHeight>,
    /// Current or proposed plane positions.
    pub planes: Vec<DesignHeightPlane>,
    /// Constraint labels involved in an infeasible cycle.
    pub conflicts: Vec<String>,
    /// Diagnostics, including unsupported incomplete catalogue parts.
    pub findings: Vec<DesignFinding>,
}

struct Tool<'a> {
    id: &'a str,
    current: ToolHeight,
    bounds: [f64; 2],
    lowest_body_mm: f64,
    retract_mm: f64,
    planes: Vec<DesignHeightPlane>,
}

#[derive(Clone)]
struct Constraint {
    from: usize,
    to: usize,
    min_delta: f64,
    label: String,
}

/// A candidate solution without writing the answer copy.
///
/// An unknown head returns no result. Incompatible height constraints yield an infeasible solution
/// with a conflicting path; the input reference frame and tool count do not affect other heads.
#[must_use]
pub fn propose_heights(args: &DesignHeightRequest, catalogue: &Catalogue) -> Option<DesignHeightProposal> {
    let head = args.request.design.heads.iter().find(|head| head.head_id == args.head_id)?;
    let mut findings = Vec::new();
    let resolved = resolve_tools(&args.request.design, catalogue, &mut findings);
    let pinned: BTreeSet<&str> = args.pinned.iter().map(String::as_str).collect();
    let mut tools = Vec::new();
    for tool in &resolved {
        if matches!(&tool.choice.mounting, ToolMounting::Head { head_id } if head_id == &head.head_id) {
            match tool_for_head(head, tool, pinned.contains(tool.choice.tool_instance_id.as_str())) {
                Ok(tool) => tools.push(tool),
                Err(message) => findings.push(blocking(
                    "WIZ_HEIGHT_INPUT",
                    "heights",
                    &tool.choice.tool_instance_id,
                    message,
                )),
            }
        }
    }
    for id in pinned {
        if !tools.iter().any(|tool| tool.id == id) {
            findings.push(blocking(
                "WIZ_HEIGHT_PIN_UNKNOWN",
                "heights",
                id,
                format!("No solved tool on this head has id {id}."),
            ));
        }
    }
    let mut proposal = DesignHeightProposal {
        head_id: args.head_id.clone(),
        feasible: false,
        heights: Vec::new(),
        planes: Vec::new(),
        conflicts: Vec::new(),
        findings,
    };
    if !proposal.findings.is_empty() {
        return Some(proposal);
    }
    let mut constraints = build_constraints(&tools);
    let solved = nearest_feasible(&tools, &mut constraints);
    let positions = match solved {
        Ok(offsets) => {
            proposal.feasible = true;
            proposal.heights = tools
                .iter()
                .zip(&offsets)
                .map(|(tool, offset_mm)| ToolHeight { offset_mm: *offset_mm, ..tool.current.clone() })
                .collect();
            offsets
        }
        Err(conflicts) => {
            proposal.conflicts = conflicts;
            proposal.findings.push(blocking(
                "WIZ_HEIGHT_INFEASIBLE",
                "heights",
                &head.head_id,
                "The tool heights cannot satisfy the listed limits at the same time.",
            ));
            tools.iter().map(|tool| tool.current.offset_mm).collect()
        }
    };
    for (tool, offset) in tools.iter().zip(positions) {
        proposal.planes.extend(tool.planes.iter().cloned().map(|mut plane| {
            plane.range_mm = plane.range_mm.map(|z| z + offset);
            plane
        }));
    }
    Some(proposal)
}

fn tool_for_head<'a>(
    head: &HeadDesign,
    tool: &'a ResolvedTool<'_>,
    pinned: bool,
) -> Result<Tool<'a>, String> {
    let id = tool.choice.tool_instance_id.as_str();
    let current = head
        .heights
        .iter()
        .find(|height| height.tool_instance_id == id)
        .cloned()
        .unwrap_or(ToolHeight { tool_instance_id: id.into(), offset_mm: 0.0, forced: false, lifter: None });
    let properties = tool.entry.head.as_ref().ok_or("The catalogue part does not describe head mounting.")?;
    let [min, max] = properties.adjustment_mm.unwrap_or([0.0, 0.0]);
    let bounds = if current.forced && properties.height == CatalogueHeight::Fixed {
        [current.offset_mm, current.offset_mm]
    } else {
        [min, max]
    };
    let retract_mm = if let Some(lifter) = &current.lifter {
        properties
            .retract_travel_mm
            .as_ref()
            .and_then(|quantity| quantity.evaluate(&tool.part.values))
            .ok_or_else(|| format!("No retraction travel is specified for {lifter} with this tool."))?
    } else {
        0.0
    };
    let mut planes = Vec::new();
    for plane in &properties.planes {
        let (kind, offset, range) = match plane {
            CataloguePlane::Contact { offset_mm } => ("contact", offset_mm, 0.0),
            CataloguePlane::Focus { offset_mm } => ("focus", offset_mm, 0.0),
            CataloguePlane::Sense { offset_mm, range_mm } => (
                "sense",
                offset_mm,
                range_mm.evaluate(&tool.part.values).ok_or("The sensing range could not be calculated.")?,
            ),
            CataloguePlane::Stroke { offset_mm, travel_mm } => (
                "stroke",
                offset_mm,
                travel_mm.evaluate(&tool.part.values).ok_or("The stroke could not be calculated.")?,
            ),
        };
        let centre =
            offset.evaluate(&tool.part.values).ok_or("The working plane could not be calculated.")?;
        let range_mm = if kind == "sense" {
            [centre - range / 2.0, centre + range / 2.0]
        } else {
            [centre, centre + range]
        };
        planes.push(DesignHeightPlane { tool_instance_id: id.into(), kind, range_mm });
    }
    let physical_bottom = tool
        .part
        .visuals
        .iter()
        .map(|visual| {
            let half = match visual.shape {
                Shape::Box { size } => size[2] / 2.0,
                Shape::Cylinder { height, .. } => height / 2.0,
                Shape::Sphere { radius } => radius,
                _ => 0.0,
            };
            visual.offset.translation[2] - half
        })
        .fold(0.0, f64::min);
    let lowest_body_mm = planes
        .iter()
        .filter(|plane| plane.kind == "contact")
        .map(|plane| plane.range_mm[0])
        .fold(physical_bottom, f64::min);
    if pinned && (current.offset_mm < bounds[0] || current.offset_mm > bounds[1]) {
        return Err(format!("Pinned offset {} mm is outside the available slide range.", current.offset_mm));
    }
    let bounds = if pinned { [current.offset_mm, current.offset_mm] } else { bounds };
    Ok(Tool { id, current, bounds, lowest_body_mm, retract_mm, planes })
}

fn build_constraints(tools: &[Tool<'_>]) -> Vec<Constraint> {
    let mut edges = Vec::new();
    for (index, tool) in tools.iter().enumerate() {
        let vertex = index + 1;
        add_bounds(&mut edges, vertex, tool.bounds, tool.id);
        let work = tool.planes.iter().find(|plane| matches!(plane.kind, "contact" | "focus" | "stroke"));
        let Some(work) = work else { continue };
        let work_z = work.range_mm[0];
        for (index, idle) in tools.iter().enumerate() {
            if index + 1 == vertex {
                continue;
            }
            let target = index + 1;
            let clearance = work_z + CLEARANCE_MM - idle.lowest_body_mm - idle.retract_mm;
            edges.push(Constraint {
                from: vertex,
                to: target,
                min_delta: clearance,
                label: format!("{} above {} working surface", idle.id, tool.id),
            });
            if let Some(sensor) = idle.planes.iter().find(|plane| plane.kind == "sense") {
                edges.push(Constraint {
                    from: vertex,
                    to: target,
                    min_delta: work_z - sensor.range_mm[1],
                    label: format!("{} upper sensing range for {}", idle.id, tool.id),
                });
                edges.push(Constraint {
                    from: target,
                    to: vertex,
                    min_delta: sensor.range_mm[0] - work_z,
                    label: format!("{} lower sensing range for {}", idle.id, tool.id),
                });
            }
        }
    }
    edges
}

fn add_bounds(edges: &mut Vec<Constraint>, vertex: usize, [lower, upper]: [f64; 2], id: &str) {
    edges.push(Constraint {
        from: 0,
        to: vertex,
        min_delta: lower,
        label: format!("{id} minimum offset {lower} mm"),
    });
    edges.push(Constraint {
        from: vertex,
        to: 0,
        min_delta: -upper,
        label: format!("{id} maximum offset {upper} mm"),
    });
}

fn nearest_feasible(tools: &[Tool<'_>], edges: &mut Vec<Constraint>) -> Result<Vec<f64>, Vec<String>> {
    let count = tools.len() + 1;
    let mut result = Vec::new();
    for (index, tool) in tools.iter().enumerate() {
        let vertex = index + 1;
        let lower = longest(count, edges, false)?[vertex];
        let upper = (-longest(count, edges, true)?[vertex]).max(lower);
        let offset = tool.current.offset_mm.clamp(lower, upper);
        add_bounds(edges, vertex, [offset, offset], tool.id);
        result.push(offset);
    }
    Ok(result)
}

fn longest(count: usize, edges: &[Constraint], reversed: bool) -> Result<Vec<f64>, Vec<String>> {
    let mut distance = vec![f64::NEG_INFINITY; count];
    distance[0] = 0.0;
    let mut predecessor = vec![None; count];
    let mut last = None;
    for _ in 0..count {
        last = None;
        for (index, edge) in edges.iter().enumerate() {
            let (from, to) = if reversed { (edge.to, edge.from) } else { (edge.from, edge.to) };
            let candidate = distance[from] + edge.min_delta;
            if candidate > distance[to] + EPSILON {
                distance[to] = candidate;
                predecessor[to] = Some((from, index));
                last = Some(to);
            }
        }
        if last.is_none() {
            return Ok(distance);
        }
    }
    let mut vertex = last.unwrap_or(0);
    for _ in 0..count {
        let Some((before, _)) = predecessor[vertex] else { return Err(Vec::new()) };
        vertex = before;
    }
    let start = vertex;
    let mut labels = Vec::new();
    while let Some((before, edge)) = predecessor[vertex] {
        labels.push(edges[edge].label.clone());
        vertex = before;
        if vertex == start {
            break;
        }
    }
    labels.sort();
    labels.dedup();
    Err(labels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{router_preset, Catalogue};

    #[test]
    fn slide_proposal_preserves_a_feasible_offset_and_clamps_an_unpinned_one() {
        let catalogue = Catalogue::built_in().unwrap();
        let mut args = DesignHeightRequest {
            request: router_preset(&catalogue),
            head_id: "main".into(),
            pinned: vec![],
        };
        for (requested, expected) in [(12.0, 12.0), (40.0, 30.0)] {
            args.request.design.heads[0].heights = vec![ToolHeight {
                tool_instance_id: "spindle".into(),
                offset_mm: requested,
                forced: false,
                lifter: None,
            }];
            let candidate = propose_heights(&args, &catalogue).unwrap();
            assert!(candidate.feasible, "{:?}", candidate.findings);
            assert!((candidate.heights[0].offset_mm - expected).abs() < EPSILON);
            assert!(candidate.planes[0].range_mm.iter().all(|z| (z - (expected - 18.0)).abs() < EPSILON));
        }
        args.pinned.push("spindle".into());
        let candidate = propose_heights(&args, &catalogue).unwrap();
        assert!(!candidate.feasible);
        assert!(candidate.findings.iter().any(|finding| finding.finding.code == "WIZ_HEIGHT_INPUT"));
    }

    #[test]
    fn two_contact_tools_that_must_clear_each_other_name_the_unsatisfiable_cycle() {
        let catalogue = Catalogue::built_in().unwrap();
        let request = router_preset(&catalogue);
        let mut args = DesignHeightRequest { request, head_id: "main".into(), pinned: vec![] };
        let mut second = args.request.design.tools[0].clone();
        second.tool_instance_id = "second_spindle".into();
        args.request.design.tools.push(second);
        let candidate = propose_heights(&args, &catalogue).unwrap();
        assert!(!candidate.feasible);
        assert!(candidate.heights.is_empty());
        assert_eq!(
            candidate.conflicts,
            ["second_spindle above spindle working surface", "spindle above second_spindle working surface",]
        );
    }

    #[test]
    fn projections_agree_with_the_feasible_interval() {
        let edge = |from, to, min_delta| Constraint { from, to, min_delta, label: String::new() };
        let edges =
            vec![edge(0, 1, -3.0), edge(1, 0, -2.0), edge(0, 2, 0.0), edge(2, 0, -4.0), edge(1, 2, 3.0)];
        let lower = longest(3, &edges, false).unwrap();
        let upper = longest(3, &edges, true).unwrap().into_iter().map(|value| -value).collect::<Vec<_>>();
        let mut feasible = Vec::new();
        for a in -3..=2 {
            for b in 0..=4 {
                if b - a >= 3 {
                    feasible.push([f64::from(a), f64::from(b)]);
                }
            }
        }
        for (axis, vertex) in [1, 2].into_iter().enumerate() {
            let min = feasible.iter().map(|sample| sample[axis]).fold(f64::INFINITY, f64::min);
            let max = feasible.iter().map(|sample| sample[axis]).fold(f64::NEG_INFINITY, f64::max);
            assert!((lower[vertex] - min).abs() < EPSILON);
            assert!((upper[vertex] - max).abs() < EPSILON);
        }
    }
}
