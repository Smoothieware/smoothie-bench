//! Field limits, defaults, units and help text of the machine builder forms (`GET /machines/schema`, spec 06
//! section 6.12). The limits repeat the definition validator's; the validator stays authoritative.
use crate::definition::{HeaterKind, ThermalModelParameters};
use crate::machine_api::HeaterDefaults;
use crate::machine_api::{FieldSchema, MachineSchema};

#[derive(Debug, Clone, Copy)]
enum Limit {
    Any,
    NotNegative,
    Positive,
}

type Row = (&'static str, Option<&'static str>, Limit, Option<&'static str>, &'static str);

const fn row(
    path: &'static str,
    unit: Option<&'static str>,
    limit: Limit,
    default: Option<&'static str>,
    help: &'static str,
) -> Row {
    (path, unit, limit, default, help)
}

const ROWS: &[Row] = &[
    row("controller", None, Limit::Any, Some("smoothieboard_v2"), "Firmware family and factory machine model."),
    row("peripherals/*/drawbar_motor/actuator", None, Limit::NotNegative, None, "Actuator driving the tool clamp."),
    row("peripherals/*/drawbar_motor/released_below", Some("mm"), Limit::Any, None, "Motor travel below which the clamp opens."),
    row("name", None, Limit::Any, None, "Name shown in the machine list."),
    row("description", None, Limit::Any, Some(r#""""#), "Free text about the machine."),
    row(
        "axes/*/min",
        Some("mm or deg"),
        Limit::Any,
        None,
        "Lower travel limit; must be below the upper limit.",
    ),
    row("axes/*/max", Some("mm or deg"), Limit::Any, None, "Upper travel limit."),
    row("axes/*/home_position", Some("mm or deg"), Limit::Any, None, "Axis value when its endstop triggers."),
    row(
        "axes/*/max_speed",
        Some("mm/s or deg/s"),
        Limit::Any,
        None,
        "Used for display and warnings; the firmware decides the real speed.",
    ),
    row(
        "axes/*/max_acceleration",
        Some("mm/s² or deg/s²"),
        Limit::Any,
        None,
        "Used for display and warnings only.",
    ),
    row(
        "axes/*/rotary_wraps",
        None,
        Limit::Any,
        Some("false"),
        "A rotary axis that turns without end stops.",
    ),
    row(
        "actuators/*/steps_per_unit",
        Some("steps per mm or deg"),
        Limit::Any,
        None,
        "Design value; empty means only the firmware value is known.",
    ),
    row("actuators/*/direction_sign", None, Limit::Any, Some("1"), "+1, or -1 for a mirrored mechanism."),
    row("actuators/*/gear_ratio", None, Limit::Any, Some("1.0"), "Extra reduction of a rotary drive."),
    row(
        "endstops/*/trigger_position",
        Some("mm or deg"),
        Limit::Any,
        None,
        "Position at which the switch closes.",
    ),
    row(
        "endstops/*/hysteresis",
        Some("mm or deg"),
        Limit::Any,
        Some("0.05"),
        "Travel back before the switch opens again.",
    ),
    row("probes/*/trigger_travel_mm", Some("mm"), Limit::Any, None, "Travel between touch and signal."),
    row("probes/*/overtravel_mm", Some("mm"), Limit::Any, Some("2.0"), "Further travel the probe survives."),
    row("probes/*/repeatability_mm", Some("mm"), Limit::Any, None, "Spread of the trigger position."),
    row(
        "peripherals/*/filament_diameter_mm",
        Some("mm"),
        Limit::Positive,
        None,
        "Filament the extruder pushes.",
    ),
    row("peripherals/*/nozzle_diameter_mm", Some("mm"), Limit::Positive, None, "Nozzle bore."),
    row(
        "peripherals/*/min_extrusion_temp_c",
        Some("°C"),
        Limit::NotNegative,
        Some("170.0"),
        "No material flows below this temperature.",
    ),
    row(
        "peripherals/*/retraction_detection_mm",
        Some("mm"),
        Limit::NotNegative,
        Some("0.3"),
        "Backward travel counted as a retraction.",
    ),
    row(
        "peripherals/*/spool/length_mm",
        Some("mm"),
        Limit::Positive,
        None,
        "Filament on the spool at the start.",
    ),
    row(
        "peripherals/*/spool/density_g_cm3",
        Some("g/cm³"),
        Limit::Positive,
        None,
        "Used for the mass of deposited material.",
    ),
    row(
        "peripherals/*/max_temp_c",
        Some("°C"),
        Limit::Any,
        None,
        "Highest allowed temperature of the heater.",
    ),
    row(
        "peripherals/*/thermal/ambient_c",
        Some("°C"),
        Limit::Any,
        Some("25.0"),
        "Temperature of the surroundings.",
    ),
    row("peripherals/*/thermal/initial_c", Some("°C"), Limit::Any, Some("25.0"), "Temperature at the start."),
    row(
        "peripherals/*/thermal/time_constant_seconds",
        Some("s"),
        Limit::Positive,
        None,
        "Time constant of the simulated heater.",
    ),
    row(
        "peripherals/*/thermal/full_power_rise_c",
        Some("°C"),
        Limit::Positive,
        None,
        "Rise above ambient at full power.",
    ),
    row(
        "peripherals/*/thermal/reference_ohms",
        Some("ohm"),
        Limit::Positive,
        Some("100000.0"),
        "Thermistor resistance at the reference temperature.",
    ),
    row("peripherals/*/thermal/beta_kelvin", Some("K"), Limit::Positive, Some("4066.0"), "Thermistor beta."),
    row(
        "peripherals/*/thermal/pullup_ohms",
        Some("ohm"),
        Limit::Positive,
        Some("4700.0"),
        "Pull-up resistor of the sensor input.",
    ),
    row("peripherals/*/max_rpm", Some("rpm"), Limit::Any, None, "Highest spindle speed."),
    row("peripherals/*/min_rpm", Some("rpm"), Limit::Any, Some("0.0"), "Lowest spindle speed."),
    row(
        "peripherals/*/spin_up_time_constant_ms",
        Some("ms"),
        Limit::Any,
        Some("0.0"),
        "Spindle response time; 0 is instant.",
    ),
    row(
        "peripherals/*/max_power_w",
        Some("W"),
        Limit::Any,
        None,
        "Optical power of the laser at full command.",
    ),
    row("peripherals/*/spot_diameter_mm", Some("mm"), Limit::Any, None, "Spot size at focus."),
    row("peripherals/*/wavelength_nm", Some("nm"), Limit::Any, None, "Laser wavelength."),
];

/// The field table.
#[must_use]
pub fn machine_schema() -> MachineSchema {
    let fields = ROWS
        .iter()
        .map(|&(path, unit, limit, default, help)| FieldSchema {
            path: format!("/{path}"),
            unit: unit.map(str::to_owned),
            minimum: (!matches!(limit, Limit::Any)).then_some(0.0),
            is_minimum_exclusive: matches!(limit, Limit::Positive),
            default: default.and_then(|text| serde_json::from_str(text).ok()),
            help: help.to_owned(),
        })
        .collect();
    let heater_defaults = [HeaterKind::Hotend, HeaterKind::Bed, HeaterKind::Chamber, HeaterKind::Other]
        .into_iter()
        .map(|kind| HeaterDefaults { kind, thermal: ThermalModelParameters::defaults_for(kind) })
        .collect();
    MachineSchema { fields, heater_defaults }
}
