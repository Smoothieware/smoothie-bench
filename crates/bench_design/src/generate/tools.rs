//! What each tool on the guided head is, how it is mounted and which firmware devices it becomes.
//!
//! The first device keeps the identifiers earlier saved machines were generated with (`hotend`,
//! actuator 3, tool 0). Every further extruder takes the next actuator and tool number.
use super::{advice, electronics, number, DesignFinding, ResolvedTool};
use crate::CatalogueMapping;
use bench_config::definition::design::HeadDesign;
use bench_config::definition::{
    ActuatorBinding, ActuatorRole, ActuatorUnit, Attachment, ExtruderDefinition, FallPolicy, HeaterDefinition,
    HeaterKind, LaserDefinition, LaserPowerSource, PeripheralDefinition, ProcessKind, ProcessSelection,
    PwmCurve, ServoDefinition, ServoPurpose, SpindleDefinition, SpindleSpeedSource, SpoolDefinition,
    ThermalModelParameters, ToolKind, ToolMount, Transform,
};
use bench_config::tool_library::ToolDefinition;
use bench_config::MachineDefinition;
use bench_types::{ActuatorId, LinkId, ToolId};

/// Catalogue tools drawn on the head whose behaviour the simulator does not model.
const VISUAL_ONLY: [&str; 2] = ["drag_knife", "sensor_laser_height"];
/// The board drives extruder `t` with actuator `3 + t`, and a Prime board has six actuators.
pub(super) const MAX_EXTRUDERS: usize = 3;
const TOOL_AXIS: [f64; 3] = [0.0, 0.0, -1.0];

/// What a head tool does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ToolRole {
    Spindle,
    Laser,
    Extruder,
    Pen,
    /// Drawn on the head and reported as unsimulated.
    VisualOnly,
}

impl ToolRole {
    /// The pins this role needs from the board.
    pub(super) fn wiring(self) -> electronics::DeviceWiring {
        match self {
            Self::Extruder => electronics::DeviceWiring::Extruder,
            Self::VisualOnly => electronics::DeviceWiring::None,
            Self::Spindle | Self::Laser | Self::Pen => electronics::DeviceWiring::Powered,
        }
    }
}

/// The role of a tool, or `None` when this generator cannot write it.
pub(super) fn role(tool: &ResolvedTool<'_>) -> Option<ToolRole> {
    match tool.entry.maps_to {
        CatalogueMapping::Spindle => Some(ToolRole::Spindle),
        CatalogueMapping::Laser => Some(ToolRole::Laser),
        CatalogueMapping::Extruder => Some(ToolRole::Extruder),
        _ if tool.entry.id == "pen_servo_lift" => Some(ToolRole::Pen),
        _ if VISUAL_ONLY.contains(&tool.entry.id.as_str()) => Some(ToolRole::VisualOnly),
        _ => None,
    }
}

/// Speed range and collet of a spindle.
#[derive(Debug, Clone, Copy)]
pub(super) struct SpindleLimits {
    pub min_rpm: f64,
    pub max_rpm: f64,
    pub collet_mm: f64,
}

/// One tool that becomes firmware devices.
pub(super) struct Device<'a, 'b> {
    pub tool: &'a ResolvedTool<'b>,
    pub role: ToolRole,
    /// Position among all device tools.
    pub index: usize,
    /// Position among the extruders, which sets its actuator and tool number.
    pub extruder: usize,
    pub limits: Option<SpindleLimits>,
}

/// The device tools and the optional touch probe of one head.
pub(super) struct ToolSet<'a, 'b> {
    pub devices: Vec<&'a ResolvedTool<'b>>,
    pub probe: Option<&'a ResolvedTool<'b>>,
    pub changers: Vec<super::changer::Changer<'a>>,
}

