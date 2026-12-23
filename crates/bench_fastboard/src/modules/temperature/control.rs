//! One `[temperature control.<name>]` (`TemperatureControl.cpp`): configuration with the Prime defaults, the
//! sigma-delta heater output, the 20 Hz sensor tick with PID or bang-bang control, `set_desired_temperature` and
//! the 1 Hz runaway check with its exact messages.
use super::max31855::Max31855;
use super::thermistor::{Sensor, Thermistor};
use crate::cfg::{self, Keys};
use crate::pins::PinSpec;

/// `UNDEFINED` target.
pub const UNDEFINED: f32 = -1.0;

/// `SigmaDeltaPwm` state: `_pwm = -1` (plain level) or a modulation value 0..=_max.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drive {
    /// `set(bool)`: the pin holds this logical level.
    Level(bool),
    /// `pwm(n)`: sigma-delta at n/256 (0 off, 255 fully on).
    Pwm(i32),
}

impl Drive {
    /// Logical pin level the fast board shows (on while any modulation is applied).
    pub fn level(self) -> bool {
        match self {
            Drive::Level(v) => v,
            Drive::Pwm(n) => n > 0,
        }
    }
}

/// The heater output of a non-readonly control.
#[derive(Debug, Clone)]
pub struct Heater {
    /// Pin.
    pub spec: PinSpec,
    /// `_max` (0..=255).
    pub max: i32,
    /// Current state.
    pub drive: Drive,
    /// Sigma-delta state and pin level as the firmware drives it (thermal model timing).
    pub sd: super::sigma::SdState,
}

impl Heater {
    /// `pwm(n)`.
    fn pwm(&mut self, n: i32) {
        self.drive = Drive::Pwm(n.clamp(0, self.max));
    }

    /// `max_pwm(n)`: also re-clamps `_pwm` (a plain level becomes modulation 0, as in the firmware).
    pub fn set_max(&mut self, n: i32) {
        self.max = n.clamp(0, 255);
        let current = match self.drive {
            Drive::Level(_) => -1,
            Drive::Pwm(p) => p,
        };
        self.drive = Drive::Pwm(current.clamp(0, self.max));
    }
}

/// Runaway state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runaway {
    /// No target.
    NotHeating,
    /// Waiting to reach a higher target.
    HeatingUp,
    /// Waiting to reach a lower target.
    CoolingDown,
    /// Holding the target.
    Reached,
}

/// Outcome of a runaway check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// Text printed to the USB/UART consoles.
    pub text: String,
}

/// One temperature control.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone)]
pub struct Control {
    /// Instance name.
    pub name: String,
    /// `designator`.
    pub designator: String,
    /// `tool_id` (`uint8_t`).
    pub tool_id: u8,
    /// `set_m_code`.
    pub set_m_code: u16,
    /// `set_and_wait_m_code`.
    pub set_and_wait_m_code: u16,
    /// `get_m_code`.
    pub get_m_code: u16,
    /// Sensor tick period, µs.
    pub period_us: u64,
    /// Next sensor tick, µs.
    pub next_read_us: u64,
    /// `PIDdt`.
    pub dt: f32,
    runaway_range: u8,
    runaway_heating_timeout: u16,
    runaway_cooling_timeout: u16,
    runaway_error_range: f32,
    runaway_timer: u16,
    runaway: Runaway,
    /// `max_temp`.
    pub max_temp: f32,
    min_temp: f32,
    preset1: f32,
    preset2: f32,
    /// `None` when readonly.
    pub heater: Option<Heater>,
    /// Sensor.
    pub sensor: Sensor,
    /// `use_bangbang`.
    pub bang_bang: bool,
    hysteresis: f32,
    windup: bool,
    /// `p_factor`.
    pub p: f32,
    /// `i_factor` (stored times dt).
    pub i: f32,
    /// `d_factor` (stored over dt).
    pub d: f32,
    /// `ponm`.
    pub ponm: bool,
    /// `i_max`.
    pub i_max: f32,
    i_term: f32,
    last_input: f32,
    /// `last_reading` (what M105 shows).
    pub last_reading: f32,
    /// `o`.
    pub o: i32,
    /// `target_temperature`.
    pub target: f32,
    temp_violated: bool,
    /// Selected tool (always for ids >= 250 once used).
    pub active: bool,
    /// M305 changed the sensor settings.
    pub sensor_settings: bool,
}

