//! Peripherals (spec 03 3.6): the enum, its common accessors and the motion-side variants. Heaters live in
//! `heaters.rs`, tool handling and sensors in `handling.rs`.
//!
//! Every variant has `peripheral_id`, `name` (default empty) and `attached_to` (link for rendering; default none).
use super::handling::{FeederDefinition, GripperDefinition, SensorDefinition, ToolChangerDefinition};
use super::heaters::HeaterDefinition;
use super::pins::PinRef;
use bench_types::{ActuatorId, LinkId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// One peripheral of the machine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PeripheralDefinition {
    /// Spindle.
    Spindle(SpindleDefinition),
    /// FDM extruder.
    Extruder(ExtruderDefinition),
    /// Hot end, bed or chamber heater.
    Heater(HeaterDefinition),
    /// Fan.
    Fan(FanDefinition),
    /// Laser.
    Laser(LaserDefinition),
    /// Coolant, vacuum pump, dust collector, lights.
    Relay(RelayDefinition),
    /// Automatic or manual tool changer.
    ToolChanger(ToolChangerDefinition),
    /// Vacuum nozzle or mechanical gripper.
    Gripper(GripperDefinition),
    /// Pen lift, probe deploy (BLTouch).
    Servo(ServoDefinition),
    /// Pick and place tape or tray feeder.
    Feeder(FeederDefinition),
    /// Door switch, filament runout, tool-present.
    Sensor(SensorDefinition),
}

/// A pin used by a peripheral, with its path below the peripheral (`enable_pin`, `speed_source/pwm/pin`).
pub type PeripheralPin<'a> = (&'static str, &'a PinRef);

impl PeripheralDefinition {
    /// The peripheral id.
    #[must_use]
    pub fn peripheral_id(&self) -> &str {
        match self {
            Self::Spindle(p) => &p.peripheral_id,
            Self::Extruder(p) => &p.peripheral_id,
            Self::Heater(p) => &p.peripheral_id,
            Self::Fan(p) => &p.peripheral_id,
            Self::Laser(p) => &p.peripheral_id,
            Self::Relay(p) => &p.peripheral_id,
            Self::ToolChanger(p) => &p.peripheral_id,
            Self::Gripper(p) => &p.peripheral_id,
            Self::Servo(p) => &p.peripheral_id,
            Self::Feeder(p) => &p.peripheral_id,
            Self::Sensor(p) => &p.peripheral_id,
        }
    }

    /// The link the peripheral is drawn on, if any.
    #[must_use]
    pub fn attached_to(&self) -> Option<&LinkId> {
        match self {
            Self::Spindle(p) => p.attached_to.as_ref(),
            Self::Extruder(p) => p.attached_to.as_ref(),
            Self::Heater(p) => p.attached_to.as_ref(),
            Self::Fan(p) => p.attached_to.as_ref(),
            Self::Laser(p) => p.attached_to.as_ref(),
            Self::Relay(p) => p.attached_to.as_ref(),
            Self::ToolChanger(p) => p.attached_to.as_ref(),
            Self::Gripper(p) => p.attached_to.as_ref(),
            Self::Servo(p) => p.attached_to.as_ref(),
            Self::Feeder(p) => p.attached_to.as_ref(),
            Self::Sensor(p) => p.attached_to.as_ref(),
        }
    }

    /// The tool mount a tool-using peripheral works through.
    #[must_use]
    pub fn tool_mount(&self) -> Option<&str> {
        match self {
            Self::Spindle(p) => Some(&p.tool_mount),
            Self::Extruder(p) => Some(&p.tool_mount),
            Self::Laser(p) => Some(&p.tool_mount),
            Self::Gripper(p) => Some(&p.tool_mount),
            _ => None,
        }
    }

