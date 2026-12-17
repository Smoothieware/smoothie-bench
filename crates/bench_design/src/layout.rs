//! Schematic head outlines and footprints, using the catalogue's evaluated solids.
use crate::generate::{resolve_tools, DesignFinding, ResolvedTool};
use crate::{Catalogue, DesignRequest};
use bench_config::definition::design::{HeadDesign, MachineDesign, PlateShape, ToolMounting, ToolPlacement};
use bench_config::definition::{Shape, Transform, VisualDefinition};
use serde::Serialize;
use ts_rs::TS;

// Drafting allowance on the schematic plate. The actual hinges and fasteners need dimensions.
const DELTA_HINGE_BAND_MM: f64 = 8.0;

/// A tool's projected support areas in the head datum.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct DesignFootprint {
    /// Tool instance on this head.
    pub tool_instance_id: String,
    /// Per-component convex footprints, in order around each perimeter.
    pub polygons_mm: Vec<Vec<[f64; 2]>>,
}

/// The currently supported plate outline, dimensioned in millimetres.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct DesignPlateOutline {
    /// Head instance.
    pub head_id: String,
    /// Named plate datum. Origin is the centre of the machine-side edge for rectangles.
    pub perimeter_mm: Vec<[f64; 2]>,
    /// Boundary of the usable interior when the outer band is reserved for delta hinges.
    pub hinge_window_mm: Option<Vec<[f64; 2]>>,
    /// Projected tool geometries.
    pub footprints: Vec<DesignFootprint>,
    /// Whether the output actually applied the trim request.
    pub trimmed: bool,
}

/// A candidate arrangement. The caller must explicitly apply these proposed placements.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct DesignLayoutProposal {
    /// Head being arranged.
    pub head_id: String,
    /// Proposed placements ordered by tool id.
    pub placements: Vec<ToolPlacement>,
    /// Findings against the proposal.
    pub findings: Vec<DesignFinding>,
}

/// Suggest a deterministic row of tools at the rectangular edge or through the delta centroid.
#[must_use]
pub fn propose_layout(
    request: &DesignRequest,
    head_id: &str,
    catalogue: &Catalogue,
) -> Option<DesignLayoutProposal> {
    let source = request.design.heads.iter().find(|head| head.head_id == head_id)?;
    let delta_centre = match source.plate.shape {
        PlateShape::Rectangle { .. } => None,
        PlateShape::DeltaTriangle { side } => Some(delta_inradius(side)),
        _ => return None,
    };
    let mut findings = Vec::new();
    let tools = resolve_tools(&request.design, catalogue, &mut findings);
    let attached: Vec<_> = head_tools(source, &tools).collect();
    let widths: Vec<_> = attached.iter().map(|tool| dimensions(tool)).collect();
    let total_width = widths.iter().map(|[width, _]| *width + 2.0).sum::<f64>() - 2.0;
    let mut next = -total_width / 2.0;
    let mut placements = Vec::new();
    for (tool, [width, depth]) in attached.into_iter().zip(widths) {
        placements.push(ToolPlacement {
            tool_instance_id: tool.choice.tool_instance_id.clone(),
            position_mm: [next + width / 2.0, delta_centre.unwrap_or(depth / 2.0 + 2.0)],
            rotation_deg: 0.0,
            side: bench_config::definition::design::PlateSide::Front,
        });
        next += width + 2.0;
    }
    let mut proposed = request.design.clone();
    if let Some(head) = proposed.heads.iter_mut().find(|head| head.head_id == head_id) {
        head.placements.clone_from(&placements);
    }
    evaluate(&proposed, &tools, &mut findings);
    Some(DesignLayoutProposal { head_id: head_id.to_owned(), placements, findings })
}

