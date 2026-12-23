//! Temperature sensors of `TemperatureControl` (`Thermistor.cpp`, `TempSensor.h`): the thermistor with its beta
//! and Steinhart-Hart conversions in `float` like the firmware, the predefined tables, the M305 options and raw
//! dump, and the dummy sensor (any other `sensor` type) that always reads -1 °C.
use crate::cfg::{self, Keys};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Largest 16-bit ADC reading (`Adc::get_max_value`).
pub const ADC_MAX: u32 = 65_535;

/// M305 options (`TempSensor::sensor_options_t`, ordered by letter).
pub type Options = BTreeMap<char, f32>;

/// Beta presets: name, r1, r2, beta, r0, t0 (`predefined_thermistors_beta`, index order matters for M305 P).
const BETA_TABLE: [(&str, f32, f32, f32, f32, f32); 6] = [
    ("EPCOS100K", 0.0, 4700.0, 4066.0, 100_000.0, 25.0),
    ("RRRF100K", 0.0, 4700.0, 3960.0, 100_000.0, 25.0),
    ("RRRF10K", 680.0, 1600.0, 3964.0, 10_000.0, 25.0),
    ("Honeywell100K", 0.0, 4700.0, 3974.0, 100_000.0, 25.0),
    ("Semitec", 0.0, 4700.0, 4267.0, 100_000.0, 25.0),
    ("HT100K", 0.0, 4700.0, 3990.0, 100_000.0, 25.0),
];

/// Steinhart-Hart presets: name, r1, r2, c1, c2, c3 (`predefined_thermistors`).
#[allow(clippy::unreadable_literal, clippy::excessive_precision)]
const SH_TABLE: [(&str, f32, f32, f32, f32, f32); 6] = [
    ("EPCOS100K", 0.0, 4700.0, 0.000722378300319346, 0.000216301852054578, 9.2641025635702e-08),
    ("Vishay100K", 0.0, 4700.0, 0.0007022607370, 0.0002209155484, 7.101626461e-08),
    ("Honeywell100K", 0.0, 4700.0, 0.000596153185928425, 0.000231333192738335, 6.19534004306738e-08),
    ("Semitec", 0.0, 4700.0, 0.000811290160145459, 0.000211355789144265, 7.17614730463848e-08),
    ("Honeywell-QAD", 0.0, 4700.0, 0.000827339299500986, 0.000208786427208899, 8.05595282332277e-08),
    ("Semitec-104NT4", 0.0, 4700.0, 0.000797110609710217, 0.000213433144381270, 6.5338987554e-08),
];

/// `thermistors` console command text.
pub fn predefined_list() -> String {
    let mut text = String::from("S/H table\n");
    for (i, entry) in SH_TABLE.iter().enumerate() {
        let _ = writeln!(text, "{} - {}", i + 1, entry.0);
    }
    text.push_str("Beta table\n");
    for (i, entry) in BETA_TABLE.iter().enumerate() {
        let _ = writeln!(text, "{} - {}", i + 129, entry.0);
    }
    text
}

/// Host `Adc` channel name check: `ADC1_0` .. `ADC1_6` (letters case-insensitive).
pub fn adc_channel(name: &str) -> Option<u8> {
    let b = name.as_bytes();
    if b.len() != 6
        || !b[..3].eq_ignore_ascii_case(b"ADC")
        || b[3] != b'1'
        || b[4] != b'_'
        || !(b'0'..=b'6').contains(&b[5])
    {
        return None;
    }
    Some(b[5] - b'0')
}

/// A thermistor on an ADC channel.
#[derive(Debug, Clone)]
pub struct Thermistor {
    /// ADC channel name as configured (`Adc::to_string`).
    pub pin_name: String,
    /// ADC channel index 0..6.
    pub channel: u8,
    r0: f32,
    t0: f32,
    r1: f32,
    r2: f32,
    beta: f32,
    j: f32,
    k: f32,
    c1: f32,
    c2: f32,
    c3: f32,
    use_steinhart_hart: bool,
    /// Predefined table entry (1.. S/H, 0x81.. beta), 0 when none.
    number: u8,
    min_temp: f32,
    max_temp: f32,
}

