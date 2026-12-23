//! Temperature controls (`TemperatureControl.cpp`: PID, bang-bang, runaway) and the host build's synthetic
//! thermal feedback (`[simulated thermal]` / `simulation.ini`), on simulated time.
//!
//! Each control reads its sensor at `readings_per_second` (20 Hz), runs PID or bang-bang and drives its heater
//! pin as a sigma-delta output; runaway checks run at 1 Hz; Temp records go out every 33 ms when a bound
//! channel's temperature or heater level changed, like `firmware/host/v2_bench_stream.cpp`. Without a thermal
//! binding a thermistor reads the host's constant ADC value (3900 of 4095, about 25 °C on a 100k thermistor) and
//! heating never changes it, as in exact mode.
//!
//! The thermal model sees the firmware's real 2 kHz sigma-delta output and reads stale ADC values the way the
//! host build does (`sigma`). Deliberate difference: the heater pin is *reported* to the bench as on while any
//! modulation is applied, instead of 2000 pin records a second.
use std::fmt::Write as _;

use super::Handled;
use crate::cfg::{self, Cfg};
use crate::engine::io::Io;
use crate::engine::{Board, Ctx, Reply};
use crate::gcode::Gcode;

mod autopid;
mod control;
mod gcode;
mod max31855;
pub use gcode::f31;
mod model;
mod sigma;
#[cfg(test)]
mod tests;
mod thermistor;

use control::Control;

/// ADC value (12 bit) every unbound channel reads in the host build (`SIM.adc_value`).
const DEFAULT_ADC: u16 = 3900;
/// Temp record sampling period (`sample_ms`).
const SAMPLE_US: u64 = 33_000;
/// Runaway check period (SlowTicker 1 Hz).
const RUNAWAY_US: u64 = 1_000_000;

/// All temperature controls and the thermal model.
pub struct Temperatures {
    controls: Vec<Control>,
    model: Option<model::Runtime>,
    reported: Vec<Option<(i32, bool)>>,
    next_runaway_us: u64,
    next_sample_us: u64,
    /// Sigma-delta ticks and ADC refreshes are replayed up to here (`sigma`).
    synced_us: u64,
}

/// 16-bit HAL reading of a 12-bit value (`Adc::read`).
fn adc16(value: u16) -> u32 {
    u32::from(value.min(4095)) * 65_535 / 4095
}

fn is_allocated(io: &Io, index: u8) -> bool {
    io.pins.declared().any(|(i, _)| i == index)
}

fn is_output(io: &Io, index: u8) -> bool {
    io.pins.declared().any(|(i, d)| i == index && d == crate::pins::PinDirection::Output)
}

impl Temperatures {
    /// Suspend (`Player::suspend_part2`): the target of every control that is heating (`target > 0`), each then
    /// set to 0 (`request("set_temperature", 0)`), in control order.
    pub fn suspend_heaters(&mut self, io: &mut Io) -> Vec<(usize, f32)> {
        let saved: Vec<(usize, f32)> = self
            .controls
            .iter()
            .enumerate()
            .filter(|(_, c)| c.target > 0.0)
            .map(|(i, c)| (i, c.target))
            .collect();
        for (i, _) in &saved {
            self.change(*i, io, |c| c.set_desired(0.0));
        }
        saved
    }

    /// `request("set_temperature", t)` of one control (resume).
    pub fn set_target(&mut self, index: usize, io: &mut Io, target: f32) {
        if index < self.controls.len() {
            self.change(index, io, |c| c.set_desired(target));
        }
    }

    /// `request("get_current_temperature")`: designator, reading, target (0 when off) and output.
    pub fn current(&self, index: usize) -> Option<(String, f32, f32, i32)> {
        self.controls.get(index).map(|c| (c.designator.clone(), c.last_reading, c.target.max(0.0), c.o))
    }

    /// The host thermal model runs (it registers `sim-thermal`).
    pub fn has_model(&self) -> bool {
        self.model.is_some()
    }

