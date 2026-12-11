//! `BoardConfig`: typed extraction over the effective values of a `ConfigDocument` (spec 08 8.5). It never fails:
//! a bad value falls back to the firmware default (or `None` where the bench does not know one) and is already
//! reported by the document's `CFG_P004`/`CFG_P005` diagnostics. Every value carries its 1-based line (`None`
//! for a default).
use super::keys::{self, is_int, is_number, IGNORED_SECTIONS, SIMULATED_THERMAL};
use super::module_policy::{check_module_policy, ModuleFinding};
use super::reader::{firmware_bool, ConfigDocument, SectionMap};
use super::typed_modules::{
    EndstopsConfig, ExtruderConfig, LaserConfig, SwitchConfig, TemperatureControlConfig, ZProbeConfig,
};
use serde::Serialize;

/// A value and the line it came from.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Valued<T> {
    /// The value.
    pub value: T,
    /// 1-based line; `None` when the value is a default.
    pub line: Option<usize>,
}

impl<T> Valued<T> {
    /// A default value without a line.
    pub fn default_value(value: T) -> Self {
        Self { value, line: None }
    }
}

/// Number with a default.
pub(crate) fn number(map: &SectionMap, key: &str, default: f64) -> Valued<f64> {
    opt_number(map, key).unwrap_or_else(|| Valued::default_value(default))
}

/// Number, `None` when absent or not a number.
pub(crate) fn opt_number(map: &SectionMap, key: &str) -> Option<Valued<f64>> {
    let located = map.get(key)?;
    is_number(&located.value)
        .then(|| Valued { value: located.value.parse().unwrap_or_default(), line: Some(located.line) })
}

/// Integer (decimal or `0x` hex), `None` when absent or not a whole number.
pub(crate) fn opt_int(map: &SectionMap, key: &str) -> Option<Valued<i64>> {
    let located = map.get(key)?;
    if !is_int(&located.value) {
        return None;
    }
    let (negative, digits) = match located.value.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, located.value.strip_prefix('+').unwrap_or(&located.value)),
    };
    let parsed = match digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")) {
        Some(hex) => i64::from_str_radix(hex, 16).ok(),
        None => digits.parse::<i64>().ok(),
    }?;
    Some(Valued { value: if negative { -parsed } else { parsed }, line: Some(located.line) })
}

/// Boolean with the firmware default.
pub(crate) fn boolean(map: &SectionMap, key: &str, default: bool) -> Valued<bool> {
    opt_bool(map, key).unwrap_or_else(|| Valued::default_value(default))
}

/// Boolean, `None` when absent.
pub(crate) fn opt_bool(map: &SectionMap, key: &str) -> Option<Valued<bool>> {
    map.get(key).map(|located| Valued { value: firmware_bool(&located.value), line: Some(located.line) })
}

/// Text, `None` when absent.
pub(crate) fn text(map: &SectionMap, key: &str) -> Option<Valued<String>> {
    map.get(key).map(|located| Valued { value: located.value.clone(), line: Some(located.line) })
}

/// `[general]`.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct GeneralConfig {
    /// `grbl_mode`.
    pub grbl_mode: Option<Valued<bool>>,
    /// `config-override`.
    pub config_override: Option<Valued<bool>>,
}

/// `[linear delta]` (defaults from `LinearDeltaSolution.cpp`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LinearDeltaConfig {
    /// `arm_length` (default 250), mm.
    pub arm_length: Valued<f64>,
    /// `arm_radius` (default 124), mm.
    pub arm_radius: Valued<f64>,
    /// `delta_tower1_offset` .. `delta_tower3_offset` (default 0), mm.
    pub tower_offset: [Valued<f64>; 3],
    /// `delta_tower1_angle` .. `delta_tower3_angle` (default 0), degrees added to 210, 330, 90.
    pub tower_angle: [Valued<f64>; 3],
}

/// `[corexz]` (defaults from `CoreXZSolution.cpp`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CoreXzConfig {
    /// `x_reduction` (default 1).
    pub x_reduction: Valued<f64>,
    /// `z_reduction` (default 3).
    pub z_reduction: Valued<f64>,
}

/// The arm solution the firmware builds from `arm_solution` (`Robot.cpp`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ArmSolution {
    /// `cartesian`.
    Cartesian,
    /// `corexy` or `hbot`.
    CoreXy,
    /// `corexz` with `[corexz]`.
    CoreXz(CoreXzConfig),
    /// `linear_delta`, `delta`, `rostock`, `kossel` with `[linear delta]`.
    LinearDelta(LinearDeltaConfig),
    /// `rotary_delta` with `[rotary delta]` (raw effective values).
    RotaryDelta {
        /// Effective `[rotary delta]` values.
        values: SectionMap,
    },
    /// `morgan` with `[morgan scara]` (raw effective values).
    MorganScara {
        /// Effective `[morgan scara]` values.
        values: SectionMap,
    },
    /// Any other name: the firmware falls back to Cartesian.
    Unrecognised {
        /// The name as written.
        name: String,
    },
}

