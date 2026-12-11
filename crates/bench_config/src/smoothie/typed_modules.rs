//! Typed module sections of `BoardConfig`: endstops, Z probe, laser, extruders, temperature controls and switches
//! (spec 08 8.5.1). Module defaults are those of the SmoothieV2 sources (`enable` defaults to false everywhere,
//! `[laser] pwm_pin` to `nc`, `[extruder] tool_id` to 0). Each instance keeps its raw effective values in `raw`.
use super::reader::{ConfigDocument, SectionMap};
use super::typed::{boolean, opt_bool, opt_int, opt_number, text, Valued};
use serde::Serialize;

/// `[endstops] common.*`.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct EndstopsCommon {
    /// `common.debounce_ms`.
    pub debounce_ms: Option<Valued<i64>>,
    /// `common.corexy_homing`, `delta_homing`, `rdelta_homing`, `scara_homing`, `home_z_first`,
    /// `move_to_origin_after_home` by key.
    pub flags: Vec<(String, Valued<bool>)>,
    /// `common.homing_order`.
    pub homing_order: Option<Valued<String>>,
    /// `common.alpha_trim_mm` .. `common.gamma_trim_mm`.
    pub trim_mm: [Option<Valued<f64>>; 3],
}

/// One `[endstops] <name>.*` instance.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EndstopConfig {
    /// Instance name (`minx`).
    pub name: String,
    /// `enable` (default false).
    pub enable: Valued<bool>,
    /// `pin`.
    pub pin: Option<Valued<String>>,
    /// `axis` (`X Y Z A B C`).
    pub axis: Option<Valued<String>>,
    /// `homing_direction` (`home_to_min`, `home_to_max`, `none`).
    pub homing_direction: Option<Valued<String>>,
    /// `homing_position`, mm.
    pub homing_position: Option<Valued<f64>>,
    /// `max_travel`, mm.
    pub max_travel: Option<Valued<f64>>,
    /// `fast_rate`, mm/s.
    pub fast_rate: Option<Valued<f64>>,
    /// `slow_rate`, mm/s.
    pub slow_rate: Option<Valued<f64>>,
    /// `retract`, mm.
    pub retract: Option<Valued<f64>>,
    /// `limit_enable` (default false).
    pub limit_enable: Valued<bool>,
}

/// `[endstops]`.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct EndstopsConfig {
    /// `common.*`.
    pub common: EndstopsCommon,
    /// Instances other than `common`, sorted by name.
    pub instances: Vec<EndstopConfig>,
}

impl EndstopsConfig {
    pub(crate) fn from_document(document: &ConfigDocument) -> Self {
        let groups = document.sub_sections("endstops");
        let mut config = Self::default();
        if let Some(common) = groups.get("common") {
            config.common = EndstopsCommon {
                debounce_ms: opt_int(common, "debounce_ms"),
                flags: [
                    "corexy_homing",
                    "delta_homing",
                    "rdelta_homing",
                    "scara_homing",
                    "home_z_first",
                    "move_to_origin_after_home",
                ]
                .into_iter()
                .filter_map(|key| opt_bool(common, key).map(|v| (key.to_owned(), v)))
                .collect(),
                homing_order: text(common, "homing_order"),
                trim_mm: ["alpha", "beta", "gamma"].map(|a| opt_number(common, &format!("{a}_trim_mm"))),
            };
        }
        for (name, map) in groups.iter().filter(|(name, _)| *name != "common") {
            config.instances.push(EndstopConfig {
                name: name.clone(),
                enable: boolean(map, "enable", false),
                pin: text(map, "pin"),
                axis: text(map, "axis"),
                homing_direction: text(map, "homing_direction"),
                homing_position: opt_number(map, "homing_position"),
                max_travel: opt_number(map, "max_travel"),
                fast_rate: opt_number(map, "fast_rate"),
                slow_rate: opt_number(map, "slow_rate"),
                retract: opt_number(map, "retract"),
                limit_enable: boolean(map, "limit_enable", false),
            });
        }
        config
    }

    /// The instance named `name`.
    #[must_use]
    pub fn instance(&self, name: &str) -> Option<&EndstopConfig> {
        self.instances.iter().find(|e| e.name == name)
    }
}

/// `[zprobe]`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ZProbeConfig {
    /// `enable` (default false).
    pub enable: Valued<bool>,
    /// `probe_pin`.
    pub probe_pin: Option<Valued<String>>,
    /// `debounce_ms`.
    pub debounce_ms: Option<Valued<i64>>,
    /// `slow_feedrate`, mm/s.
    pub slow_feedrate: Option<Valued<f64>>,
    /// `fast_feedrate`, mm/s.
    pub fast_feedrate: Option<Valued<f64>>,
    /// `probe_height`, mm.
    pub probe_height: Option<Valued<f64>>,
    /// `max_travel`, mm.
    pub max_travel: Option<Valued<f64>>,
    /// Every effective value.
    pub raw: SectionMap,
}

impl ZProbeConfig {
    pub(crate) fn from_map(map: &SectionMap) -> Self {
        Self {
            enable: boolean(map, "enable", false),
            probe_pin: text(map, "probe_pin"),
            debounce_ms: opt_int(map, "debounce_ms"),
            slow_feedrate: opt_number(map, "slow_feedrate"),
            fast_feedrate: opt_number(map, "fast_feedrate"),
            probe_height: opt_number(map, "probe_height"),
            max_travel: opt_number(map, "max_travel"),
            raw: map.clone(),
        }
    }
}