pub(crate) fn evaluate(
    design: &MachineDesign,
    tools: &[ResolvedTool<'_>],
    findings: &mut Vec<DesignFinding>,
) -> Vec<DesignPlateOutline> {
    design
        .heads
        .iter()
        .map(|head| {
            let perimeter_mm = perimeter(&head.plate.shape);
            let mut footprints = Vec::new();
            for tool in head_tools(head, tools) {
                let mount = tool_transform(head, tool);
                let polygons_mm =
                    support_solids(tool).into_iter().map(|visual| project(visual, mount)).collect();
                footprints.push(DesignFootprint {
                    tool_instance_id: tool.choice.tool_instance_id.clone(),
                    polygons_mm,
                });
            }
            let trim = head.plate.auto_trim
                && matches!(head.plate.shape, PlateShape::Rectangle { .. })
                && !footprints.is_empty();
            let (perimeter_mm, trimmed) = match head.plate.shape {
                PlateShape::Rectangle { width, depth } if trim => {
                    let supports: Vec<&[Vec<[f64; 2]>]> =
                        footprints.iter().map(|row| row.polygons_mm.as_slice()).collect();
                    (crate::layout_trim::rectangle(width, depth, &supports), true)
                }
                _ => (perimeter_mm, false),
            };
            let outline = DesignPlateOutline {
                head_id: head.head_id.clone(),
                perimeter_mm,
                hinge_window_mm: hinge_window(&head.plate.shape),
                footprints,
                trimmed,
            };
            check_outline(design, head, &outline, findings);
            outline
        })
        .collect()
}

fn head_tools<'a, 'b>(
    head: &'a HeadDesign,
    tools: &'a [ResolvedTool<'b>],
) -> impl Iterator<Item = &'a ResolvedTool<'b>> + 'a {
    tools.iter().filter(
        |tool| matches!(&tool.choice.mounting, ToolMounting::Head { head_id } if head_id == &head.head_id),
    )
}

fn check_outline(
    design: &MachineDesign,
    head: &HeadDesign,
    outline: &DesignPlateOutline,
    findings: &mut Vec<DesignFinding>,
) {
    use crate::generate::warning;
    use serde_json::json;
    if head.plate.auto_trim && !outline.trimmed {
        findings.push(warning(
            design,
            ("WIZ_PLATE_TRIM_UNAVAILABLE", "layout"),
            &head.head_id,
            "The preview uses the full plate. Trimmed outlines are only computed for rectangular plates that carry at least one tool.".into(),
            &json!([head.plate.shape, head.plate.auto_trim]),
            vec![],
            None,
        ));
    }
    if outline.perimeter_mm.is_empty() {
        return;
    }
    for (index, footprint) in outline.footprints.iter().enumerate() {
        if footprint.polygons_mm.iter().flatten().any(|point| !inside(&outline.perimeter_mm, *point)) {
            findings.push(warning(design, ("WIZ_PLATE_OVERHANG", "layout"), &footprint.tool_instance_id,
                format!("The projected footprint of {} extends outside the plate.", footprint.tool_instance_id),
                &json!([outline.perimeter_mm, footprint.polygons_mm]), vec![
                    "Checks the projected supports against the plate perimeter. Clamp access and permitted body overhang need separate checks.".into(),
                ], None));
        } else if outline.hinge_window_mm.as_ref().is_some_and(|window| {
            footprint.polygons_mm.iter().flatten().any(|point| window.is_empty() || !contains(window, *point))
        }) {
            findings.push(warning(design, ("WIZ_DELTA_HINGE_CLEARANCE", "layout"), &footprint.tool_instance_id,
                format!("The projected footprint of {} enters the delta hinge band.", footprint.tool_instance_id),
                &json!([head.plate.shape, footprint.polygons_mm, DELTA_HINGE_BAND_MM]), vec![
                    format!("The drawing reserves {DELTA_HINGE_BAND_MM} mm at each edge. Check the actual hinge, fasteners and tooling envelope."),
                ], None));
        }
        for previous in &outline.footprints[..index] {
            if footprint.polygons_mm.iter().any(|a| previous.polygons_mm.iter().any(|b| overlap(a, b))) {
                let subject = format!("{}+{}", previous.tool_instance_id, footprint.tool_instance_id);
                findings.push(warning(design, ("WIZ_FOOTPRINT_OVERLAP", "layout"), &subject,
                    format!("The projected footprints of {} and {} overlap.", previous.tool_instance_id, footprint.tool_instance_id),
                    &json!([previous.polygons_mm, footprint.polygons_mm]), vec![
                        "The displayed polygon projections intersect. Heights and cable clearance require a separate check.".into(),
                    ], None));
            }
        }
    }
}