/// `[motion control]`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MotionConfig {
    /// `arm_solution` (default `cartesian`).
    pub arm_solution: Valued<String>,
    /// The solution and its section.
    pub kinematics: ArmSolution,
    /// `default_feed_rate`, mm/min.
    pub default_feed_rate: Option<Valued<f64>>,
    /// `default_seek_rate`, mm/min.
    pub default_seek_rate: Option<Valued<f64>>,
    /// `default_acceleration`, mm/s².
    pub default_acceleration: Option<Valued<f64>>,
    /// `x_axis_max_speed`, `y_axis_max_speed`, `z_axis_max_speed`, mm/min.
    pub axis_max_speed: [Option<Valued<f64>>; 3],
    /// `must_be_homed`.
    pub must_be_homed: Option<Valued<bool>>,
}

/// Actuator names in index order (`actuator_keys` of `Robot.cpp`).
pub const ACTUATOR_NAMES: [&str; 6] = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta"];

/// One `[actuator] <name>.*` instance.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ActuatorConfig {
    /// Index 0 to 5.
    pub index: u8,
    /// `alpha` .. `zeta`.
    pub name: &'static str,
    /// `steps_per_mm` (default 80, gamma 2560).
    pub steps_per_mm: Valued<f64>,
    /// `max_rate`, mm/min.
    pub max_rate: Option<Valued<f64>>,
    /// `acceleration`, mm/s².
    pub acceleration: Option<Valued<f64>>,
    /// `microsteps`.
    pub microsteps: Option<Valued<i64>>,
    /// `reversed` (default false).
    pub reversed: Valued<bool>,
    /// `step_pin` (absent: board default).
    pub step_pin: Option<Valued<String>>,
    /// `dir_pin`.
    pub dir_pin: Option<Valued<String>>,
    /// `en_pin`.
    pub en_pin: Option<Valued<String>>,
    /// `slaved_to`.
    pub slaved_to: Option<Valued<String>>,
    /// `driver`.
    pub driver: Option<Valued<String>>,
}

/// `[network]`.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct NetworkConfig {
    /// `enable`.
    pub enable: Option<Valued<bool>>,
    /// `webserver_enable`.
    pub webserver_enable: Option<Valued<bool>>,
    /// `shell_enable`.
    pub shell_enable: Option<Valued<bool>>,
    /// `ftp_enable`.
    pub ftp_enable: Option<Valued<bool>>,
    /// `ip_address`.
    pub ip_address: Option<Valued<String>>,
    /// `hostname`.
    pub hostname: Option<Valued<String>>,
}

/// The typed configuration of one board (spec 08 8.5).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BoardConfig {
    /// `[general]`.
    pub general: GeneralConfig,
    /// `[motion control]` and the kinematics section.
    pub motion: MotionConfig,
    /// The contiguous run of configured actuators from `alpha` (the firmware stops at the first missing one).
    pub actuators: Vec<ActuatorConfig>,
    /// `[endstops]`.
    pub endstops: EndstopsConfig,
    /// `[zprobe]` when present.
    pub zprobe: Option<ZProbeConfig>,
    /// `[laser]` when present.
    pub laser: Option<LaserConfig>,
    /// `[extruder]` instances.
    pub extruders: Vec<ExtruderConfig>,
    /// `[temperature control]` instances.
    pub temperature_controls: Vec<TemperatureControlConfig>,
    /// `[switch]` instances.
    pub switches: Vec<SwitchConfig>,
    /// `[pwm1] frequency`, `[pwm2] frequency`, Hz.
    pub pwm_timers: Vec<(u8, Valued<f64>)>,
    /// `[network]`.
    pub network: NetworkConfig,
    /// A `[simulated thermal]` section exists.
    pub legacy_simulated_thermal: bool,
    /// Module-policy findings (spec 08 8.8).
    pub unsupported_modules: Vec<ModuleFinding>,
    /// Ignored sections present (known-ignored and unknown).
    pub ignored_sections: Vec<String>,
}

fn arm_solution(document: &ConfigDocument, name: &str) -> ArmSolution {
    let section = |s: &str| document.section(s).unwrap_or_default();
    match name {
        "cartesian" => ArmSolution::Cartesian,
        "corexy" | "hbot" => ArmSolution::CoreXy,
        "corexz" => {
            let map = section("corexz");
            ArmSolution::CoreXz(CoreXzConfig {
                x_reduction: number(&map, "x_reduction", 1.0),
                z_reduction: number(&map, "z_reduction", 3.0),
            })
        }
        "linear_delta" | "delta" | "rostock" | "kossel" => {
            let map = section("linear delta");
            let tower =
                |what: &str| [1, 2, 3].map(|tower| number(&map, &format!("delta_tower{tower}_{what}"), 0.0));
            ArmSolution::LinearDelta(LinearDeltaConfig {
                arm_length: number(&map, "arm_length", 250.0),
                arm_radius: number(&map, "arm_radius", 124.0),
                tower_offset: tower("offset"),
                tower_angle: tower("angle"),
            })
        }
        "rotary_delta" => ArmSolution::RotaryDelta { values: section("rotary delta") },
        "morgan" => ArmSolution::MorganScara { values: section("morgan scara") },
        other => ArmSolution::Unrecognised { name: other.to_owned() },
    }
}

