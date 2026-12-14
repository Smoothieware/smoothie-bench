//! Small builders of links, joints, shapes and capability rows shared by the generators.
use super::router::RouterCapability;
use super::{axes, DesignChart, ResolvedTool};
use crate::CatalogueFrameClass;
use bench_config::definition::{
    CollisionShape, JointDefinition, JointKind, JointValueSource, KinematicTreeDefinition, LinkDefinition,
    Shape, Transform, VisualDefinition,
};
use bench_types::{JointId, LinkId};

pub(super) fn transform(translation: [f64; 3]) -> Transform {
    Transform { translation, ..Transform::default() }
}

pub(crate) fn box_visual(size: [f64; 3], centre: [f64; 3], color: [f32; 4]) -> VisualDefinition {
    VisualDefinition { shape: Shape::Box { size }, offset: transform(centre), color, material_name: None }
}

pub(super) fn collision(visual: &VisualDefinition) -> CollisionShape {
    CollisionShape { shape: visual.shape.clone(), offset: visual.offset, conductive: true }
}

pub(super) fn link(id: &str, parent_joint: Option<JointId>, visual: Vec<VisualDefinition>) -> LinkDefinition {
    LinkDefinition {
        link_id: LinkId::new(id),
        parent_joint,
        origin: Transform::default(),
        visual,
        collision: Vec::new(),
        attachments: Vec::new(),
    }
}

pub(super) fn fixed_joint(tree: &mut KinematicTreeDefinition, parent: &str, child: &str) -> JointId {
    let id = JointId::new(format!("{child}_fixed"));
    tree.joints.push(JointDefinition {
        joint_id: id.clone(),
        parent_link: LinkId::new(parent),
        kind: JointKind::Fixed,
        axis_in_parent: [0.0, 0.0, 1.0],
        value_source: JointValueSource::Constant { value: 0.0 },
        limits: None,
        scale: 1.0,
        offset: 0.0,
    });
    id
}

pub(super) fn moving_joint(
    tree: &mut KinematicTreeDefinition,
    parent: &str,
    child: &str,
    axis: &axes::RouterAxis,
    direction: [f64; 3],
) -> JointId {
    let id = JointId::new(format!("joint_{}", axis.name));
    tree.joints.push(JointDefinition {
        joint_id: id.clone(),
        parent_link: LinkId::new(parent),
        kind: JointKind::Prismatic,
        axis_in_parent: direction,
        value_source: JointValueSource::Axis { axis: axis.axis.axis_id },
        limits: Some((axis.axis.min, axis.axis.max)),
        scale: 1.0,
        offset: 0.0,
    });
    debug_assert!(!child.is_empty());
    id
}

pub(super) fn capability(
    frame: &CatalogueFrameClass,
    axes: &[axes::RouterAxis; 3],
    tool: &ResolvedTool<'_>,
    has_beam: bool,
) -> RouterCapability {
    RouterCapability {
        travel_mm: axes.each_ref().map(|axis| axis.travel_mm),
        rail_lengths_mm: axes.each_ref().map(|axis| axis.rail_mm),
        resolution_mm: axes.each_ref().map(|axis| 1.0 / axis.steps_per_mm),
        configured_speed_mm_s: axes.each_ref().map(|axis| axis.axis.max_speed),
        configured_acceleration_mm_s2: axes.each_ref().map(|axis| axis.axis.max_acceleration),
        spindle_mass_kg: tool.part.mass_kg, spindle_power_w: tool.part.power_w,
        gantry_beam_mass_kg: has_beam.then(|| frame.moving_beam_mass_kg(axes[0].rail_mm)).flatten(),
        gantry_beam_stiffness_n_per_mm: has_beam.then(|| frame.stiffness_at_span(axes[0].rail_mm)).flatten(),
        physical_speed_mm_s: None, tool_tip_deflection_mm: None,
        notes: vec![
            "Resolution is one commanded pulse of motion. Backlash, flex and motor accuracy are excluded.".into(),
            if has_beam { "Beam estimates describe a simply supported section. They exclude joints, guides, tooling and the table.".into() }
            else { "Column stiffness requires its boundary conditions and support measurements.".into() },
            "Configured rates use the shipped router's initial profile and a conservative firmware pulse limit. A motor curve and mechanical ratings are needed for physical speed and acceleration.".into(),
        ],
    }
}

pub(super) fn beam_charts(frame: &CatalogueFrameClass, span: f64, tolerance: f64) -> Vec<DesignChart> {
    let series = (5..=15)
        .filter_map(|step| {
            let sample = span * f64::from(step) / 10.0;
            frame.stiffness_at_span(sample).map(|stiffness| [sample, stiffness[0].min(stiffness[1])])
        })
        .collect::<Vec<_>>();
    if series.is_empty() {
        return Vec::new();
    }
    let load_series = series.iter().map(|[span, stiffness]| [*span, stiffness * tolerance]).collect();
    vec![DesignChart {
        id: "gantry_beam_stiffness".into(),
        label: "Gantry beam lateral stiffness estimate".into(),
        x_unit: "mm".into(),
        y_unit: "N/mm".into(),
        operating_x: Some(span),
        point_labels: Vec::new(),
        series,
        source: format!("Catalogue {} section data, simply supported centre load (48EI/L³).", frame.material),
    }, DesignChart {
        id: "gantry_beam_tolerance_load".into(),
        label: "Beam load at target deflection".into(),
        x_unit: "mm".into(),
        y_unit: "N".into(),
        operating_x: Some(span),
        point_labels: Vec::new(),
        series: load_series,
        source: format!("Catalogue {} section data and target deflection {tolerance:.6} mm. Allowed centre load is stiffness multiplied by deflection.", frame.material),
    }]
}

/// The cutter a new spindle starts with: the chosen built-in one, else a common end mill, if its shank fits the collet.
pub(super) fn starting_cutter<'a>(
    library: &'a bench_config::tool_library::ToolLibrary,
    chosen: Option<&str>,
    collet: f64,
) -> Option<&'a bench_config::tool_library::ToolDefinition> {
    let fits = |id: &str| {
        let cutter = library.get(&bench_types::ToolId::new(id))?;
        cutter.shank_diameter_mm.filter(|diameter| *diameter <= collet).map(|_| cutter)
    };
    match chosen {
        Some(id) => fits(id),
        None => ["endmill_6mm_2f", "endmill_3mm_2f"].into_iter().find_map(fits),
    }
}
