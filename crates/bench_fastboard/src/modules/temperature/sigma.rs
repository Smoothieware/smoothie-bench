//! Heater timing as the thermal model sees it on the exact board: the real 2 kHz sigma-delta output
//! (`SigmaDeltaPwm::on_tick`) and the moments the host build refreshes the simulated ADC.
//!
//! The PC firmware build integrates its thermal model and refreshes the ADC value at every heater pin change
//! (an output observer) and in a feedback task every 10 FreeRTOS ticks; the 20 Hz sensor read returns the last
//! refreshed value, not the temperature at the instant of the read. With a derivative gain of 4000 per reading
//! and about 0.3 °C per ADC count near 150 °C, that staleness changes the heat-up curve by several seconds, so the
//! fast board reproduces it:
//!
//! - the heater's sigma-delta runs on the 500 µs FastTicker grid, before the read tick that shares its time
//!   (the heater's ticker is attached first), and every pin change is integrated at its instant;
//! - the model is otherwise refreshed on a 10 ms grid. On the firmware that task runs on wall-clock ticks, so its
//!   phase against simulated time is not deterministic; [`REFRESH_PHASE_US`] is calibrated so the fast board's
//!   205 °C heat-up falls inside the exact runs (93.5–95.1 s measured; fresh readings would give 101.3 s).
//!
//! The ticks are replayed lazily ([`Temperatures::sync`]) whenever the module needs the model's state, so the
//! engine never wakes at 2 kHz; a heater that is fully on, off or a plain level costs nothing per tick.
use std::collections::HashMap;

use super::control::Drive;
use super::Temperatures;

/// FastTicker base period with the 2 kHz sigma-delta attached, µs.
pub const SD_TICK_US: u64 = 500;
/// ADC refresh period of the host build's thermal feedback task, µs.
pub const REFRESH_US: u64 = 10_000;
/// Offset of that refresh grid from the 50 ms read ticks, µs (calibration, see the module comment).
pub const REFRESH_PHASE_US: u64 = 4_000;

/// Sigma-delta state of one heater (`_sd_accumulator`, `_sd_direction`) and the pin's logical level.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SdState {
    acc: i32,
    dir: bool,
    /// Logical level of the heater pin as the firmware drives it.
    pub out: bool,
}

impl SdState {
    /// `SigmaDeltaPwm::on_tick` for `drive`.
    fn tick(&mut self, drive: Drive) {
        match drive {
            Drive::Level(_) => {}
            Drive::Pwm(p) if !(0..256).contains(&p) => {}
            Drive::Pwm(0) => self.out = false,
            Drive::Pwm(255) => self.out = true,
            Drive::Pwm(p) => {
                self.acc = self.acc.clamp(-256, 512);
                if self.dir {
                    self.acc -= 256 - p;
                    if self.acc <= 0 {
                        self.dir = false;
                    }
                } else {
                    self.acc += p;
                    if self.acc >= 128 {
                        self.dir = true;
                    }
                }
                self.out = self.dir;
            }
        }
    }

    /// No further tick can change the pin.
    fn settled(self, drive: Drive) -> bool {
        match drive {
            Drive::Level(_) => true,
            Drive::Pwm(p) if !(0..256).contains(&p) => true,
            Drive::Pwm(0) => !self.out,
            Drive::Pwm(255) => self.out,
            Drive::Pwm(_) => false,
        }
    }
}

/// First multiple of `period` (shifted by `phase`) strictly after `after`.
fn next_on_grid(after: u64, period: u64, phase: u64) -> u64 {
    if after < phase {
        return phase;
    }
    (after - phase) / period * period + period + phase
}