/// The sensor of a control.
#[derive(Debug, Clone)]
pub enum Sensor {
    /// `sensor = thermistor` (default).
    Thermistor(Box<Thermistor>),
    /// `sensor = max31855`.
    Max31855(super::max31855::Max31855),
    /// Any other type: `TempSensor` reads -1 °C and has no options.
    Dummy,
}

/// `parse_number_list`: comma separated `strtof` values.
fn number_list(text: &str) -> Vec<f32> {
    text.split(',').map(cfg::strtof).collect()
}

/// `calculate_steinhart_hart_coefficients` (with its negative-c warning going to `log`); the firmware's names.
#[allow(clippy::many_single_char_names)]
fn sh_coefficients(t: &[f32], log: &mut Vec<String>) -> (f32, f32, f32) {
    let (l1, l2, l3) = (t[1].ln(), t[3].ln(), t[5].ln());
    let y1 = 1.0 / (t[0] + 273.15);
    let y2 = 1.0 / (t[2] + 273.15);
    let y3 = 1.0 / (t[4] + 273.15);
    let x = (y2 - y1) / (l2 - l1);
    let y = (y3 - y1) / (l3 - l1);
    let mut c = (y - x) / ((l3 - l2) * (l1 + l2 + l3));
    let b = x - c * (l1.powi(2) + l2.powi(2) + l1 * l2);
    let a = y1 - (b + l1.powi(2) * c) * l1;
    if c < 0.0 {
        log.push("WARNING: negative coefficient in calculate_steinhart_hart_coefficients. Something may be wrong with the measurements\n".into());
        c = -c;
    }
    (a, b, c)
}

impl Thermistor {
    /// `Thermistor::configure`; `None` (after the firmware's error line) when it fails. `taken` lists ADC
    /// channels already allocated (the host `Adc` refuses a second allocation).
    pub fn configure(keys: &Keys, default_adc: &str, taken: &[u8], log: &mut Vec<String>) -> Option<Self> {
        let mut t = Thermistor {
            pin_name: String::new(),
            channel: 0,
            r0: 100_000.0,
            t0: 25.0,
            r1: 0.0,
            r2: 4700.0,
            beta: 4066.0,
            j: 0.0,
            k: 0.0,
            c1: 0.0,
            c2: 0.0,
            c3: 0.0,
            use_steinhart_hart: false,
            number: 0,
            min_temp: 999.0,
            max_temp: 0.0,
        };
        let use_beta_table = cfg::boolean(keys, "use_beta_table", false);
        let name = cfg::string(keys, "thermistor", "");
        let mut found = false;
        if !name.is_empty() {
            if !use_beta_table {
                if let Some((i, e)) = SH_TABLE.iter().enumerate().find(|(_, e)| e.0 == name) {
                    (t.r1, t.r2, t.c1, t.c2, t.c3) = (e.1, e.2, e.3, e.4, e.5);
                    t.use_steinhart_hart = true;
                    t.number = (i + 1) as u8;
                    found = true;
                }
            }
            if !found {
                if let Some((i, e)) = BETA_TABLE.iter().enumerate().find(|(_, e)| e.0 == name) {
                    (t.r1, t.r2, t.beta, t.r0, t.t0) = (e.1, e.2, e.3, e.4, e.5);
                    t.use_steinhart_hart = false;
                    t.number = (i + 1) as u8 | 0x80;
                    found = true;
                }
            }
        }
        if !t.use_steinhart_hart {
            t.beta = cfg::float(keys, "beta", t.beta);
        }
        t.r0 = cfg::float(keys, "r0", t.r0);
        t.t0 = cfg::float(keys, "t0", t.t0);
        t.r1 = cfg::float(keys, "r1", t.r1);
        t.r2 = cfg::float(keys, "r2", t.r2);
        let adc = cfg::string(keys, "thermistor_pin", default_adc);
        if adc.is_empty() || adc == "nc" {
            log.push("ERROR: config-thermistor: no thermistor pin defined\n".into());
            return None;
        }
        let Some(channel) = adc_channel(&adc).filter(|c| !taken.contains(c)) else {
            log.push(format!("ERROR: config-thermistor: Thermistor ADC channel is invalid: {adc}\n"));
            return None;
        };
        t.channel = channel;
        t.pin_name = adc;
        let coef = cfg::string(keys, "coefficients", "");
        let rtc = cfg::string(keys, "rt_curve", "");
        if !rtc.is_empty() {
            let list = number_list(&rtc);
            if list.len() != 6 {
                log.push(
                    "ERROR: config-thermistor: Error in config need 6 numbers for Steinhart-Hart\n".into(),
                );
                return None;
            }
            (t.c1, t.c2, t.c3) = sh_coefficients(&list, log);
            t.use_steinhart_hart = true;
        } else if !coef.is_empty() {
            let list = number_list(&coef);
            if list.len() != 3 {
                log.push(
                    "ERROR: config-thermistor: Error in config need 3 Steinhart-Hart coefficients\n".into(),
                );
                return None;
            }
            (t.c1, t.c2, t.c3) = (list[0], list[1], list[2]);
            t.use_steinhart_hart = true;
        } else if !t.use_steinhart_hart {
            if !t.calc_jk(log) {
                return None;
            }
        } else if !found {
            log.push("ERROR: config-thermistor: Error in config need rt_curve, coefficients, beta or a valid predefined thermistor defined\n".into());
            return None;
        }
        Some(t)
    }