    /// Every pin the peripheral uses, with its path below the peripheral.
    #[must_use]
    pub fn pins(&self) -> Vec<PeripheralPin<'_>> {
        let mut pins: Vec<(&'static str, Option<&PinRef>)> = Vec::new();
        match self {
            Self::Spindle(p) => {
                pins.push(("enable_pin", p.enable_pin.as_ref()));
                pins.push(("direction_pin", p.direction_pin.as_ref()));
                if let SpindleSpeedSource::Pwm { pin, .. } = &p.speed_source {
                    pins.push(("speed_source/pwm/pin", Some(pin)));
                }
            }
            Self::Heater(p) => {
                pins.push(("heater_pin", Some(&p.heater_pin)));
                pins.push(("sensor_channel", Some(&p.sensor_channel)));
            }
            Self::Fan(p) => pins.push(("pwm_pin", Some(&p.pwm_pin))),
            Self::Laser(p) => {
                pins.push(("enable_pin", p.enable_pin.as_ref()));
                if let LaserPowerSource::Pwm { pin, .. } = &p.power_source {
                    pins.push(("power_source/pwm/pin", Some(pin)));
                }
                pins.push(("safety_interlock", p.safety_interlock.as_ref()));
            }
            Self::Relay(p) => pins.push(("output_pin", Some(&p.output_pin))),
            Self::ToolChanger(p) => {
                pins.push(("drawbar_pin", p.drawbar_pin.as_ref()));
                pins.push(("tool_present_input", p.tool_present_input.as_ref()));
            }
            Self::Gripper(p) => {
                pins.push(("vacuum_pin", p.vacuum_pin.as_ref()));
                pins.push(("valve_pin", p.valve_pin.as_ref()));
            }
            Self::Servo(p) => pins.push(("pwm_pin", Some(&p.pwm_pin))),
            Self::Feeder(p) => pins.push(("advance_pin", p.advance_pin.as_ref())),
            Self::Extruder(_) | Self::Sensor(_) => {}
        }
        pins.into_iter().filter_map(|(path, pin)| pin.map(|pin| (path, pin))).collect()
    }
}

/// Response curve from PWM duty to rpm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum PwmCurve {
    /// rpm proportional to duty above `min_duty` (default).
    #[default]
    Linear,
}

/// How the spindle speed is commanded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum SpindleSpeedSource {
    /// PWM duty on a pin.
    Pwm {
        /// PWM output.
        pin: PinRef,
        /// rpm at 100 % duty.
        rpm_at_full_duty: f64,
        /// Duty fraction 0..1 below which the spindle stops (default 0).
        #[serde(default)]
        min_duty: f64,
        /// Response curve (default linear).
        #[serde(default)]
        curve: PwmCurve,
    },
    /// A named firmware value.
    NamedValue {
        /// Value name.
        key: String,
    },
    /// Constant speed whenever enabled.
    Fixed {
        /// rpm.
        rpm: f64,
    },
}

/// A spindle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct SpindleDefinition {
    /// Peripheral id.
    pub peripheral_id: String,
    /// Display name (default empty).
    #[serde(default)]
    pub name: String,
    /// Link it is drawn on.
    #[serde(default)]
    pub attached_to: Option<LinkId>,
    /// On/off output.
    #[serde(default)]
    pub enable_pin: Option<PinRef>,
    /// Clockwise / counter-clockwise output.
    #[serde(default)]
    pub direction_pin: Option<PinRef>,
    /// Speed command.
    pub speed_source: SpindleSpeedSource,
    /// rpm.
    pub max_rpm: f64,
    /// rpm (default 0).
    #[serde(default)]
    pub min_rpm: f64,
    /// First-order response time constant, ms; 0 = instant (default 0).
    #[serde(default)]
    pub spin_up_time_constant_ms: f64,
    /// Tool mount it drives.
    pub tool_mount: String,
    /// Rated power, W.
    #[serde(default)]
    pub power_watts: Option<f64>,
}

/// Filament spool of an extruder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct SpoolDefinition {
    /// Initial filament length, mm.
    pub length_mm: f64,
    /// Material name in the material table (`pla`).
    pub material: String,
    /// g/cm³.
    pub density_g_cm3: f64,
}

/// An FDM extruder. Its actuator is `3 + tool_id` on the board (firmware `Extruder.cpp`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct ExtruderDefinition {
    /// Peripheral id.
    pub peripheral_id: String,
    /// Display name (default empty).
    #[serde(default)]
    pub name: String,
    /// Link it is drawn on.
    #[serde(default)]
    pub attached_to: Option<LinkId>,
    /// Filament drive actuator (its board comes from the matching `ActuatorBinding`).
    pub actuator: ActuatorId,
    /// mm.
    pub filament_diameter_mm: f64,
    /// mm.
    pub nozzle_diameter_mm: f64,
    /// `peripheral_id` of the hot-end heater.
    pub hotend: String,
    /// Below this, extrusion is cold extrusion, °C (default 170).
    #[serde(default = "default_min_extrusion_temp_c")]
    pub min_extrusion_temp_c: f64,
    /// Spool.
    pub spool: SpoolDefinition,
    /// Tool mount of the nozzle.
    pub tool_mount: String,
    /// Backward feed longer than this is a retraction, mm (default 0.3).
    #[serde(default = "default_retraction_detection_mm")]
    pub retraction_detection_mm: f64,
}

