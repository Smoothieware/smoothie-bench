//! Built-in answers for the first guided router.
use crate::{Catalogue, DesignRequest};
use bench_config::definition::design::{
    ArchitectureChoice, DesignParamValue, DesignPriority, ElectronicsChoice, FrameClass, HeadDesign,
    AccessoryPlacement, MachineDesign, PlateDesign, PlateShape, PlateSide, ToolPlacement, PurposeAnswers, ToolChoice, ToolMounting, WizardProgress,
    DESIGN_VERSION,
};
use bench_config::definition::{ProcessKind, Transform};
use std::collections::BTreeMap;

/// Starter answers for a single-spindle router. All dimensions remain editable.
#[must_use]
pub fn router_preset(catalogue: &Catalogue) -> DesignRequest {
    DesignRequest {
        name: "Guided router".into(),
        design: MachineDesign {
            starting_tool: None,
            first_workpiece: None,
            design_version: DESIGN_VERSION,
            catalogue_version: catalogue.view().version.clone(),
            purpose: PurposeAnswers {
                processes: vec![ProcessKind::Milling],
                materials: Vec::new(),
                part_size_mm: [200.0, 150.0, 40.0],
                part_mass_kg: 0.0,
                tolerance_mm: 0.1,
                priority: DesignPriority::Balanced,
                footprint_limit_mm: None,
                mains_power_w: None,
                enclosed: None,
            },
            tools: vec![ToolChoice {
                tool_instance_id: "spindle".into(),
                catalogue_id: "spindle_water_cooled".into(),
                params: BTreeMap::new(),
                mounting: ToolMounting::Head { head_id: "main".into() },
            }],
            heads: vec![HeadDesign {
                head_id: "main".into(),
                plate: PlateDesign {
                    shape: PlateShape::Rectangle { width: 140.0, depth: 100.0 },
                    thickness_mm: 8.0,
                    material: "aluminium".into(),
                    auto_trim: false,
                },
                placements: Vec::new(),
                heights: Vec::new(),
                delta_linkage: None,
            }],
            architecture: Some(ArchitectureChoice {
                catalogue_id: "router_gantry_single_y".into(),
                params: BTreeMap::new(),
            }),
            frame_class: Some(FrameClass::Medium),
            axes: Vec::new(),
            accessories: Vec::new(),
            electronics: ElectronicsChoice::default(),
            acknowledgements: Vec::new(),
            generated_fields: BTreeMap::new(),
            progress: WizardProgress { current_step: "purpose".into(), completed_steps: Vec::new() },
        },
    }
}

/// One of the shipped example designs.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "../../../shared-types/generated/")]
pub struct DesignPreset {
    /// Stable name of the example.
    pub id: String,
    /// What the example is.
    pub name: String,
    /// Its answers; all remain editable.
    pub request: DesignRequest,
}

/// The example designs the generator can build today (plan 16 section 16.8 lists more).
#[must_use]
pub fn golden_designs(catalogue: &Catalogue) -> Vec<DesignPreset> {
    const ROUTER: &str = "router_gantry_single_y";
    const DELTA: &str = "linear_delta_tool_moving";
    [
        ("router", "Gantry router", ROUTER, "spindle_water_cooled"),
        ("pcb_mill", "PCB mill", "fixed_gantry_moving_table", "spindle_high_speed_pcb"),
        ("c_frame_mill", "C-frame mill", "c_frame_column_mill", "spindle_bldc"),
        ("delta_printer", "Delta printer", DELTA, "fdm_direct_drive"),
        ("delta_light_spindle", "Delta with a light spindle", DELTA, "spindle_dc_small"),
        ("diode_laser", "Diode laser gantry", ROUTER, "laser_diode"),
        ("co2_laser", "CO2 laser", ROUTER, "laser_co2_flying_head"),
        ("pen_plotter", "Pen plotter", ROUTER, "pen_servo_lift"),
    ]
    .into_iter()
    .map(|(id, name, architecture, tool)| {
        let mut request = router_preset(catalogue);
        request.name = name.into();
        let design = &mut request.design;
        design.tools[0].catalogue_id = tool.into();
        design.purpose.processes = vec![match id {
            "delta_printer" => ProcessKind::Extrusion,
            "diode_laser" | "co2_laser" => ProcessKind::Laser,
            "pen_plotter" => ProcessKind::Plotting,
            _ => ProcessKind::Milling,
        }];
        let mut params = BTreeMap::new();
        if architecture == DELTA {
            design.purpose.part_size_mm = [20.0, 100.0, 50.0];
            params.insert("tower_radius_mm".into(), DesignParamValue::Number(100.0));
            params.insert("arm_length_mm".into(), DesignParamValue::Number(250.0));
        }
        design.architecture = Some(ArchitectureChoice { catalogue_id: architecture.into(), params });
        DesignPreset { id: id.into(), name: name.into(), request }
    })
    .chain(multi_tool_designs(catalogue))
    .collect()
}

