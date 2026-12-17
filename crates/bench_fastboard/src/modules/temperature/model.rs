//! The host build's synthetic thermal feedback (`firmware/shared/src/models/thermal_model.cpp`,
//! `firmware/shared/src/v2/thermal_config.cpp`, `thermal_runtime.cpp`): `[simulated thermal]` in `config.ini`
//! or `[thermal]` in `/sd/simulation.ini` bind a heater pin to an ADC channel; a first-order body (optionally a
//! lagged sensor stage) heats toward `ambient + full_power_rise` while the heater is on, and a beta thermistor
//! with a pull-up gives the 12-bit ADC reading the firmware's thermistor code converts.
//!
//! The host integrates the boolean pin level between its changes; the fast board integrates the heating
//! fraction (sigma-delta mean duty) between control ticks, which is the same first-order response without the
//! 2 kHz pin toggling.
use crate::cfg::{self, Cfg, Keys};
use crate::pins::PinSpec;

/// Heater fault injected by `sim-thermal fault`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaterFault {
    /// Heats when the pin is at its active level.
    Normal,
    /// Never heats.
    Disconnected,
    /// Always heats.
    StuckOn,
}

/// Sensor fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SensorFault {
    /// Model reading.
    Normal,
    /// ADC 4095.
    Disconnected,
    /// ADC 0.
    Shorted,
    /// Holds the last ADC value.
    Frozen,
}

const HEATER_FAULTS: [(&str, HeaterFault); 3] = [
    ("normal", HeaterFault::Normal),
    ("disconnected", HeaterFault::Disconnected),
    ("stuck_on", HeaterFault::StuckOn),
];
const SENSOR_FAULTS: [(&str, SensorFault); 4] = [
    ("normal", SensorFault::Normal),
    ("disconnected", SensorFault::Disconnected),
    ("shorted", SensorFault::Shorted),
    ("frozen", SensorFault::Frozen),
];

fn heater_name(fault: HeaterFault) -> &'static str {
    HEATER_FAULTS.iter().find(|(_, f)| *f == fault).map_or("invalid", |(n, _)| n)
}

fn sensor_name(fault: SensorFault) -> &'static str {
    SENSOR_FAULTS.iter().find(|(_, f)| *f == fault).map_or("invalid", |(n, _)| n)
}

/// One heater-to-sensor binding with its model parameters (all keys required except lag and faults).
#[derive(Debug, Clone, PartialEq)]
pub struct Binding {
    /// Firmware pin name of the heater, as written.
    pub heater_pin: String,
    /// `ADC1_0` .. `ADC1_6`, as written.
    pub sensor_channel: String,
    /// A high level heats.
    pub active_level: bool,
    /// `ambient_c`.
    pub ambient_c: f64,
    /// `time_constant_seconds`.
    pub tau_s: f64,
    /// `full_power_rise_c`.
    pub rise_c: f64,
    /// `initial_c`.
    pub initial_c: f64,
    /// `reference_ohms`.
    pub reference_ohms: f64,
    /// `reference_c`.
    pub reference_c: f64,
    /// `beta_kelvin`.
    pub beta: f64,
    /// `parallel_ohms` (0 = none).
    pub parallel_ohms: f64,
    /// `pullup_ohms`.
    pub pullup_ohms: f64,
    /// `sensor_lag_seconds`.
    pub lag_s: f64,
    /// `heater_fault`.
    pub heater_fault: HeaterFault,
    /// `sensor_fault`.
    pub sensor_fault: SensorFault,
}

impl Binding {
    /// `beta_thermistor_adc`: 12-bit reading of the sensor at `t` °C (`None` for invalid parameters).
    pub fn adc(&self, t: f64) -> Option<u16> {
        let ok = t.is_finite()
            && t > -273.15
            && self.reference_c.is_finite()
            && self.reference_c > -273.15
            && self.reference_ohms.is_finite()
            && self.reference_ohms > 0.0
            && self.beta.is_finite()
            && self.beta > 0.0
            && self.parallel_ohms.is_finite()
            && self.parallel_ohms >= 0.0
            && self.pullup_ohms.is_finite()
            && self.pullup_ohms > 0.0;
        if !ok {
            return None;
        }
        let mut log_r =
            self.reference_ohms.ln() + self.beta * (1.0 / (t + 273.15) - 1.0 / (self.reference_c + 273.15));
        if self.parallel_ohms > 0.0 {
            let log_parallel = self.parallel_ohms.ln();
            let difference = log_r - log_parallel;
            log_r = if difference > 0.0 {
                log_parallel - (-difference).exp().ln_1p()
            } else {
                log_r - difference.exp().ln_1p()
            };
        }
        let ratio = log_r - self.pullup_ohms.ln();
        let voltage =
            if ratio >= 0.0 { 1.0 / (1.0 + (-ratio).exp()) } else { ratio.exp() / (1.0 + ratio.exp()) };
        Some((voltage * 4095.0).round() as u16)
    }