/// The firmware's `if (v > max) v = max; else if (v < min) v = min;` (max wins when min > max).
fn limit(v: f32, min: f32, max: f32) -> f32 {
    if v > max {
        max
    } else if v < min {
        min
    } else {
        v
    }
}

/// Prime board defaults: heater, ADC, designator, tool id.
fn defaults(name: &str) -> (&'static str, &'static str, &'static str, i64) {
    match name {
        "hotend" => ("PE0", "ADC1_1", "T", 0),
        "hotend2" => ("PB8", "ADC1_2", "T2", 1),
        "bed" => ("PE3", "ADC1_3", "B", 254),
        "board" => ("nc", "ADC1_0", "P", 253),
        _ => ("nc", "", "?", 255),
    }
}

impl Control {
    /// `TemperatureControl::configure`. `allocated(index)` tells whether a pin is already taken; `spi` is the
    /// channel of the shared MAX31855 bus once one sensor set it up; `adcs` lists
    /// ADC channels already used. `None` when the sensor fails (the caller prints the failure line).
    pub fn configure(
        name: &str,
        keys: &Keys,
        allocated: &dyn Fn(u8) -> bool,
        adcs: &[u8],
        spi: &mut Option<i64>,
        log: &mut Vec<String>,
    ) -> Option<Self> {
        let (def_heater, def_adc, def_desig, def_id) = defaults(name);
        let tool_id = cfg::int(keys, "tool_id", def_id) as u8;
        let hotend = tool_id < 100;
        let rps = cfg::int(keys, "readings_per_second", 20) as f32;
        let runaway_range = cfg::int(keys, "runaway_range", 20) as u8;
        let heating_timeout = cfg::int(keys, "runaway_heating_timeout", 300) as u16;
        let hp = cfg::string(keys, "heater_pin", def_heater);
        let heater = if hp != "nc" && !hp.is_empty() {
            let spec = PinSpec::parse(&hp).filter(|s| !allocated(s.index));
            if spec.is_none() {
                log.push(format!("ERROR: SigmaDeltaPwm: ERROR invalid pin {hp}\n"));
                log.push(format!("ERROR: configure-temperature: {name} heater pin is invalid {hp}\n"));
            }
            spec.map(|spec| Heater {
                spec,
                max: 255,
                drive: Drive::Level(false),
                sd: super::sigma::SdState::default(),
            })
        } else {
            None
        };
        let sensor_type = cfg::string(keys, "sensor", "thermistor");
        let sensor = match sensor_type.as_str() {
            "thermistor" => {
                let Some(t) = Thermistor::configure(keys, def_adc, adcs, log) else {
                    log.push(format!(
                        "ERROR: configure-temperature: {name} sensor {sensor_type} failed to configure\n"
                    ));
                    return None;
                };
                Sensor::Thermistor(Box::new(t))
            }
            "max31855" => {
                let Some(m) = Max31855::configure(keys, allocated, spi, log) else {
                    log.push(format!(
                        "ERROR: configure-temperature: {name} sensor {sensor_type} failed to configure\n"
                    ));
                    return None;
                };
                Sensor::Max31855(m)
            }
            _ => Sensor::Dummy,
        };
        let dt = (1.0 / f64::from(rps)) as f32;
        let mut c = Control {
            name: name.to_owned(),
            designator: cfg::string(keys, "designator", def_desig),
            tool_id,
            set_m_code: cfg::int(keys, "set_m_code", if hotend { 104 } else { 140 }) as u16,
            set_and_wait_m_code: cfg::int(keys, "set_and_wait_m_code", if hotend { 109 } else { 190 }) as u16,
            get_m_code: cfg::int(keys, "get_m_code", 105) as u16,
            period_us: if rps > 0.0 { (1e6 / f64::from(rps)).round().max(1.0) as u64 } else { u64::MAX },
            next_read_us: 0,
            dt,
            runaway_range,
            runaway_heating_timeout: heating_timeout,
            runaway_cooling_timeout: cfg::int(keys, "runaway_cooling_timeout", i64::from(heating_timeout))
                as u16,
            runaway_error_range: cfg::float(keys, "runaway_error_range", 1.0),
            runaway_timer: 0,
            runaway: Runaway::NotHeating,
            max_temp: cfg::float(keys, "max_temp", 300.0),
            min_temp: cfg::float(keys, "min_temp", 0.0),
            preset1: cfg::float(keys, "preset1", 0.0),
            preset2: cfg::float(keys, "preset2", 0.0),
            heater,
            sensor,
            bang_bang: false,
            hysteresis: 2.0,
            windup: false,
            p: 0.0,
            i: 0.0,
            d: 0.0,
            ponm: cfg::boolean(keys, "use_ponm", false),
            i_max: 0.0,
            i_term: 0.0,
            last_input: -1.0,
            last_reading: 0.0,
            o: 0,
            target: UNDEFINED,
            temp_violated: false,
            active: false,
            sensor_settings: false,
        };
        c.next_read_us = c.period_us;
        if let Some(heater) = c.heater.as_mut() {
            c.bang_bang = cfg::boolean(keys, "bang_bang", false);
            c.hysteresis = cfg::float(keys, "hysteresis", 2.0);
            c.windup = cfg::boolean(keys, "windup", false);
            heater.set_max(cfg::float(keys, "max_pwm", 255.0) as i32);
            heater.drive = Drive::Level(false);
            if c.runaway_range == 0 {
                log.push(format!("WARNING: configure-temperature: {name} runaway range failsafe is disabled. This is potentially DANGEROUS\n"));
                if c.runaway_heating_timeout == 0 || c.runaway_cooling_timeout == 0 {
                    log.push(format!(
                        "WARNING: configure-temperature: {name} runaway timeout failsafe for heating and/or cooling is disabled. This is potentially DANGEROUS\n"
                    ));
                }
            }
        }
        c.set_p(cfg::float(keys, "p_factor", 10.0));
        c.set_i(cfg::float(keys, "i_factor", 0.3));
        c.set_d(cfg::float(keys, "d_factor", 200.0));
        if let Some(heater) = &c.heater {
            c.i_max = cfg::float(keys, "i_max", heater.max as f32);
        }
        Some(c)
    }