fn support_solids<'a>(tool: &'a ResolvedTool<'_>) -> Vec<&'a VisualDefinition> {
    tool.entry.head.as_ref().map_or_else(
        || tool.part.visuals.iter().collect(),
        |head| head.footprint.iter().filter_map(|index| tool.part.visuals.get(usize::from(*index))).collect(),
    )
}

pub(crate) fn delta_inradius(side: f64) -> f64 {
    side * 3.0_f64.sqrt() / 6.0
}

fn hinge_window(shape: &PlateShape) -> Option<Vec<[f64; 2]>> {
    let PlateShape::DeltaTriangle { side } = *shape else { return None };
    let radius = delta_inradius(side);
    if radius <= DELTA_HINGE_BAND_MM {
        return Some(Vec::new());
    }
    let factor = (radius - DELTA_HINGE_BAND_MM) / radius;
    Some(perimeter(shape).into_iter().map(|[x, y]| [x * factor, radius + (y - radius) * factor]).collect())
}

fn perimeter(shape: &PlateShape) -> Vec<[f64; 2]> {
    match *shape {
        PlateShape::Rectangle { width, depth } => {
            vec![[-width / 2.0, 0.0], [width / 2.0, 0.0], [width / 2.0, depth], [-width / 2.0, depth]]
        }
        PlateShape::DeltaTriangle { side } => {
            vec![[-side / 2.0, 0.0], [side / 2.0, 0.0], [0.0, side * 3.0_f64.sqrt() / 2.0]]
        }
        PlateShape::RoundEnd { radius } => circle(radius).into_iter().map(|[u, v]| [u, v + radius]).collect(),
        PlateShape::Coupler => Vec::new(),
    }
}

fn circle(radius: f64) -> Vec<[f64; 2]> {
    (0..32)
        .map(|segment| {
            let (sine, cosine) = (std::f64::consts::TAU * f64::from(segment) / 32.0).sin_cos();
            [radius * cosine, radius * sine]
        })
        .collect()
}

fn project(visual: &VisualDefinition, mount: Transform) -> Vec<[f64; 2]> {
    let visual = place_visual(visual, mount);
    let local = match &visual.shape {
        Shape::Box { size } => perimeter(&PlateShape::Rectangle { width: size[0], depth: size[1] })
            .into_iter()
            .map(|[u, v]| [u, v - size[1] / 2.0])
            .collect(),
        Shape::Cylinder { radius, .. } | Shape::Sphere { radius } => circle(*radius),
        _ => return Vec::new(),
    };
    let [x, y, _] = visual.offset.translation;
    let angle = visual.offset.rotation_euler_deg[2].to_radians();
    local
        .into_iter()
        .map(|point| {
            let [u, v] = rotate(point, angle);
            [x + u, y + v]
        })
        .collect()
}

/// Whether a point lies inside a simple polygon, which may be concave (the trimmed outline), edges included.
fn inside(polygon: &[[f64; 2]], [x, y]: [f64; 2]) -> bool {
    if contains(polygon, [x, y]) {
        return true;
    }
    let mut crossings = false;
    for ([ax, ay], [bx, by]) in edges(polygon) {
        let on_edge = (bx - ax) * (y - ay) - (by - ay) * (x - ax);
        let within = x >= ax.min(bx) - 1e-8 && x <= ax.max(bx) + 1e-8 && y >= ay.min(by) - 1e-8 && y <= ay.max(by) + 1e-8;
        if on_edge.abs() < 1e-8 && within {
            return true;
        }
        if (ay > y) != (by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax) {
            crossings = !crossings;
        }
    }
    crossings
}

fn contains(polygon: &[[f64; 2]], [x, y]: [f64; 2]) -> bool {
    edges(polygon).all(|([ax, ay], [bx, by])| (bx - ax) * (y - ay) - (by - ay) * (x - ax) >= -1e-8)
}

fn edges(polygon: &[[f64; 2]]) -> impl Iterator<Item = ([f64; 2], [f64; 2])> + '_ {
    polygon.iter().copied().zip(polygon.iter().copied().cycle().skip(1))
}