/// Reads a spindle's limits, reporting what is missing.
pub(super) fn spindle_limits(tool: &ResolvedTool<'_>, findings: &mut Vec<DesignFinding>) -> Option<SpindleLimits> {
    let id = &tool.choice.tool_instance_id;
    let mut missing = |message: &str| {
        findings.push(advice::blocking("WIZ_SPINDLE_PARAMETERS", "tools", id, message));
        None
    };
    let Some(min_rpm) = number(&tool.part.values, "min_rpm") else {
        return missing("The spindle has no minimum speed.");
    };
    let Some(max_rpm) = number(&tool.part.values, "max_rpm").filter(|max| *max >= min_rpm) else {
        return missing("Maximum spindle speed must be at least its minimum speed.");
    };
    let Some(collet_mm) = number(&tool.part.values, "collet_mm") else {
        return missing("The spindle has no collet capacity.");
    };
    Some(SpindleLimits { min_rpm, max_rpm, collet_mm })
}

fn accepts(role: ToolRole) -> Vec<ToolKind> {
    match role {
        ToolRole::Extruder => vec![ToolKind::Extruder],
        ToolRole::Pen => vec![ToolKind::Pen],
        ToolRole::Laser => vec![ToolKind::Laser],
        ToolRole::Spindle => vec![
            ToolKind::Endmill,
            ToolKind::BallEndmill,
            ToolKind::Drill,
            ToolKind::VBit,
            ToolKind::FaceMill,
        ],
        ToolRole::VisualOnly => Vec::new(),
    }
}

/// Draws one tool on the head link and declares its mount.
pub(super) fn attach(
    definition: &mut MachineDefinition,
    head: &HeadDesign,
    device: &Device<'_, '_>,
    cutter: Option<&ToolDefinition>,
) {
    let tool = device.tool;
    let mounting = crate::layout::tool_transform(head, tool);
    let mount_z = crate::layout::contact_offset(tool) + mounting.translation[2];
    let id = &tool.choice.tool_instance_id;
    let Some(link) = definition.tree.links.iter_mut().find(|link| link.link_id.as_str() == "head") else {
        return;
    };
    link.visual.extend(tool.part.visuals.iter().map(|visual| crate::layout::place_visual(visual, mounting)));
    if device.role == ToolRole::VisualOnly {
        return;
    }
    link.attachments.push(Attachment::ToolMount {
        mount_id: id.clone(),
        offset: Transform { translation: [mounting.translation[0], mounting.translation[1], mount_z], ..mounting },
        tool_axis: TOOL_AXIS,
    });
    definition.tools.push(ToolMount {
        mount_id: id.clone(),
        attached_to: LinkId::new("head"),
        accepts: accepts(device.role),
        // A pen head has no powered device of its own (the lift servo is separate), so it comes with a pen.
        default_tool: cutter
            .map(|tool| tool.id.clone())
            .or_else(|| (device.role == ToolRole::Pen).then(|| ToolId::new("pen_black_05"))),
        tool_axis: TOOL_AXIS,
        selected_when: None,
    });
}

fn process(definition: &mut MachineDefinition, process: ProcessKind, mount: &str) {
    definition.processes.push(ProcessSelection { process, tool_mount: Some(mount.to_owned()) });
}