/// `[laser]`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LaserConfig {
    /// `enable` (default false).
    pub enable: Valued<bool>,
    /// `pwm_pin` (default `nc`).
    pub pwm_pin: Valued<String>,
    /// `inverted_pwm`.
    pub inverted_pwm: Option<Valued<bool>>,
    /// `ttl_pin`.
    pub ttl_pin: Option<Valued<String>>,
    /// `maximum_power`.
    pub maximum_power: Option<Valued<f64>>,
    /// `minimum_power`.
    pub minimum_power: Option<Valued<f64>>,
    /// `maximum_s_value`.
    pub maximum_s_value: Option<Valued<f64>>,
    /// Every effective value.
    pub raw: SectionMap,
}

impl LaserConfig {
    pub(crate) fn from_map(map: &SectionMap) -> Self {
        Self {
            enable: boolean(map, "enable", false),
            pwm_pin: text(map, "pwm_pin").unwrap_or_else(|| Valued::default_value("nc".to_owned())),
            inverted_pwm: opt_bool(map, "inverted_pwm"),
            ttl_pin: text(map, "ttl_pin"),
            maximum_power: opt_number(map, "maximum_power"),
            minimum_power: opt_number(map, "minimum_power"),
            maximum_s_value: opt_number(map, "maximum_s_value"),
            raw: map.clone(),
        }
    }
}

/// One `[extruder] <name>.*` instance. Its motor is actuator `3 + tool_id`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExtruderConfig {
    /// Instance name.
    pub name: String,
    /// `enable` (default false).
    pub enable: Valued<bool>,
    /// `tool_id` (default 0).
    pub tool_id: Valued<i64>,
    /// `filament_diameter`, mm.
    pub filament_diameter: Option<Valued<f64>>,
    /// `x_offset`, `y_offset`, `z_offset`, mm.
    pub offset: [Option<Valued<f64>>; 3],
    /// Every effective value.
    pub raw: SectionMap,
}

impl ExtruderConfig {
    pub(crate) fn all(document: &ConfigDocument) -> Vec<Self> {
        document
            .sub_sections("extruder")
            .into_iter()
            .map(|(name, map)| Self {
                enable: boolean(&map, "enable", false),
                tool_id: opt_int(&map, "tool_id").unwrap_or_else(|| Valued::default_value(0)),
                filament_diameter: opt_number(&map, "filament_diameter"),
                offset: ["x", "y", "z"].map(|a| opt_number(&map, &format!("{a}_offset"))),
                name,
                raw: map,
            })
            .collect()
    }
}

/// One `[temperature control] <name>.*` instance.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TemperatureControlConfig {
    /// Instance name (the heater's `config_name`).
    pub name: String,
    /// `enable` (default false).
    pub enable: Valued<bool>,
    /// `sensor` (absent: thermistor).
    pub sensor: Option<Valued<String>>,
    /// `thermistor`.
    pub thermistor: Option<Valued<String>>,
    /// `thermistor_pin` (`ADC1_n`).
    pub thermistor_pin: Option<Valued<String>>,
    /// `heater_pin`.
    pub heater_pin: Option<Valued<String>>,
    /// `designator`.
    pub designator: Option<Valued<String>>,
    /// `tool_id`.
    pub tool_id: Option<Valued<i64>>,
    /// `max_temp`, °C.
    pub max_temp: Option<Valued<f64>>,
    /// Every effective value.
    pub raw: SectionMap,
}

impl TemperatureControlConfig {
    pub(crate) fn all(document: &ConfigDocument) -> Vec<Self> {
        document
            .sub_sections("temperature control")
            .into_iter()
            .map(|(name, map)| Self {
                enable: boolean(&map, "enable", false),
                sensor: text(&map, "sensor"),
                thermistor: text(&map, "thermistor"),
                thermistor_pin: text(&map, "thermistor_pin"),
                heater_pin: text(&map, "heater_pin"),
                designator: text(&map, "designator"),
                tool_id: opt_int(&map, "tool_id"),
                max_temp: opt_number(&map, "max_temp"),
                name,
                raw: map,
            })
            .collect()
    }

    /// Whether the sensor is a thermistor (`sensor` absent or `thermistor`).
    #[must_use]
    pub fn uses_thermistor(&self) -> bool {
        self.sensor.as_ref().is_none_or(|s| s.value == "thermistor")
    }
}

/// One `[switch] <name>.*` instance.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SwitchConfig {
    /// Instance name.
    pub name: String,
    /// `enable` (default false).
    pub enable: Valued<bool>,
    /// `input_on_command`.
    pub input_on_command: Option<Valued<String>>,
    /// `input_off_command`.
    pub input_off_command: Option<Valued<String>>,
    /// `subcode`.
    pub subcode: Option<Valued<i64>>,
    /// `output_pin`.
    pub output_pin: Option<Valued<String>>,
    /// `output_type` (`digital`, `sigmadeltapwm`, `hwpwm`; other values disable the output).
    pub output_type: Option<Valued<String>>,
    /// `input_pin`.
    pub input_pin: Option<Valued<String>>,
    /// `input_pin_behavior`.
    pub input_pin_behavior: Option<Valued<String>>,
    /// Every effective value.
    pub raw: SectionMap,
}

impl SwitchConfig {
    pub(crate) fn all(document: &ConfigDocument) -> Vec<Self> {
        document
            .sub_sections("switch")
            .into_iter()
            .map(|(name, map)| Self {
                enable: boolean(&map, "enable", false),
                input_on_command: text(&map, "input_on_command"),
                input_off_command: text(&map, "input_off_command"),
                subcode: opt_int(&map, "subcode"),
                output_pin: text(&map, "output_pin"),
                output_type: text(&map, "output_type"),
                input_pin: text(&map, "input_pin"),
                input_pin_behavior: text(&map, "input_pin_behavior"),
                name,
                raw: map,
            })
            .collect()
    }
}