impl BoardConfig {
    /// Extracts the typed configuration from `document`.
    #[must_use]
    pub fn from_document(document: &ConfigDocument) -> Self {
        let section = |s: &str| document.section(s).unwrap_or_default();
        let general_map = section("general");
        let motion_map = section("motion control");
        let arm = text(&motion_map, "arm_solution")
            .unwrap_or_else(|| Valued::default_value("cartesian".to_owned()));
        let motion = MotionConfig {
            kinematics: arm_solution(document, &arm.value),
            arm_solution: arm,
            default_feed_rate: opt_number(&motion_map, "default_feed_rate"),
            default_seek_rate: opt_number(&motion_map, "default_seek_rate"),
            default_acceleration: opt_number(&motion_map, "default_acceleration"),
            axis_max_speed: ["x", "y", "z"]
                .map(|axis| opt_number(&motion_map, &format!("{axis}_axis_max_speed"))),
            must_be_homed: opt_bool(&motion_map, "must_be_homed"),
        };
        let actuator_groups = document.sub_sections("actuator");
        let mut actuators = Vec::new();
        for (index, name) in ACTUATOR_NAMES.iter().enumerate() {
            let Some(map) = actuator_groups.get(*name) else { break };
            actuators.push(ActuatorConfig {
                index: index as u8,
                name,
                steps_per_mm: number(map, "steps_per_mm", if index == 2 { 2560.0 } else { 80.0 }),
                max_rate: opt_number(map, "max_rate"),
                acceleration: opt_number(map, "acceleration"),
                microsteps: opt_int(map, "microsteps"),
                reversed: boolean(map, "reversed", false),
                step_pin: text(map, "step_pin"),
                dir_pin: text(map, "dir_pin"),
                en_pin: text(map, "en_pin"),
                slaved_to: text(map, "slaved_to"),
                driver: text(map, "driver"),
            });
        }
        let network_map = section("network");
        let pwm_timers = [1_u8, 2]
            .into_iter()
            .filter_map(|timer| {
                document
                    .section(&format!("pwm{timer}"))
                    .and_then(|map| opt_number(&map, "frequency"))
                    .map(|f| (timer, f))
            })
            .collect();
        let ignored_sections = document
            .section_names()
            .into_iter()
            .filter(|name| IGNORED_SECTIONS.contains(name) || !keys::is_recognised(name))
            .map(str::to_owned)
            .collect();
        Self {
            general: GeneralConfig {
                grbl_mode: opt_bool(&general_map, "grbl_mode"),
                config_override: opt_bool(&general_map, "config-override"),
            },
            motion,
            actuators,
            endstops: EndstopsConfig::from_document(document),
            zprobe: document.section("zprobe").map(|map| ZProbeConfig::from_map(&map)),
            laser: document.section("laser").map(|map| LaserConfig::from_map(&map)),
            extruders: ExtruderConfig::all(document),
            temperature_controls: TemperatureControlConfig::all(document),
            switches: SwitchConfig::all(document),
            pwm_timers,
            network: NetworkConfig {
                enable: opt_bool(&network_map, "enable"),
                webserver_enable: opt_bool(&network_map, "webserver_enable"),
                shell_enable: opt_bool(&network_map, "shell_enable"),
                ftp_enable: opt_bool(&network_map, "ftp_enable"),
                ip_address: text(&network_map, "ip_address"),
                hostname: text(&network_map, "hostname"),
            },
            legacy_simulated_thermal: document.has_section(SIMULATED_THERMAL),
            unsupported_modules: check_module_policy(document),
            ignored_sections,
        }
    }

    /// The configured actuator with `index`.
    #[must_use]
    pub fn actuator(&self, index: u8) -> Option<&ActuatorConfig> {
        self.actuators.iter().find(|a| a.index == index)
    }

    /// The `[temperature control]` instance named `name`.
    #[must_use]
    pub fn temperature_control(&self, name: &str) -> Option<&TemperatureControlConfig> {
        self.temperature_controls.iter().find(|t| t.name == name)
    }

    /// Pin identities (`PE0`, `PWM1_2`, `ADC1_1`) of the step, direction and enable outputs of the actuators.
    #[must_use]
    pub fn motion_output_pins(&self) -> Vec<String> {
        self.actuators
            .iter()
            .flat_map(|a| [&a.step_pin, &a.dir_pin, &a.en_pin])
            .filter_map(|pin| pin.as_ref().and_then(|p| pin_identity(&p.value)))
            .collect()
    }
}

/// Comparison identity of a pin text (spec 08 8.3.1), `None` for invalid names and `nc`.
#[must_use]
pub fn pin_identity(text: &str) -> Option<String> {
    let pin = crate::pin_syntax::SmoothiePin::parse(text).ok()?;
    (pin.signal != crate::pin_syntax::PinSignal::NotConnected).then(|| pin.identity())
}