    /// No heater: only M6, M105 and M305 are handled.
    pub fn readonly(&self) -> bool {
        self.heater.is_none()
    }

    /// `setPIDp`.
    pub fn set_p(&mut self, p: f32) {
        self.p = p;
    }

    /// `setPIDi`.
    pub fn set_i(&mut self, i: f32) {
        self.i = i * self.dt;
    }

    /// `setPIDd`.
    pub fn set_d(&mut self, d: f32) {
        self.d = d / self.dt;
    }

    /// `heater_pin->max_pwm()` (0 when readonly).
    pub fn max_pwm(&self) -> i32 {
        self.heater.as_ref().map_or(0, |h| h.max)
    }

    /// `heater_pin->set(false)` with `o = 0`.
    pub fn heater_off(&mut self) {
        self.o = 0;
        if let Some(h) = self.heater.as_mut() {
            h.drive = Drive::Level(false);
        }
    }

    /// `set_desired_temperature`.
    #[allow(clippy::float_cmp)]
    pub fn set_desired(&mut self, desired: f32) {
        let mut desired = desired.min(self.max_temp);
        if desired == 1.0 {
            desired = self.preset1;
        } else if desired == 2.0 {
            desired = self.preset2;
        }
        let last = self.target;
        self.target = desired;
        if desired <= 0.0 {
            self.heater_off();
        } else if last <= 0.0 {
            self.last_input = self.last_reading;
            self.i_term = limit(self.o as f32, 0.0, self.i_max);
        }
        self.runaway = Runaway::NotHeating;
    }

    /// `thermistor_read_tick` with the channel's 16-bit ADC reading.
    pub fn read_tick(&mut self, adc: u32) {
        let t = self.sensor.read(adc);
        if !self.readonly() && self.target > 2.0 {
            if t.is_infinite() || t < self.min_temp || t > self.max_temp {
                self.target = UNDEFINED;
                self.heater_off();
                self.temp_violated = true;
            } else {
                self.pid(t);
            }
        }
        self.last_reading = t;
    }