    /// Instance names, ascending (`modules`).
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.controls.iter().map(|c| c.name.clone()).collect();
        names.sort();
        names
    }

    /// From `[temperature control]` and `[simulated thermal]` in `config.ini`, then `/sd/simulation.ini`
    /// `[thermal]` (working directory = SD root).
    pub fn configure(cfg: &Cfg, io: &mut Io, log: &mut Vec<String>) -> Self {
        let mut t = Self {
            controls: Vec::new(),
            model: None,
            reported: Vec::new(),
            next_runaway_us: RUNAWAY_US,
            next_sample_us: SAMPLE_US,
            synced_us: 0,
        };
        t.load_controls(cfg, io, log);
        let legacy = model::read_bindings(cfg, "simulated thermal");
        match legacy {
            Err(e) => log.push(format!("ERROR: {e}\n")),
            Ok(bindings) if !bindings.is_empty() => match model::validate(cfg, &bindings) {
                Err(e) => log.push(format!("ERROR: {e}\n")),
                Ok(()) if t.start_model(bindings.clone(), io) => {
                    log.push(format!("INFO: synthetic thermal feedback enabled for {} channel(s)\n", bindings.len()));
                }
                Ok(()) => log.push("ERROR: failed to initialize synthetic thermal feedback; check pins and sensor channels\n".into()),
            },
            Ok(_) => {}
        }
        match std::fs::read("simulation.ini") {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                log.push("INFO: no simulation.ini; no synthetic heaters\n".into());
            }
            Err(e) => log.push(format!(
                "ERROR: simulation.ini cannot be opened (error {})\n",
                e.raw_os_error().unwrap_or(0)
            )),
            Ok(bytes) => t.load_simulation_ini(cfg, &Cfg::parse(&bytes), io, log),
        }
        t
    }

    /// `TemperatureControl::load_controls`.
    fn load_controls(&mut self, cfg: &Cfg, io: &mut Io, log: &mut Vec<String>) {
        let sections = cfg.sub_sections("temperature control");
        if sections.is_empty() {
            log.push("INFO: configure-temperature control: no section found\n".into());
            return;
        }
        let mut count = 0u8;
        let mut spi = None;
        for (name, keys) in sections {
            if !cfg::boolean(&keys, "enable", false) {
                continue;
            }
            let adcs: Vec<u8> = self.controls.iter().filter_map(|c| c.sensor.channel()).collect();
            let allocated = |index: u8| is_allocated(io, index);
            match Control::configure(&name, &keys, &allocated, &adcs, &mut spi, log) {
                Some(mut c) => {
                    if c.tool_id == 0 {
                        c.active = true;
                    }
                    if c.tool_id == 255 {
                        c.tool_id = 253u8.wrapping_sub(count);
                        c.active = true;
                    }
                    if let Some(h) = &c.heater {
                        io.pins.add_output(h.spec.index, h.spec.inverted);
                    }
                    if let thermistor::Sensor::Max31855(m) = &c.sensor {
                        io.pins.add_output(m.cs.index, m.cs.inverted);
                    }
                    count = count.wrapping_add(1);
                    self.controls.push(c);
                }
                None => log.push(format!(
                    "INFO: configure-temperature control: failed to configure temperature control {name}\n"
                )),
            }
        }
        if count > 0 {
            log.push(format!("INFO: configure-temperature control: NOTE: {count} TemperatureControl(s) configured and enabled\n"));
        } else {
            log.push(
                "INFO: configure-temperature control: NOTE: no TemperatureControl(s) configured\n".into(),
            );
        }
    }

    /// `v2_configure_simulation_ini` after the file was read.
    fn load_simulation_ini(&mut self, cfg: &Cfg, sim: &Cfg, io: &Io, log: &mut Vec<String>) {
        for removed in ["axis", "switch", "probe"] {
            if !sim.section(removed).is_empty() || !sim.sub_sections(removed).is_empty() {
                log.push(format!(
                    "ERROR: simulation.ini section [{removed}] is not supported (mechanical model removed)\n"
                ));
                return;
            }
        }
        match model::read_bindings(sim, "thermal") {
            Err(e) => log.push(format!("ERROR: machine model configuration failed: {e}\n")),
            Ok(bindings) if !bindings.is_empty() => match model::validate(cfg, &bindings) {
                Err(e) => log.push(format!("ERROR: {e}\n")),
                Ok(()) if self.model.is_none() && self.start_model(bindings.clone(), io) => {
                    log.push(format!("INFO: synthetic thermal feedback enabled from simulation.ini ({} channels)\n", bindings.len()));
                }
                Ok(()) => log.push("ERROR: separate thermal model failed; check mappings and conflicting legacy configuration\n".into()),
            },
            Ok(_) => {}
        }
    }

    /// `ThermalRuntime::start`: every heater pin must be an allocated output and every sensor channel a
    /// configured thermistor channel.
    fn start_model(&mut self, bindings: Vec<model::Binding>, io: &Io) -> bool {
        let mut channels = Vec::new();
        for binding in bindings {
            let Some(spec) = crate::pins::PinSpec::parse(&binding.heater_pin) else { return false };
            let Some(sensor) = thermistor::adc_channel(&binding.sensor_channel) else { return false };
            if !is_output(io, spec.index) || !self.controls.iter().any(|c| c.sensor.channel() == Some(sensor))
            {
                return false;
            }
            let level = io.pins.level(spec.index);
            let Some(mut channel) = model::Channel::new(binding, spec.index, sensor, 0.0) else {
                return false;
            };
            channel.level = level;
            channel.high = f64::from(u8::from(level));
            channels.push(channel);
        }
        self.reported = vec![None; channels.len()];
        self.model = Some(model::Runtime { channels, healthy: true, fault_reported: false });
        true
    }

    /// 16-bit reading of an ADC channel.
    fn adc_of(&self, channel: u8) -> u32 {
        adc16(self.model.as_ref().and_then(|m| m.adc_of(channel)).unwrap_or(DEFAULT_ADC))
    }

    /// Reports control `index`'s heater pin to the bench and, for a plain level, integrates the pin change at
    /// `at_us` (the model is synced to it; sigma-delta changes come from `sync`).
    fn apply_heater(&mut self, index: usize, io: &mut Io, at_us: u64) {
        let Some(heater) = self.controls[index].heater.as_ref() else { return };
        let (spec, logical) = (heater.spec, heater.drive.level());
        io.set_logical(&spec, logical);
        self.level_change(index, at_us);
    }

    /// Changes control `index` at the current time: syncs the model, runs `f`, drives the heater.
    fn change<R>(&mut self, index: usize, io: &mut Io, f: impl FnOnce(&mut Control) -> R) -> R {
        self.sync(io.now_us);
        let r = f(&mut self.controls[index]);
        self.apply_heater(index, io, io.now_us);
        r
    }

    /// Everything due at `io.now_us`: sensor ticks, runaway checks, Temp records. Returns the fault texts; the
    /// caller prints them and halts when there is any.
    fn run_due(&mut self, io: &mut Io, halted: bool) -> Vec<String> {
        let now = io.now_us;
        let mut faults = Vec::new();
        for index in 0..self.controls.len() {
            while self.controls[index].next_read_us <= now {
                let at = self.controls[index].next_read_us;
                // The heater's sigma-delta tick at `at` runs before the read; the reading is the last refreshed ADC.
                self.sync(at);
                let c = &mut self.controls[index];
                c.next_read_us = c.next_read_us.saturating_add(c.period_us);
                let adc = c.sensor.channel().map_or(0, |ch| self.adc_of(ch));
                self.controls[index].read_tick(adc);
                self.apply_heater(index, io, at);
            }
        }
        if !self.controls.is_empty() && self.next_runaway_us <= now {
            while self.next_runaway_us <= now {
                self.next_runaway_us += RUNAWAY_US;
            }
            let mut halted = halted;
            for c in &mut self.controls {
                if halted {
                    break;
                }
                if let Some(fault) = c.check_runaway() {
                    faults.push(fault.text);
                    halted = true;
                }
            }
        }
        if self.model.is_some() && self.next_sample_us <= now {
            while self.next_sample_us <= now {
                self.next_sample_us += SAMPLE_US;
            }
            self.sync(now);
            self.sample(io);
        }
        faults
    }

    /// `sample()` of the bench stream: one Temp record per bound channel whose rounded temperature or heater
    /// level changed.
    fn sample(&mut self, io: &mut Io) {
        let Some(model) = self.model.as_ref() else { return };
        for (index, channel) in model.channels.iter().enumerate() {
            let rounded = (channel.body_c * 100.0).round() / 100.0;
            let value = ((rounded * 100.0).round() as i32, channel.level);
            if self.reported[index] == Some(value) {
                continue;
            }
            self.reported[index] = Some(value);
            if io.started {
                io.channel.temperature(io.now_us, index as u8, value.0, value.1);
            }
        }
    }

    /// The model went unhealthy and the error was not printed yet.
    fn take_health_failure(&mut self) -> bool {
        match self.model.as_mut() {
            Some(m) if !m.healthy && !m.fault_reported => {
                m.fault_reported = true;
                true
            }
            _ => false,
        }
    }

    /// Next tick time (strictly after the last tick).
    pub fn next_tick_us(&self, _now_us: u64) -> Option<u64> {
        let reads = self.controls.iter().map(|c| c.next_read_us).min()?;
        let mut next = reads.min(self.next_runaway_us);
        if self.model.is_some() {
            next = next.min(self.next_sample_us);
        }
        Some(next)
    }

    /// `C <sensor channel> <heater pin>` per thermal binding (binding order).
    pub fn declarations(&self) -> String {
        let mut text = String::new();
        for c in self.model.iter().flat_map(|m| &m.channels) {
            let _ = writeln!(text, "C {} {}", c.binding.sensor_channel, c.binding.heater_pin);
        }
        text
    }

    /// State channels: centi-degrees and heater level as last sampled (0, off before the first sample).
    pub fn state_channels(&self) -> Vec<(i64, bool)> {
        self.reported.iter().map(|r| r.map_or((0, false), |(c, h)| (i64::from(c), h))).collect()
    }

    /// `?` fields: `|<designator>:<current %3.1f>,<target %3.1f>` per control.
    pub fn status_fields(&self) -> String {
        let mut text = String::new();
        for c in &self.controls {
            let _ = write!(
                text,
                "|{}:{},{}",
                c.designator,
                gcode::f31(c.last_reading),
                gcode::f31(c.target.max(0.0))
            );
        }
        text
    }

    /// Any control has a target (`CommandShell::is_busy`).
    pub fn heaters_on(&self) -> bool {
        self.controls.iter().any(|c| c.target > 0.0)
    }
}