/// Writes the firmware devices and process of one tool. Returns whether its pins were mapped.
pub(super) fn emit(
    definition: &mut MachineDefinition,
    device: &Device<'_, '_>,
    wiring: &electronics::DesignWiring,
) -> bool {
    let tool = device.tool;
    let id = &tool.choice.tool_instance_id;
    let pin = |signal: &str| wiring.pin_assignments.get(&electronics::spindle_key(tool.choice, signal));
    let head = Some(LinkId::new("head"));
    match device.role {
        ToolRole::VisualOnly => true,
        ToolRole::Spindle => {
            let (Some(speed), Some(limits)) = (pin("speed"), device.limits) else { return false };
            definition.peripherals.push(PeripheralDefinition::Spindle(SpindleDefinition {
                peripheral_id: id.clone(),
                name: tool.entry.name.clone(),
                attached_to: head,
                enable_pin: pin("enable").cloned(),
                direction_pin: None,
                speed_source: SpindleSpeedSource::Pwm {
                    pin: speed.clone(),
                    rpm_at_full_duty: limits.max_rpm,
                    min_duty: limits.min_rpm / limits.max_rpm,
                    curve: PwmCurve::Linear,
                },
                max_rpm: limits.max_rpm,
                min_rpm: limits.min_rpm,
                spin_up_time_constant_ms: 0.0,
                tool_mount: id.clone(),
                power_watts: tool.part.power_w,
            }));
            process(definition, ProcessKind::Milling, id);
            true
        }
        ToolRole::Laser => {
            let Some(speed) = pin("speed") else { return false };
            definition.peripherals.push(PeripheralDefinition::Laser(LaserDefinition {
                peripheral_id: id.clone(),
                name: tool.entry.name.clone(),
                attached_to: head,
                enable_pin: pin("enable").cloned(),
                power_source: LaserPowerSource::Pwm { pin: speed.clone(), frequency_hz_hint: None },
                max_power_w: number(&tool.part.values, "optical_power_w").unwrap_or(1.0),
                spot_diameter_mm: 0.1,
                wavelength_nm: number(&tool.part.values, "wavelength_nm").unwrap_or(450.0),
                tool_mount: id.clone(),
                focus_distance_mm: number(&tool.part.values, "focus_mm"),
                safety_interlock: None,
                fall_policy: FallPolicy::default(),
            }));
            process(definition, ProcessKind::Laser, id);
            true
        }
        ToolRole::Pen => {
            let Some(speed) = pin("speed") else { return false };
            definition.peripherals.push(PeripheralDefinition::Servo(ServoDefinition {
                peripheral_id: if device.index == 0 { "pen_lift".into() } else { format!("{id}_lift") },
                name: "Pen lift".into(),
                attached_to: head,
                pwm_pin: speed.clone(),
                angle_at_duty: vec![(2.5, 0.0), (12.5, 180.0)],
                purpose: ServoPurpose::PenLift,
                pen_down_range_deg: Some([0.0, 45.0]),
            }));
            process(definition, ProcessKind::Plotting, id);
            true
        }
        ToolRole::Extruder => {
            let (Some(heater), Some(sensor)) = (pin("heater"), pin("sensor")) else { return false };
            let n = device.extruder;
            let Ok(offset) = u8::try_from(n) else { return false };
            let actuator = ActuatorId(3 + offset);
            let hotend = if n == 0 { "hotend".to_owned() } else { format!("hotend{}", n + 1) };
            definition.actuators.push(ActuatorBinding {
                board: None,
                actuator,
                role: ActuatorRole::Extruder { extruder_id: id.clone() },
                steps_per_unit: Some(93.0),
                direction_sign: 1,
                unit: ActuatorUnit::Millimetre,
                gear_ratio: 1.0,
            });
            definition.peripherals.push(PeripheralDefinition::Extruder(ExtruderDefinition {
                peripheral_id: id.clone(),
                name: tool.entry.name.clone(),
                attached_to: head.clone(),
                actuator,
                filament_diameter_mm: number(&tool.part.values, "filament_mm").unwrap_or(1.75),
                nozzle_diameter_mm: number(&tool.part.values, "nozzle_mm").unwrap_or(0.4),
                hotend: hotend.clone(),
                min_extrusion_temp_c: 170.0,
                spool: SpoolDefinition { length_mm: 330_000.0, material: "pla".into(), density_g_cm3: 1.24 },
                tool_mount: id.clone(),
                retraction_detection_mm: 0.3,
            }));
            definition.peripherals.push(PeripheralDefinition::Heater(HeaterDefinition {
                peripheral_id: hotend.clone(),
                name: if n == 0 { "Hot end".into() } else { format!("Hot end {}", n + 1) },
                attached_to: head,
                config_name: hotend,
                kind: HeaterKind::Hotend,
                designator: "T".into(),
                tool_id: Some(offset),
                heater_pin: heater.clone(),
                sensor_channel: sensor.clone(),
                max_temp_c: number(&tool.part.values, "max_temp_c").unwrap_or(280.0),
                thermal: ThermalModelParameters::defaults_for(HeaterKind::Hotend),
            }));
            process(definition, ProcessKind::Extrusion, id);
            true
        }
    }
}