    fn calc_jk(&mut self, log: &mut Vec<String>) -> bool {
        if self.beta > 0.0 {
            self.j = 1.0 / self.beta;
            self.k = 1.0 / (self.t0 + 273.15);
            true
        } else {
            log.push("WARNING: beta cannot be 0\n".into());
            false
        }
    }

    fn resistance(&self, adc: u32) -> f32 {
        let mut r = self.r2 / ((ADC_MAX as f32 / adc as f32) - 1.0);
        if self.r1 > 0.0 {
            r = (self.r1 * r) / (self.r1 - r);
        }
        r
    }

    fn temperature_of_resistance(&self, r: f32) -> f32 {
        if self.use_steinhart_hart {
            let l = r.ln();
            (1.0 / (self.c1 + self.c2 * l + self.c3 * l.powi(3))) - 273.15
        } else {
            (1.0 / (self.k + (self.j * (r / self.r0).ln()))) - 273.15
        }
    }

    /// `adc_value_to_temperature` (16-bit reading).
    pub fn adc_to_temperature(&self, adc: u32) -> f32 {
        if adc >= ADC_MAX || adc == 0 {
            return f32::INFINITY;
        }
        let r = self.resistance(adc);
        if r > self.r0 * 8.0 {
            return f32::INFINITY;
        }
        self.temperature_of_resistance(r)
    }

    /// `get_temperature`: converts and tracks min/max for M305.
    pub fn read(&mut self, adc: u32) -> f32 {
        let t = self.adc_to_temperature(adc);
        if !t.is_infinite() {
            if t > self.max_temp {
                self.max_temp = t;
            }
            if t < self.min_temp {
                self.min_temp = t;
            }
        }
        t
    }

    /// `get_raw` (M305 without S): the raw dump lines; resets min/max.
    pub fn raw_text(&mut self, adc: u32) -> String {
        let r = if adc > 0 { self.resistance(adc) } else { f32::INFINITY };
        let v = 3.3_f32 * (adc as f32 / ADC_MAX as f32);
        let f = crate::cfmt::f;
        let mut text =
            format!("{}: adc= {adc}, resistance= {}, voltage= {}, errors: 0\n", self.pin_name, f(r), f(v));
        let t = if r.is_infinite() {
            f32::INFINITY
        } else {
            let t = self.temperature_of_resistance(r);
            let stats = format!(
                "{}, min= {}, max= {}, delta= {}\n",
                f(t),
                f(self.min_temp),
                f(self.max_temp),
                f(self.max_temp - self.min_temp)
            );
            if self.use_steinhart_hart {
                let _ = write!(
                    text,
                    "S/H c1= {:.12}, c2= {:.12}, c3= {:.12}\nS/H temp= {stats}",
                    f64::from(self.c1),
                    f64::from(self.c2),
                    f64::from(self.c3)
                );
            } else {
                text.push_str("beta temp= ");
                text.push_str(&stats);
            }
            t
        };
        if self.number != 0 {
            let (table, name) = if self.number & 0x80 == 0 {
                ("S/H", SH_TABLE[usize::from(self.number) - 1].0)
            } else {
                ("Beta", BETA_TABLE[usize::from(self.number & 0x7F) - 1].0)
            };
            let _ =
                writeln!(text, "Using predefined thermistor {} in {table} table: {name}", self.number & 0x7F);
        }
        self.min_temp = t;
        self.max_temp = t;
        text
    }