fn default_min_extrusion_temp_c() -> f64 {
    170.0
}

fn default_retraction_detection_mm() -> f64 {
    0.3
}

/// A fan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct FanDefinition {
    /// Peripheral id.
    pub peripheral_id: String,
    /// Display name (default empty).
    #[serde(default)]
    pub name: String,
    /// Link it is drawn on.
    #[serde(default)]
    pub attached_to: Option<LinkId>,
    /// PWM or switched output.
    pub pwm_pin: PinRef,
    /// rpm at full duty.
    pub max_rpm: f64,
}

/// How laser power is commanded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum LaserPowerSource {
    /// PWM duty on a pin.
    Pwm {
        /// PWM output.
        pin: PinRef,
        /// Expected PWM frequency, Hz.
        #[serde(default)]
        frequency_hz_hint: Option<f64>,
    },
    /// A named firmware value.
    NamedValue {
        /// Value name.
        key: String,
    },
}

/// A laser.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct LaserDefinition {
    /// Peripheral id.
    pub peripheral_id: String,
    /// Display name (default empty).
    #[serde(default)]
    pub name: String,
    /// Link it is drawn on.
    #[serde(default)]
    pub attached_to: Option<LinkId>,
    /// On/off (TTL) output.
    #[serde(default)]
    pub enable_pin: Option<PinRef>,
    /// Power command.
    pub power_source: LaserPowerSource,
    /// W.
    pub max_power_w: f64,
    /// mm.
    pub spot_diameter_mm: f64,
    /// nm.
    pub wavelength_nm: f64,
    /// Tool mount of the head.
    pub tool_mount: String,
    /// Focus height above the tool mount, mm.
    #[serde(default)]
    pub focus_distance_mm: Option<f64>,
    /// Interlock input.
    #[serde(default)]
    pub safety_interlock: Option<PinRef>,
    /// What happens to a piece the beam cuts free.
    #[serde(default)]
    pub fall_policy: FallPolicy,
}

/// What the bench does with a piece a laser cut free.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum FallPolicy {
    /// It stays where it is.
    #[default]
    Keep,
    /// It falls away: every body but the largest is removed at the next move with the beam off.
    Remove,
}

/// What a relay switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum RelayPurpose {
    /// Coolant pump or mist.
    Coolant,
    /// Vacuum pump.
    VacuumPump,
    /// Dust collector.
    DustCollector,
    /// Lights.
    Lights,
    /// Plotter pen solenoid: the pen is down while it is on.
    PenSolenoid,
    /// Anything else (default).
    #[default]
    Other,
}

/// A switched output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct RelayDefinition {
    /// Peripheral id.
    pub peripheral_id: String,
    /// Display name (default empty).
    #[serde(default)]
    pub name: String,
    /// Link it is drawn on.
    #[serde(default)]
    pub attached_to: Option<LinkId>,
    /// Switched output.
    pub output_pin: PinRef,
    /// What it switches (default other).
    #[serde(default)]
    pub purpose: RelayPurpose,
}

/// What a servo moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum ServoPurpose {
    /// Plotter pen lift.
    PenLift,
    /// Deployable probe (BLTouch).
    ProbeDeploy,
    /// Anything else (default).
    #[default]
    Other,
}

/// A hobby servo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct ServoDefinition {
    /// Peripheral id.
    pub peripheral_id: String,
    /// Display name (default empty).
    #[serde(default)]
    pub name: String,
    /// Link it is drawn on.
    #[serde(default)]
    pub attached_to: Option<LinkId>,
    /// PWM output.
    pub pwm_pin: PinRef,
    /// Calibration points (duty percent, angle in degrees), interpolated linearly.
    #[serde(default)]
    pub angle_at_duty: Vec<(f64, f64)>,
    /// What it moves (default other).
    #[serde(default)]
    pub purpose: ServoPurpose,
    /// A pen lift: the angles, degrees, at which the pen touches the sheet. Unset: the Z height decides.
    #[serde(default)]
    pub pen_down_range_deg: Option<[f64; 2]>,
}