    fn model_valid(&self) -> bool {
        self.ambient_c.is_finite()
            && self.tau_s.is_finite()
            && self.rise_c.is_finite()
            && self.initial_c.is_finite()
            && self.tau_s > 0.0
            && self.rise_c >= 0.0
            && self.lag_s.is_finite()
            && self.lag_s >= 0.0
            && self.adc(self.initial_c).is_some()
    }
}

const KEYS: [&str; 15] = [
    "heater_pin",
    "sensor_channel",
    "active_level",
    "ambient_c",
    "time_constant_seconds",
    "full_power_rise_c",
    "initial_c",
    "reference_ohms",
    "reference_c",
    "beta_kelvin",
    "parallel_ohms",
    "pullup_ohms",
    "sensor_lag_seconds",
    "heater_fault",
    "sensor_fault",
];

/// The thermal config's strict number parse (whole value, finite).
fn number(keys: &Keys, key: &str) -> Option<f64> {
    keys.get(key)
        .filter(|v| !v.is_empty() && !v.starts_with(char::is_whitespace))
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite())
}

/// `read_thermal_configuration` of `section`: `Ok(empty)` when the section is absent.
pub fn read_bindings(cfg: &Cfg, section: &str) -> Result<Vec<Binding>, String> {
    if !cfg.has_section(section) {
        return Ok(Vec::new());
    }
    let groups = cfg.sub_sections(section);
    if groups.is_empty() {
        return Err("simulated thermal section has no bindings".into());
    }
    for (key, _) in cfg.section(section) {
        let known = key
            .split_once('.')
            .is_some_and(|(g, k)| !g.is_empty() && groups.iter().any(|(n, _)| n == g) && KEYS.contains(&k));
        if !known {
            return Err(format!("unknown simulated thermal setting: {key}"));
        }
    }
    let mut out: Vec<Binding> = Vec::new();
    for (name, v) in &groups {
        if let Some(key) = v.keys().find(|k| !KEYS.contains(&k.as_str())) {
            return Err(format!("unknown simulated thermal setting: {name}.{key}"));
        }
        let pin = cfg::string(v, "heater_pin", "");
        let sensor = cfg::string(v, "sensor_channel", "");
        let active = v.get("active_level").map(String::as_str);
        if pin.is_empty() || sensor.is_empty() || !matches!(active, Some("true" | "false")) {
            return Err(format!("invalid simulated thermal binding: {name}"));
        }
        let spec = PinSpec::parse(&pin);
        let duplicate = out.iter().any(|b| {
            PinSpec::parse(&b.heater_pin).map(|s| s.index) == spec.map(|s| s.index)
                || b.sensor_channel == sensor
        });
        if spec.is_none()
            || !sensor.starts_with("ADC1_")
            || super::thermistor::adc_channel(&sensor).is_none()
            || duplicate
        {
            return Err(format!("invalid or duplicate thermal channel: {name}"));
        }
        let lag_s = if v.contains_key("sensor_lag_seconds") {
            number(v, "sensor_lag_seconds").ok_or_else(|| format!("invalid thermal sensor lag: {name}"))?
        } else {
            0.0
        };
        let heater_fault = match v.get("heater_fault") {
            None => HeaterFault::Normal,
            Some(f) => HEATER_FAULTS
                .iter()
                .find(|(n, _)| n == f)
                .map(|(_, f)| *f)
                .ok_or_else(|| format!("unknown thermal heater fault: {name}"))?,
        };
        let sensor_fault = match v.get("sensor_fault") {
            None => SensorFault::Normal,
            Some(f) => SENSOR_FAULTS
                .iter()
                .find(|(n, _)| n == f)
                .map(|(_, f)| *f)
                .ok_or_else(|| format!("unknown thermal sensor fault: {name}"))?,
        };
        let bad = || format!("invalid simulated thermal parameters: {name}");
        let n = |key: &str| number(v, key).ok_or_else(bad);
        let binding = Binding {
            heater_pin: pin,
            sensor_channel: sensor,
            active_level: active == Some("true"),
            ambient_c: n("ambient_c")?,
            tau_s: n("time_constant_seconds")?,
            rise_c: n("full_power_rise_c")?,
            initial_c: n("initial_c")?,
            reference_ohms: n("reference_ohms")?,
            reference_c: n("reference_c")?,
            beta: n("beta_kelvin")?,
            parallel_ohms: n("parallel_ohms")?,
            pullup_ohms: n("pullup_ohms")?,
            lag_s,
            heater_fault,
            sensor_fault,
        };
        if !binding.model_valid() {
            return Err(bad());
        }
        out.push(binding);
    }
    Ok(out)
}