fn overlap(first: &[[f64; 2]], second: &[[f64; 2]]) -> bool {
    if first.len() < 3 || second.len() < 3 {
        return false;
    }
    edges(first).chain(edges(second)).all(|([ax, ay], [bx, by])| {
        let extent = |points: &[[f64; 2]]| {
            points.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |[min, max], [x, y]| {
                let projection = (ay - by) * x + (bx - ax) * y;
                [min.min(projection), max.max(projection)]
            })
        };
        let [lo, hi] = extent(first);
        let [other_lo, other_hi] = extent(second);
        lo < other_hi && other_lo < hi
    })
}

pub(crate) fn body_width(tool: &ResolvedTool<'_>) -> f64 {
    dimensions(tool)[0].max(1.0)
}

fn dimensions(tool: &ResolvedTool<'_>) -> [f64; 2] {
    support_solids(tool)
        .into_iter()
        .flat_map(|visual| project(visual, Transform::default()))
        .fold([0.0_f64, 0.0_f64], |[u, v], point| [u.max(2.0 * point[0].abs()), v.max(2.0 * point[1].abs())])
}

pub(crate) fn tool_transform(head: &HeadDesign, tool: &ResolvedTool<'_>) -> Transform {
    let placement = head.placements.iter().find(|item| item.tool_instance_id == tool.choice.tool_instance_id);
    let height = head
        .heights
        .iter()
        .find(|item| item.tool_instance_id == tool.choice.tool_instance_id)
        .map_or(0.0, |item| item.offset_mm);
    let [u, v] = placement.map_or_else(
        || {
            if let PlateShape::DeltaTriangle { side } = head.plate.shape {
                return [0.0, delta_inradius(side)];
            }
            let perimeter = perimeter(&head.plate.shape);
            let depth = perimeter.iter().map(|point| point[1]).fold(0.0, f64::max);
            [0.0, depth / 2.0]
        },
        |item| item.position_mm,
    );
    Transform {
        translation: [u, v, height],
        rotation_euler_deg: [0.0, 0.0, placement.map_or(0.0, |item| item.rotation_deg)],
    }
}

pub(crate) fn contact_offset(tool: &ResolvedTool<'_>) -> f64 {
    tool.entry
        .head
        .as_ref()
        .and_then(|head| {
            head.planes.iter().find_map(|plane| match plane {
                crate::CataloguePlane::Contact { offset_mm } => offset_mm.evaluate(&tool.part.values),
                _ => None,
            })
        })
        .unwrap_or(0.0)
}

pub(crate) fn place_visual(visual: &VisualDefinition, mount: Transform) -> VisualDefinition {
    let mut visual = visual.clone();
    let [x, y, z] = visual.offset.translation;
    let angle = mount.rotation_euler_deg[2].to_radians();
    let [x, y] = rotate([x, y], angle);
    visual.offset.translation =
        [x + mount.translation[0], y + mount.translation[1], z + mount.translation[2]];
    visual.offset.rotation_euler_deg[2] += mount.rotation_euler_deg[2];
    visual
}

fn rotate([x, y]: [f64; 2], angle: f64) -> [f64; 2] {
    let (sin, cos) = angle.sin_cos();
    [x * cos - y * sin, x * sin + y * cos]
}

pub(crate) fn bounding_visual(
    outline: Option<&DesignPlateOutline>,
    thickness: f64,
    color: [f32; 4],
) -> VisualDefinition {
    let Some(points) = outline.map(|outline| &outline.perimeter_mm).filter(|points| !points.is_empty())
    else {
        return crate::generate::box_visual([80.0, 40.0, thickness], [0.0, 20.0, -thickness / 2.0], color);
    };
    if let [left, right, apex] = points.as_slice() {
        let side = right[0] - left[0];
        return VisualDefinition {
            shape: Shape::TrianglePrism { side, height: thickness },
            offset: Transform { translation: [0.0, apex[1] / 3.0, -thickness / 2.0], ..Transform::default() },
            color,
            material_name: None,
        };
    }
    let [lo_x, lo_y, hi_x, hi_y] = points.iter().fold(
        [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
        |[lo_x, lo_y, hi_x, hi_y], [x, y]| [lo_x.min(*x), lo_y.min(*y), hi_x.max(*x), hi_y.max(*y)],
    );
    crate::generate::box_visual(
        [hi_x - lo_x, hi_y - lo_y, thickness],
        [f64::midpoint(lo_x, hi_x), f64::midpoint(lo_y, hi_y), -thickness / 2.0],
        color,
    )
}
