//! Motion settings read from `config.ini` with the firmware defaults (`Robot::load_config`, `Planner::configure`,
//! `Robot::configure_actuators`, `check_max_actuator_speeds`, `main.cpp` step frequency).
//!
//! Every value is `f32` like the firmware, so planning decisions (step rounding, tick flooring) match it.

use super::api::MotionConfigError;
use super::kinematics::Arm;
use super::MAX_ACTUATORS;
use bench_config::smoothie::reader::{firmware_bool, ConfigDocument, SectionMap};
use bench_config::smoothie::typed::BoardConfig;

/// Default step ticker frequency of a release build (`main.cpp`).
pub(super) const DEFAULT_STEP_FREQUENCY: u32 = 200_000;

/// The configured motion settings (some change at run time through M92, M203, M204, M205, M665).
#[derive(Debug, Clone)]
pub(super) struct Settings {
    /// Actuator count (also the axis count).
    pub n: usize,
    /// Physical secondary motor slots, indexed by primary XYZ axis.
    pub slaves: [Option<usize>; 3],
    /// Arm solution.
    pub arm: Arm,
    /// Steps per mm (or per degree) per actuator.
    pub steps_per_mm: [f32; MAX_ACTUATORS],
    /// Actuator max rate, mm/s.
    pub max_rate: [f32; MAX_ACTUATORS],
    /// Actuator acceleration, mm/s²; `-1` (anything <= 0.0001) uses the default.
    pub acceleration: [f32; MAX_ACTUATORS],
    /// Cartesian X Y Z speed caps, mm/s (`x_axis_max_speed` etc. / 60).
    pub max_speeds: [f32; 3],
    /// Overall speed cap, mm/s (0: off).
    pub max_speed: f32,
    /// `default_acceleration`, mm/s².
    pub default_acceleration: f32,
    /// `[planner] junction_deviation`.
    pub junction_deviation: f32,
    /// `[planner] z_junction_deviation` (< 0: use the XY value).
    pub z_junction_deviation: f32,
    /// `[planner] minimum_planner_speed`, mm/s.
    pub minimum_planner_speed: f32,
    /// `delta_segments_per_second` (100 for deltas, else 0).
    pub delta_segments_per_second: f32,
    /// `mm_per_line_segment`.
    pub mm_per_line_segment: f32,
    /// `mm_per_arc_segment`.
    pub mm_per_arc_segment: f32,
    /// `mm_max_arc_error`.
    pub mm_max_arc_error: f32,
    /// `arc_correction` (read as a float, compared with an integer counter).
    pub arc_correction: f32,
    /// `segment_z_moves`.
    pub segment_z_moves: bool,
    /// `default_feed_rate`, mm/min (feed hold ramp when no block runs).
    pub default_feed_rate: f32,
    /// Step ticker frequency, Hz (`[system] step_frequency`).
    pub step_frequency: u32,
    /// Actuators taken by an enabled `[extruder]` instance (actuator 3 + `tool_id`, `set_extruder(true)`).
    pub is_extruder: [bool; MAX_ACTUATORS],
    /// `[actuator] backlash_mm` per actuator (M425 X..).
    pub backlash_mm: [f32; MAX_ACTUATORS],
    /// Backlash compensation on (`[motion control] backlash_enable`, M425 P); every actuator shares it.
    pub backlash_enabled: bool,
}

/// `ConfigReader::get_float`: the value when it parses, else the default.
pub(super) fn float(map: &SectionMap, key: &str, default: f32) -> f32 {
    map.get(key).and_then(|located| located.value.trim().parse::<f32>().ok()).unwrap_or(default)
}

/// `ConfigReader::get_double`.
pub(super) fn double(map: &SectionMap, key: &str, default: f64) -> f64 {
    map.get(key).and_then(|located| located.value.trim().parse::<f64>().ok()).unwrap_or(default)
}

/// `ConfigReader::get_bool`.
pub(super) fn boolean(map: &SectionMap, key: &str, default: bool) -> bool {
    map.get(key).map_or(default, |located| firmware_bool(located.value.trim()))
}