/// Adds a tool to a preset and places the head's tools in a row on a plate of the given width.
fn with_tools(request: &mut DesignRequest, extra: &[(&str, &str)], plate_width: f64) {
    let design = &mut request.design;
    for (id, catalogue_id) in extra {
        let mut tool = design.tools[0].clone();
        tool.tool_instance_id = (*id).into();
        tool.catalogue_id = (*catalogue_id).into();
        design.tools.push(tool);
    }
    design.heads[0].plate.shape = PlateShape::Rectangle { width: plate_width, depth: 100.0 };
    let count = design.tools.len() as f64;
    let pitch = plate_width / (count + 0.5);
    design.heads[0].placements = design
        .tools
        .iter()
        .enumerate()
        .map(|(index, tool)| ToolPlacement {
            tool_instance_id: tool.tool_instance_id.clone(),
            position_mm: [(index as f64 - (count - 1.0) / 2.0) * pitch, 50.0],
            rotation_deg: 0.0,
            side: PlateSide::Front,
        })
        .collect();
}

fn architecture(id: &str) -> ArchitectureChoice {
    ArchitectureChoice { catalogue_id: id.into(), params: BTreeMap::new() }
}

/// Adds a tool changer accessory with the given number of stations.
fn with_changer(request: &mut DesignRequest, catalogue_id: &str, instance_id: &str, slots: f64) {
    request.design.accessories.push(AccessoryPlacement {
        instance_id: instance_id.into(),
        catalogue_id: catalogue_id.into(),
        parent_link: "frame".into(),
        transform: Transform::default(),
        params: BTreeMap::from([("slots".to_owned(), DesignParamValue::Number(slots))]),
    });
}

/// Examples whose heads carry several tools.
fn multi_tool_designs(catalogue: &Catalogue) -> Vec<DesignPreset> {
    let mut hybrid = router_preset(catalogue);
    hybrid.name = "Hybrid mill, extruder and height sensor".into();
    hybrid.design.purpose.processes = vec![ProcessKind::Milling, ProcessKind::Extrusion];
    with_tools(&mut hybrid, &[("extruder", "fdm_direct_drive"), ("height_sensor", "sensor_laser_height")], 330.0);
    let mut slinger = router_preset(catalogue);
    slinger.name = "Desktop bed slinger printer".into();
    slinger.design.tools[0].catalogue_id = "fdm_direct_drive".into();
    slinger.design.purpose.processes = vec![ProcessKind::Extrusion];
    slinger.design.frame_class = Some(FrameClass::Light);
    slinger.design.architecture = Some(architecture("bed_slinger"));
    let mut knife = router_preset(catalogue);
    knife.name = "Drag knife cutter".into();
    knife.design.tools[0].catalogue_id = "drag_knife".into();
    knife.design.purpose.processes = vec![ProcessKind::Plotting];
    let mut corexy = router_preset(catalogue);
    corexy.name = "CoreXY printer with two extruders".into();
    corexy.design.tools[0].catalogue_id = "fdm_direct_drive".into();
    corexy.design.purpose.processes = vec![ProcessKind::Extrusion];
    corexy.design.frame_class = Some(FrameClass::Light);
    corexy.design.architecture = Some(architecture("corexy"));
    with_tools(&mut corexy, &[("extruder_2", "fdm_direct_drive")], 160.0);
    let mut scara = router_preset(catalogue);
    scara.name = "Morgan SCARA pen plotter".into();
    scara.design.tools[0].catalogue_id = "pen_servo_lift".into();
    scara.design.purpose.processes = vec![ProcessKind::Plotting];
    scara.design.frame_class = Some(FrameClass::Light);
    scara.design.architecture = Some(architecture("morgan_scara"));
    let mut trunnion = router_preset(catalogue);
    trunnion.name = "Five-axis trunnion mill".into();
    trunnion.design.architecture = Some(architecture("five_axis_trunnion"));
    let mut atc = router_preset(catalogue);
    atc.name = "Router with a tool rack".into();
    atc.design.tools[0].catalogue_id = "spindle_atc".into();
    with_changer(&mut atc, super::changer::RACK, "tool_rack", 6.0);
    let mut carousel = router_preset(catalogue);
    carousel.name = "Column mill with a tool carousel".into();
    carousel.design.tools[0].catalogue_id = "spindle_atc".into();
    carousel.design.architecture = Some(architecture("c_frame_column_mill"));
    with_changer(&mut carousel, super::changer::CAROUSEL, "tool_carousel", 8.0);
    [("atc_rack_router", atc), ("carousel_column_mill", carousel), ("morgan_scara_plotter", scara), ("five_axis_trunnion_mill", trunnion), ("corexy_two_extruders", corexy), ("hybrid_mill_extruder", hybrid), ("bed_slinger_printer", slinger), ("drag_knife_cutter", knife)]
        .into_iter()
        .map(|(id, request)| DesignPreset { id: id.into(), name: request.name.clone(), request })
        .collect()
}