/// G-code handler (every control in name order).
pub async fn handle_gcode(ctx: &Ctx, gc: &Gcode, reply: &mut Reply) -> Handled {
    gcode::handle(ctx, gc, reply).await
}

/// `thermistors`, `sim-thermal`, `get temp`.
#[allow(clippy::unused_async)]
pub async fn handle_command(ctx: &Ctx, name: &str, args: &str, reply: &mut Reply) -> Option<bool> {
    ctx.with(|b| command(b, name, args, reply))
}

fn command(b: &mut Board, name: &str, args: &str, reply: &mut Reply) -> Option<bool> {
    let now = b.io.now_us;
    let t = &mut b.modules.temperatures;
    match name {
        "thermistors" if !t.controls.is_empty() => {
            reply.print(if args.trim() == "-h" {
                "thermistors - prints a list of predefined thermistors\n".into()
            } else {
                thermistor::predefined_list()
            });
        }
        "sim-thermal" if t.model.is_some() => {
            t.sync(now);
            let text = t.model.as_mut().map(|m| m.command(args, now as f64 / 1e6)).unwrap_or_default();
            reply.print(text);
            report_health(b);
        }
        "get temp" => reply.print(gcode::get_temp(t, args)),
        _ => return None,
    }
    Some(true)
}

/// Prints the unhealthy-model error once and halts.
fn report_health(b: &mut Board) {
    if b.modules.temperatures.take_health_failure() {
        b.log("ERROR: synthetic thermal feedback became unhealthy; halting firmware\n");
        b.halt();
    }
}

/// Periodic tick: sensor reads and control, runaway checks, Temp records.
pub fn tick(b: &mut Board) {
    let halted = b.halted;
    let faults = b.modules.temperatures.run_due(&mut b.io, halted);
    report_health(b);
    if !faults.is_empty() {
        for text in &faults {
            b.broadcast(text);
        }
        b.halt();
    }
}

/// Halt: every heater off, targets undefined.
pub fn on_halt(b: &mut Board) {
    let t = &mut b.modules.temperatures;
    for index in 0..t.controls.len() {
        t.change(index, &mut b.io, Control::on_halt);
    }
}