impl Settings {
    /// Reads the settings from `config`.
    pub fn from_config(config: &ConfigDocument) -> Result<Self, MotionConfigError> {
        let board = BoardConfig::from_document(config);
        // Robot::configure_actuators keeps trailing paired drivers out of the planner.
        let mut n = board.actuators.len().min(MAX_ACTUATORS);
        let mut slaves = [None; 3];
        for (i, motor) in board.actuators.iter().enumerate().skip(3) {
            let Some(name) = &motor.slaved_to else { continue };
            let driver = motor
                .driver
                .as_ref()
                .map_or(if i < 4 { "tmc2590" } else { "external" }, |v| v.value.as_str());
            if !matches!(driver, "tmc2590" | "tmc2660") || matches!(name.value.as_str(), "" | "none") {
                continue;
            }
            n = n.min(i);
            let Some(a) = board.actuators.iter().take(3).position(|m| m.name == name.value) else { break };
            let primary = &board.actuators[a];
            if slaves[a].is_some()
                || primary.driver.as_ref().map_or("tmc2590", |v| v.value.as_str()) != driver
                || primary.microsteps.as_ref().map_or(32, |v| v.value)
                    != motor.microsteps.as_ref().map_or(32, |v| v.value)
            {
                break;
            }
            slaves[a] = Some(i);
        }
        if n == 0 {
            return Err(MotionConfigError::NoActuator);
        }
        let section = |name: &str| config.section(name).unwrap_or_default();
        let motion = section("motion control");
        let planner = section("planner");
        let actuator_maps = config.sub_sections("actuator");
        let system = section("system");
        let step_frequency = system
            .get("step_frequency")
            .and_then(|located| located.value.trim().parse::<i64>().ok())
            .filter(|f| *f >= 1)
            .map_or(DEFAULT_STEP_FREQUENCY, |f| u32::try_from(f).unwrap_or(u32::MAX));

        let arm = Arm::from_config(config, &board.motion.kinematics);
        let is_delta = arm.is_delta();

        let mut steps_per_mm = [1.0_f32; MAX_ACTUATORS];
        let mut max_rate = [50.0_f32; MAX_ACTUATORS];
        let mut acceleration = [-1.0_f32; MAX_ACTUATORS];
        let mut backlash_mm = [0.0_f32; MAX_ACTUATORS];
        for actuator in &board.actuators[..n] {
            let i = usize::from(actuator.index);
            let empty = SectionMap::new();
            let map = actuator_maps.get(actuator.name).unwrap_or(&empty);
            steps_per_mm[i] = float(map, "steps_per_mm", if i == 2 { 2560.0 } else { 80.0 });
            max_rate[i] = float(map, "max_rate", 30000.0) / 60.0;
            acceleration[i] = float(map, "acceleration", -1.0);
            backlash_mm[i] = float(map, "backlash_mm", 0.0);
        }

        let mut settings = Self {
            n,
            slaves,
            arm,
            steps_per_mm,
            max_rate,
            acceleration,
            max_speeds: [
                float(&motion, "x_axis_max_speed", 60000.0) / 60.0,
                float(&motion, "y_axis_max_speed", 60000.0) / 60.0,
                float(&motion, "z_axis_max_speed", 300.0) / 60.0,
            ],
            max_speed: float(&motion, "max_speed", 0.0) / 60.0,
            default_acceleration: float(&motion, "default_acceleration", 100.0),
            junction_deviation: float(&planner, "junction_deviation", 0.05),
            z_junction_deviation: float(&planner, "z_junction_deviation", -1.0),
            minimum_planner_speed: float(&planner, "minimum_planner_speed", 0.0),
            delta_segments_per_second: float(
                &motion,
                "delta_segments_per_second",
                if is_delta { 100.0 } else { 0.0 },
            ),
            mm_per_line_segment: float(&motion, "mm_per_line_segment", 0.0),
            mm_per_arc_segment: float(&motion, "mm_per_arc_segment", 0.0),
            mm_max_arc_error: float(&motion, "mm_max_arc_error", 0.01),
            arc_correction: float(&motion, "arc_correction", 5.0),
            segment_z_moves: boolean(&motion, "segment_z_moves", true),
            default_feed_rate: float(&motion, "default_feed_rate", 4000.0),
            step_frequency,
            is_extruder: extruders(config, n),
            backlash_mm,
            backlash_enabled: boolean(&motion, "backlash_enable", false),
        };
        for i in 0..n {
            settings.check_max_actuator_speed(i);
        }
        Ok(settings)
    }

    /// Step ticker frequency as a float (`STEP_TICKER_FREQUENCY`).
    pub fn frequency(&self) -> f32 {
        self.step_frequency as f32
    }

    /// `check_max_actuator_speeds` for one actuator: `max_rate * steps_per_mm` may not exceed the step frequency.
    pub fn check_max_actuator_speed(&mut self, i: usize) {
        let step_freq = self.max_rate[i] * self.steps_per_mm[i];
        if step_freq > self.frequency() {
            self.max_rate[i] = (self.frequency() / self.steps_per_mm[i]).floor();
        }
    }
}

/// `Extruder::load`/`configure`: every `[extruder]` instance with `enable = true` takes actuator
/// `3 + tool_id` when that actuator exists.
fn extruders(config: &ConfigDocument, n: usize) -> [bool; MAX_ACTUATORS] {
    let mut out = [false; MAX_ACTUATORS];
    for map in config.sub_sections("extruder").values() {
        if !boolean(map, "enable", false) {
            continue;
        }
        let tool_id = map.get("tool_id").and_then(|l| l.value.trim().parse::<i64>().ok()).unwrap_or(0);
        if let Ok(i) = usize::try_from(3 + tool_id) {
            if (3..n).contains(&i) {
                out[i] = true;
            }
        }
    }
    out
}
