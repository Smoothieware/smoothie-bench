//! Heaters and the thermal model parameters written to `simulation.ini [thermal]` (spec 03 3.6, spec 08 8.6).
//! The firmware process computes temperatures; the bench only writes these parameters and reads `Temp` records.
use super::pins::PinRef;
use bench_types::LinkId;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Heater role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum HeaterKind {
    /// Extruder hot end.
    Hotend,
    /// Heated bed.
    Bed,
    /// Heated chamber.
    Chamber,
    /// Anything else.
    Other,
}

/// Injected heater fault (`simulation.ini` `heater_fault`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum HeaterFault {
    /// No fault (default).
    #[default]
    Normal,
    /// Heater does nothing.
    Disconnected,
    /// Heater always on.
    StuckOn,
}

/// Injected sensor fault (`simulation.ini` `sensor_fault`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum SensorFault {
    /// No fault (default).
    #[default]
    Normal,
    /// Open thermistor.
    Disconnected,
    /// Shorted thermistor.
    Shorted,
    /// Reading stops changing.
    Frozen,
}

/// First-order thermal model and thermistor of one heater (spec 08 8.6 key set).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct ThermalModelParameters {
    /// Electrical heater output level meaning "on".
    pub active_level: bool,
    /// °C.
    pub ambient_c: f64,
    /// Seconds; must be finite and positive.
    pub time_constant_seconds: f64,
    /// Steady-state rise above ambient at 100 % duty, °C; finite and positive.
    pub full_power_rise_c: f64,
    /// °C at power-on.
    pub initial_c: f64,
    /// Thermistor resistance at `reference_c`, Ω; finite and positive.
    pub reference_ohms: f64,
    /// °C.
    pub reference_c: f64,
    /// Thermistor beta, K; finite and positive.
    pub beta_kelvin: f64,
    /// Parallel resistor, Ω; 0 = none.
    pub parallel_ohms: f64,
    /// Pull-up resistor, Ω; finite and positive.
    pub pullup_ohms: f64,
    /// Sensor lag, seconds (optional).
    #[serde(default)]
    pub sensor_lag_seconds: Option<f64>,
    /// Injected heater fault (default normal).
    #[serde(default)]
    pub heater_fault: HeaterFault,
    /// Injected sensor fault (default normal).
    #[serde(default)]
    pub sensor_fault: SensorFault,
}

impl ThermalModelParameters {
    /// Bench defaults per heater kind (spec 03 3.6; bench choices, not firmware facts). The hot end must be slow like a
    /// real one: under the firmware's default PID (derivative factor 200) a 10 s constant stalls near 150 °C.
    /// Hot end 150 s and 500 °C rise,
    /// bed 90 s and 100 °C, chamber 300 s and 60 °C, other as hot end; all 100 kΩ at 25 °C, beta 4066,
    /// pull-up 4700 Ω, ambient and initial 25 °C, active high.
    #[must_use]
    pub fn defaults_for(kind: HeaterKind) -> Self {
        let (time_constant_seconds, full_power_rise_c) = match kind {
            HeaterKind::Hotend | HeaterKind::Other => (150.0, 500.0),
            HeaterKind::Bed => (90.0, 100.0),
            HeaterKind::Chamber => (300.0, 60.0),
        };
        Self {
            active_level: true,
            ambient_c: 25.0,
            time_constant_seconds,
            full_power_rise_c,
            initial_c: 25.0,
            reference_ohms: 100_000.0,
            reference_c: 25.0,
            beta_kelvin: 4066.0,
            parallel_ohms: 0.0,
            pullup_ohms: 4700.0,
            sensor_lag_seconds: None,
            heater_fault: HeaterFault::Normal,
            sensor_fault: SensorFault::Normal,
        }
    }
}

/// A heater driven and measured by the firmware's `[temperature control]` instance `config_name`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct HeaterDefinition {
    /// Peripheral id.
    pub peripheral_id: String,
    /// Display name (default empty).
    #[serde(default)]
    pub name: String,
    /// Link it is drawn on.
    #[serde(default)]
    pub attached_to: Option<LinkId>,
    /// `[temperature control]` instance and `simulation.ini [thermal]` prefix (`hotend`, `bed`).
    pub config_name: String,
    /// Role.
    pub kind: HeaterKind,
    /// Name in `Temp` records and `M105` (`T`, `B`).
    pub designator: String,
    /// For hot ends: the extruder tool it serves.
    #[serde(default)]
    pub tool_id: Option<u8>,
    /// Heater output.
    pub heater_pin: PinRef,
    /// `ADC1_n` thermistor channel.
    pub sensor_channel: PinRef,
    /// °C.
    pub max_temp_c: f64,
    /// Thermal model (required; `ThermalModelParameters::defaults_for` gives the builder's starting values).
    pub thermal: ThermalModelParameters,
}