impl Temperatures {
    /// Replays the sigma-delta ticks and ADC refreshes in `(synced, until]` into the thermal model. Every model
    /// change goes through here (or follows it at `until`), so the model's time never goes backwards.
    pub(super) fn sync(&mut self, until: u64) {
        let from = self.synced_us;
        if until <= from {
            return;
        }
        self.synced_us = until;
        let Some(model) = self.model.as_mut() else { return };
        if !model.healthy {
            return;
        }
        // Pin changes per heater pin (each heater ticks once, whatever number of channels it heats).
        let mut changes: HashMap<u8, Vec<(u64, bool)>> = HashMap::new();
        for heater in self.controls.iter_mut().filter_map(|c| c.heater.as_mut()) {
            if !model.channels.iter().any(|c| c.pin == heater.spec.index) {
                continue;
            }
            let list = changes.entry(heater.spec.index).or_default();
            let mut t = next_on_grid(from, SD_TICK_US, 0);
            while t <= until && !heater.sd.settled(heater.drive) {
                let before = heater.sd.out;
                heater.sd.tick(heater.drive);
                if heater.sd.out != before {
                    list.push((t, heater.sd.out ^ heater.spec.inverted));
                }
                t += SD_TICK_US;
            }
        }
        let refresh = next_on_grid(from, REFRESH_US, REFRESH_PHASE_US);
        let last_refresh = (refresh <= until).then(|| refresh + (until - refresh) / REFRESH_US * REFRESH_US);
        for channel in &mut model.channels {
            let mut last = from;
            for &(t, electrical) in changes.get(&channel.pin).map_or(&[][..], Vec::as_slice) {
                if !channel.advance(t as f64 / 1e6) {
                    model.healthy = false;
                    return;
                }
                channel.set_output(electrical, f64::from(u8::from(electrical)));
                last = t;
            }
            if let Some(r) = last_refresh.filter(|r| *r > last) {
                if !channel.advance(r as f64 / 1e6) {
                    model.healthy = false;
                    return;
                }
            }
        }
    }

    /// A plain-level heater (`set(bool)`) changes its pin at once: integrated at `now` (already synced).
    pub(super) fn level_change(&mut self, index: usize, now: u64) {
        let Some(heater) = self.controls[index].heater.as_mut() else { return };
        let Drive::Level(level) = heater.drive else { return };
        if heater.sd.out == level {
            return;
        }
        heater.sd.out = level;
        let (pin, electrical) = (heater.spec.index, level ^ heater.spec.inverted);
        let Some(model) = self.model.as_mut().filter(|m| m.healthy) else { return };
        for channel in model.channels.iter_mut().filter(|c| c.pin == pin) {
            if !channel.advance(now as f64 / 1e6) {
                model.healthy = false;
                return;
            }
            channel.set_output(electrical, f64::from(u8::from(electrical)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{next_on_grid, SdState};
    use crate::modules::temperature::control::Drive;

    #[test]
    fn grid() {
        assert_eq!(next_on_grid(0, 500, 0), 500);
        assert_eq!(next_on_grid(499, 500, 0), 500);
        assert_eq!(next_on_grid(500, 500, 0), 1000);
        assert_eq!(next_on_grid(0, 10_000, 3_000), 3_000);
        assert_eq!(next_on_grid(3_000, 10_000, 3_000), 13_000);
        assert_eq!(next_on_grid(12_999, 10_000, 3_000), 13_000);
    }

    #[test]
    fn sigma_delta_matches_the_firmware_tables() {
        // `SigmaDeltaPwm.cpp` comment table for pwm 75 (its OUT column is the level before each tick, so the levels
        // after ticks 1..21 are that column shifted by one): 6 of 21 on.
        let mut sd = SdState::default();
        let pattern: Vec<bool> = (0..21)
            .map(|_| {
                sd.tick(Drive::Pwm(75));
                sd.out
            })
            .collect();
        let expect = [0, 1, 0, 0, 0, 1, 1, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 1, 0, 0].map(|v| v == 1);
        assert_eq!(pattern, expect);
        // Long-run duty is pwm/256.
        let on = (0..25_600).filter(|_| {
            sd.tick(Drive::Pwm(192));
            sd.out
        });
        assert!((19_199..=19_201).contains(&on.count()));
    }
}