/// `validate_thermal_bindings`: every enabled control is a thermistor with explicit, unique heater and ADC pins
/// and each matches exactly one binding.
pub fn validate(cfg: &Cfg, bindings: &[Binding]) -> Result<(), String> {
    let mut expected: Vec<(u8, String)> = Vec::new();
    for (name, keys) in cfg.sub_sections("temperature control") {
        if !cfg::boolean(&keys, "enable", false) {
            continue;
        }
        if cfg::string(&keys, "sensor", "thermistor") != "thermistor" {
            return Err(format!("synthetic thermal feedback supports analog thermistors only: {name}"));
        }
        let heater = PinSpec::parse(&cfg::string(&keys, "heater_pin", ""));
        let sensor = cfg::string(&keys, "thermistor_pin", "");
        let entry = heater.map(|h| (h.index, sensor.clone()));
        let valid = sensor.starts_with("ADC1_") && super::thermistor::adc_channel(&sensor).is_some();
        match entry {
            Some(entry) if valid && !expected.contains(&entry) => expected.push(entry),
            _ => return Err(format!("thermal model requires unique explicit heater and ADC pins: {name}")),
        }
    }
    for binding in bindings {
        let key = PinSpec::parse(&binding.heater_pin).map(|s| (s.index, binding.sensor_channel.clone()));
        match key.and_then(|k| expected.iter().position(|e| *e == k)) {
            Some(at) => {
                expected.remove(at);
            }
            None => return Err("thermal model does not match an enabled firmware heater and sensor".into()),
        }
    }
    if expected.is_empty() {
        Ok(())
    } else {
        Err("thermal model lacks an enabled firmware heater binding".into())
    }
}

/// One running channel (`ThermalRuntime::Channel` plus `ThermalFeedback`).
#[derive(Debug, Clone)]
pub struct Channel {
    /// Configuration.
    pub binding: Binding,
    /// Heater pin index.
    pub pin: u8,
    /// ADC channel index.
    pub sensor: u8,
    /// Body temperature, °C.
    pub body_c: f64,
    /// Sensor stage temperature, °C.
    pub sensor_c: f64,
    /// Fraction of time the heater pin is electrically high since `last_s`.
    pub high: f64,
    /// Simulated time of the last advance, s.
    pub last_s: f64,
    /// Last 12-bit ADC value.
    pub adc: u16,
    /// Electrical heater pin level last observed.
    pub level: bool,
    /// Level changes observed.
    pub transitions: u64,
}

impl Channel {
    /// Starts a channel at `initial_c`.
    pub fn new(binding: Binding, pin: u8, sensor: u8, now_s: f64) -> Option<Self> {
        let adc = binding.adc(binding.initial_c)?;
        let t = binding.initial_c;
        Some(Self {
            binding,
            pin,
            sensor,
            body_c: t,
            sensor_c: t,
            high: 0.0,
            last_s: now_s,
            adc,
            level: false,
            transitions: 0,
        })
    }

    /// Fraction of time the body heats for a given electrical-high fraction (`heating()` with faults).
    pub fn heating_for(&self, high: f64) -> f64 {
        match self.binding.heater_fault {
            HeaterFault::StuckOn => 1.0,
            HeaterFault::Disconnected => 0.0,
            HeaterFault::Normal if self.binding.active_level => high,
            HeaterFault::Normal => 1.0 - high,
        }
    }