    fn pid(&mut self, t: f32) {
        let Some(heater) = self.heater.as_mut() else { return };
        let max = heater.max;
        if self.bang_bang {
            if t > self.target + self.hysteresis && self.o > 0 {
                heater.drive = Drive::Level(false);
                self.o = 0;
            } else if t < self.target - self.hysteresis && self.o <= 0 {
                if max >= 255 {
                    heater.drive = Drive::Level(true);
                    self.o = 255;
                } else {
                    heater.pwm(max);
                    self.o = max;
                }
            }
            return;
        }
        if self.ponm {
            let error = self.target - t;
            let d_input = t - self.last_input;
            self.i_term += self.i * error;
            self.i_term -= self.p * d_input;
            self.i_term = limit(self.i_term, 0.0, max as f32);
            let output = limit(self.i_term - self.d * d_input, 0.0, max as f32);
            self.o = output as i32;
            heater.pwm(output as i32);
            self.last_input = t;
        } else {
            let error = self.target - t;
            let new_i = limit(self.i_term + error * self.i, 0.0, self.i_max);
            if !self.windup {
                self.i_term = new_i;
            }
            let d = t - self.last_input;
            self.o = (self.p * error + new_i - self.d * d) as i32;
            if self.o >= max {
                self.o = max;
            } else if self.o < 0 {
                self.o = 0;
            } else if self.windup {
                self.i_term = new_i;
            }
            heater.pwm(self.o);
            self.last_input = t;
        }
    }

    /// `check_runaway` (1 Hz; the caller skips it while halted). `Some` when the board must halt.
    pub fn check_runaway(&mut self) -> Option<Fault> {
        if self.temp_violated {
            self.temp_violated = false;
            return Some(Fault {
                text: format!(
                    "ERROR: MINTEMP or MAXTEMP triggered on {}. Check your temperature sensors!\nHALT asserted - reset or M999 required\n",
                    self.designator
                ),
            });
        }
        if self.runaway_heating_timeout == 0 && self.runaway_range == 0 {
            return None;
        }
        if self.target <= 0.0 {
            self.runaway = Runaway::NotHeating;
            return None;
        }
        let current = self.last_reading;
        if current.is_infinite() {
            return None;
        }
        match self.runaway {
            Runaway::NotHeating => {
                self.runaway = if self.target >= current || self.runaway_cooling_timeout == 0 {
                    Runaway::HeatingUp
                } else {
                    Runaway::CoolingDown
                };
                self.runaway_timer = 0;
            }
            Runaway::HeatingUp | Runaway::CoolingDown => {
                let heating = self.runaway == Runaway::HeatingUp;
                if (heating && current >= self.target - self.runaway_error_range)
                    || (!heating && current <= self.target + self.runaway_error_range)
                {
                    self.runaway = Runaway::Reached;
                    self.runaway_timer = 0;
                } else {
                    let limit =
                        if heating { self.runaway_heating_timeout } else { self.runaway_cooling_timeout };
                    if limit > 0 {
                        self.runaway_timer = self.runaway_timer.wrapping_add(1);
                        if self.runaway_timer > limit {
                            self.runaway = Runaway::NotHeating;
                            self.runaway_timer = 0;
                            return Some(Fault {
                                text: format!(
                                    "ERROR: Temperature took too long to be reached on {}, HALT asserted, TURN POWER OFF IMMEDIATELY - reset or M999 required\n",
                                    self.designator
                                ),
                            });
                        }
                    }
                }
            }
            Runaway::Reached => {
                if self.runaway_range != 0 {
                    let delta = current - self.target;
                    if delta.abs() > f32::from(self.runaway_range) {
                        let timer = self.runaway_timer;
                        self.runaway_timer = self.runaway_timer.wrapping_add(1);
                        if timer >= 5 {
                            self.runaway = Runaway::NotHeating;
                            self.runaway_timer = 0;
                            return Some(Fault {
                                text: format!(
                                    "ERROR: Temperature runaway on {} (delta temp {}), HALT asserted, TURN POWER OFF IMMEDIATELY - reset or M999 required\nWARNING: All mosfets have been turned off until HALT is cleared\n",
                                    self.designator,
                                    crate::cfmt::f(delta)
                                ),
                            });
                        }
                    } else {
                        self.runaway_timer = 0;
                    }
                }
            }
        }
        None
    }

    /// `on_halt(true)`.
    pub fn on_halt(&mut self) {
        if self.readonly() {
            return;
        }
        self.heater_off();
        self.target = UNDEFINED;
    }
}