    /// `set_optional` (M305 S<tool> B/R/X/I/J/K/P).
    pub fn set_options(&mut self, options: &Options) -> bool {
        let (mut define_beta, mut change_beta, mut define_shh, mut predefined) = (false, false, 0u8, 0u8);
        for (&letter, &value) in options {
            match letter {
                'B' => (self.beta, define_beta) = (value, true),
                'R' => (self.r0, change_beta) = (value, true),
                'X' => (self.t0, change_beta) = (value, true),
                'I' => (self.c1, define_shh) = (value, define_shh + 1),
                'J' => (self.c2, define_shh) = (value, define_shh + 1),
                'K' => (self.c3, define_shh) = (value, define_shh + 1),
                'P' => predefined = (value.round() as i32) as u8,
                _ => {}
            }
        }
        let mut sink = Vec::new();
        if predefined != 0 {
            if define_beta || change_beta || define_shh != 0 {
                return false;
            }
            if predefined & 0x80 != 0 {
                let Some(e) = usize::from(predefined & 0x7F).checked_sub(1).and_then(|n| BETA_TABLE.get(n))
                else {
                    return false;
                };
                (self.beta, self.r0, self.t0, self.r1, self.r2) = (e.3, e.4, e.5, e.1, e.2);
                self.use_steinhart_hart = false;
                if !self.calc_jk(&mut sink) {
                    return false;
                }
            } else {
                let Some(e) = SH_TABLE.get(usize::from(predefined) - 1) else { return false };
                (self.c1, self.c2, self.c3, self.r1, self.r2) = (e.3, e.4, e.5, e.1, e.2);
                self.use_steinhart_hart = true;
            }
            self.number = predefined;
            return true;
        }
        let beta = define_beta || change_beta;
        let sh = self.use_steinhart_hart;
        if (sh && define_shh == 0 && !define_beta)
            || (!sh && define_shh > 0 && beta)
            || (!sh && !beta && define_shh != 3)
            || (sh && define_shh > 0 && beta)
        {
            return false;
        }
        if beta {
            if !self.calc_jk(&mut sink) {
                return false;
            }
            self.use_steinhart_hart = false;
            self.number = 0;
        } else if define_shh > 0 {
            self.use_steinhart_hart = true;
            self.number = 0;
        } else {
            return false;
        }
        true
    }

    /// `get_optional`.
    pub fn options(&self) -> Options {
        let mut options = Options::new();
        if self.number != 0 {
            options.insert('P', f32::from(self.number));
        } else if self.use_steinhart_hart {
            options.extend([('I', self.c1), ('J', self.c2), ('K', self.c3)]);
        } else {
            options.extend([('B', self.beta), ('X', self.t0), ('R', self.r0)]);
        }
        options
    }
}

impl Sensor {
    /// `get_temperature` from the channel's 16-bit reading.
    pub fn read(&mut self, adc: u32) -> f32 {
        match self {
            Sensor::Thermistor(t) => t.read(adc),
            Sensor::Max31855(m) => m.read(),
            Sensor::Dummy => -1.0,
        }
    }

    /// ADC channel (thermistors only).
    pub fn channel(&self) -> Option<u8> {
        match self {
            Sensor::Thermistor(t) => Some(t.channel),
            Sensor::Max31855(_) | Sensor::Dummy => None,
        }
    }

    /// `get_optional` (`None` when the sensor has none).
    pub fn options(&self) -> Option<Options> {
        match self {
            Sensor::Thermistor(t) => Some(t.options()),
            Sensor::Max31855(_) | Sensor::Dummy => None,
        }
    }

    /// `set_optional`.
    pub fn set_options(&mut self, options: &Options) -> bool {
        match self {
            Sensor::Thermistor(t) => t.set_options(options),
            Sensor::Max31855(_) | Sensor::Dummy => false,
        }
    }

    /// `get_raw` text.
    pub fn raw_text(&mut self, adc: u32) -> String {
        match self {
            Sensor::Thermistor(t) => t.raw_text(adc),
            Sensor::Max31855(_) => super::max31855::RAW_TEXT.to_owned(),
            Sensor::Dummy => String::new(),
        }
    }
}