    /// `ThermalFeedback::advance` to `now_s` with the current heating fraction, then the sensor faults; `false`
    /// when the numeric state became unhealthy.
    pub fn advance(&mut self, now_s: f64) -> bool {
        let b = &self.binding;
        let dt = now_s - self.last_s;
        if !dt.is_finite() || dt < 0.0 {
            return false;
        }
        let target = b.ambient_c + b.rise_c * self.heating_for(self.high);
        let fraction = -(-dt / b.tau_s).exp_m1();
        let body = self.body_c * (1.0 - fraction) + target * fraction;
        let mut sensor = body;
        if b.lag_s > 0.0 {
            let (tb, ts) = (b.tau_s, b.lag_s);
            let body_decay = (-dt / tb).exp();
            let sensor_decay = (-dt / ts).exp();
            #[allow(clippy::float_cmp)]
            let coupling = if tb == ts {
                (dt / tb) * body_decay
            } else if tb > ts {
                tb / (tb - ts) * body_decay * -(-dt * ((tb - ts) / ts / tb)).exp_m1()
            } else {
                tb / (ts - tb) * sensor_decay * -(-dt * ((ts - tb) / tb / ts)).exp_m1()
            };
            sensor = target + (self.sensor_c - target) * sensor_decay + (self.body_c - target) * coupling;
        }
        if !body.is_finite() || !sensor.is_finite() {
            return false;
        }
        let Some(adc) = b.adc(sensor) else { return false };
        self.body_c = body;
        self.sensor_c = sensor;
        self.last_s = now_s;
        self.adc = match b.sensor_fault {
            SensorFault::Normal => adc,
            SensorFault::Disconnected => 4095,
            SensorFault::Shorted => 0,
            SensorFault::Frozen => self.adc,
        };
        true
    }

    /// Records the electrical pin level (transition counter) and its high fraction from now on.
    pub fn set_output(&mut self, level: bool, high: f64) {
        if level != self.level {
            self.transitions = self.transitions.saturating_add(1);
            self.level = level;
        }
        self.high = high;
    }

    fn json(&self) -> String {
        let g = |v: f64| crate::cfmt::g_precision(v, 17);
        format!(
            "{{\"sensor_channel\":\"{}\",\"temperature_c\":{},\"sensor_temperature_c\":{},\"adc\":{},\"output_level\":{},\"transitions\":{},\"heater_fault\":\"{}\",\"sensor_fault\":\"{}\"}}",
            self.binding.sensor_channel,
            g(self.body_c),
            g(self.sensor_c),
            self.adc,
            self.level,
            self.transitions,
            heater_name(self.binding.heater_fault),
            sensor_name(self.binding.sensor_fault)
        )
    }
}

/// The running model.
#[derive(Debug, Clone)]
pub struct Runtime {
    /// Channels in binding order (record channel index).
    pub channels: Vec<Channel>,
    /// Numeric state is healthy.
    pub healthy: bool,
    /// The unhealthy error was printed.
    pub fault_reported: bool,
}

/// The rejection line of `sim-thermal`.
pub const REJECTED: &str =
    "{\"synthetic\":true,\"ok\":false,\"error\":\"invalid thermal command or unbound sensor\"}\n";

impl Runtime {
    /// Advances every channel to `now_s`.
    pub fn advance(&mut self, now_s: f64) -> bool {
        if !self.healthy {
            return false;
        }
        for channel in &mut self.channels {
            if !channel.advance(now_s) {
                self.healthy = false;
                return false;
            }
        }
        true
    }

    /// 12-bit ADC value of a bound sensor channel.
    pub fn adc_of(&self, sensor: u8) -> Option<u16> {
        self.channels.iter().find(|c| c.sensor == sensor).map(|c| c.adc)
    }

    /// `sim-thermal status` / `sim-thermal fault <sensor> <heater_fault> <sensor_fault>` (already advanced to
    /// `now_s` by the caller for status).
    pub fn command(&mut self, args: &str, now_s: f64) -> String {
        let words: Vec<&str> = args.split_whitespace().collect();
        match words.as_slice() {
            ["status"] => {}
            ["fault", sensor, heater, sensing] => {
                let heater = HEATER_FAULTS.iter().find(|(n, _)| n == heater).map(|(_, f)| *f);
                let sensing = SENSOR_FAULTS.iter().find(|(n, _)| n == sensing).map(|(_, f)| *f);
                let (Some(heater), Some(sensing)) = (heater, sensing) else { return REJECTED.into() };
                if !self.healthy {
                    return REJECTED.into();
                }
                let Some(channel) = self.channels.iter_mut().find(|c| c.binding.sensor_channel == *sensor)
                else {
                    return REJECTED.into();
                };
                if !channel.advance(now_s) {
                    self.healthy = false;
                    return REJECTED.into();
                }
                channel.binding.heater_fault = heater;
                channel.binding.sensor_fault = sensing;
                if !channel.advance(now_s) {
                    self.healthy = false;
                }
            }
            _ => return REJECTED.into(),
        }
        if self.healthy {
            self.advance(now_s);
        }
        let channels: Vec<String> = self.channels.iter().map(Channel::json).collect();
        format!(
            "{{\"synthetic\":true,\"ok\":{0},\"healthy\":{0},\"channels\":[{1}]}}\n",
            self.healthy,
            channels.join(",")
        )
    }
}
