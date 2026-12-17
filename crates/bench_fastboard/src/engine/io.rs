//! The board's hardware outputs as the bench sees them: GPIO levels, hardware PWM duties and the record channel.
//! Every change made after start-up becomes a record stamped with the current simulated time, like the host HAL's
//! observers in the firmware build.
use crate::cfg::{self, Cfg};
use crate::channel::{Channel, StateParts};
use crate::pins::{pwm_name, PinSpec, PinTable};

/// Hardware PWM timers (`[pwm1]`, `[pwm2]`) and their channels.
#[derive(Debug, Clone)]
pub struct PwmTable {
    /// Timer frequency, Hz (`None`: the timer has no config section, its channels are invalid).
    pub frequency: [Option<u32>; 2],
    /// Duty 0..1 per channel.
    pub duty: [f32; 8],
    /// Channel allocated by a module.
    pub allocated: [bool; 8],
    /// Last duty reported (0..65535) per channel, `None` before the first report.
    reported: [Option<u16>; 8],
    declared: [bool; 8],
}

impl PwmTable {
    /// Timers from `[pwm1]` / `[pwm2]` `frequency` (default 10 kHz).
    pub fn from_config(cfg: &Cfg) -> Self {
        let timer = |name: &str| {
            cfg.has_section(name)
                .then(|| u32::try_from(cfg::int(&cfg.section(name), "frequency", 10_000)).unwrap_or(10_000))
        };
        Self {
            frequency: [timer("pwm1"), timer("pwm2")],
            duty: [0.0; 8],
            allocated: [false; 8],
            reported: [None; 8],
            declared: [false; 8],
        }
    }

    /// Allocates a channel; `false` when its timer is not configured (`is_valid()` false).
    pub fn allocate(&mut self, channel: u8) -> bool {
        let index = usize::from(channel);
        if index >= 8 || self.frequency[index / 4].is_none() {
            return false;
        }
        self.allocated[index] = true;
        true
    }

    /// Frequency of a channel's timer.
    pub fn frequency_of(&self, channel: u8) -> u32 {
        self.frequency[usize::from(channel) / 4].unwrap_or(0)
    }
}

/// Outputs plus the record channel.
pub struct Io {
    /// Simulated time, µs.
    pub now_us: u64,
    /// Record channel.
    pub channel: Channel,
    /// GPIO table.
    pub pins: PinTable,
    /// PWM table.
    pub pwm: PwmTable,
    /// Outputs are reported (set once the Hello went out).
    pub started: bool,
}

impl Io {
    /// Sets an output pin's electrical level; reports it when it changed.
    pub fn set_pin(&mut self, index: u8, level: bool) {
        if self.pins.set_output(index, level) && self.started {
            self.channel.pin(self.now_us, index, level);
        }
    }

    /// Sets the logical value of an output pin spec (`level = value ^ inverted`).
    pub fn set_logical(&mut self, spec: &PinSpec, value: bool) {
        self.set_pin(spec.index, value ^ spec.inverted);
    }

    /// Sets a PWM channel's duty (clamped 0..1); reports a change.
    pub fn set_duty(&mut self, channel: u8, duty: f32) {
        let index = usize::from(channel);
        if index >= 8 || !self.pwm.allocated[index] {
            return;
        }
        let duty = duty.clamp(0.0, 1.0);
        if (duty - self.pwm.duty[index]).abs() < f32::EPSILON && self.pwm.reported[index].is_some() {
            return;
        }
        self.pwm.duty[index] = duty;
        self.report_duty(channel);
    }

    /// Sets a timer's frequency (all four channels change).
    pub fn set_frequency(&mut self, channel: u8, frequency: u32) {
        let timer = usize::from(channel) / 4;
        if frequency == 0 || self.pwm.frequency[timer].is_none_or(|f| f == frequency) {
            return;
        }
        self.pwm.frequency[timer] = Some(frequency);
        for index in 0..8u8 {
            if usize::from(index) / 4 == timer
                && self.pwm.allocated[usize::from(index)]
                && self.pwm.reported[usize::from(index)].is_some()
            {
                self.report_duty(index);
            }
        }
    }

    fn report_duty(&mut self, channel: u8) {
        if !self.started {
            return;
        }
        let index = usize::from(channel);
        let value = (self.pwm.duty[index] * 65535.0).round() as u16;
        if !self.pwm.declared[index] {
            self.pwm.declared[index] = true;
            let line = format!("W {channel} {}\n", pwm_name(channel));
            self.channel.declare(&line, self.now_us);
        }
        self.pwm.reported[index] = Some(value);
        let frequency = self.pwm.frequency_of(channel);
        self.channel.duty(self.now_us, channel, value, frequency);
    }

    /// Pins and PWM parts of a State keyframe (channels are added by the thermal model).
    pub fn state_parts(&self) -> StateParts {
        let pwm = (0..8u8)
            .filter_map(|c| self.pwm.reported[usize::from(c)].map(|duty| (c, duty, self.pwm.frequency_of(c))))
            .collect();
        StateParts { pins: self.pins.bitmap(), channels: Vec::new(), pwm }
    }
}
