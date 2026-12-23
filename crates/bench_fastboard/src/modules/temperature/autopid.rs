//! `M303 P<tool> [S<target>] [C<cycles>] [L<seconds>]`: the firmware's relay autotuner (`PID_Autotuner.cpp`).
//!
//! It runs on the command thread with a 50 ms sleep per iteration, exactly as the firmware does: the heater is
//! switched between off and `max_pwm` around the target, peaks are found over a look-back window, and once the
//! last peaks agree the Ziegler-Nichols factors are loaded into the control. A halt (Ctrl-X, kill) aborts it.
//! Firmware quirks kept on purpose: `B` (noise band) is parsed but reset to 0.5 before the run, and the output
//! shown after `@` is the relay output, not the control's `o`.
use super::control::Drive;
use crate::cfmt::{xf, xfw, xg};
use crate::engine::{Ctx, Reply};
use crate::gcode::Gcode;

/// The firmware's own value of pi in `finishUp` (kept, not `std::f64::consts::PI`, for identical results).
#[allow(clippy::approx_constant, reason = "the firmware's literal")]
const FIRMWARE_PI: f64 = 3.14159;

/// Iteration period (`safe_sleep(50)`), in microseconds.
const TICK_US: u64 = 50_000;

/// The autotuner's state (`PID_Autotuner` members).
struct Tuner {
    target: f32,
    cycles: usize,
    look_back: usize,
    out_step: i32,
    output: i32,
    last_inputs: Vec<f32>,
    look_back_count: usize,
    peaks: Vec<f32>,
    peak_type: i8,
    peak_count: usize,
    first_peak: bool,
    abs_max: f32,
    abs_min: f32,
    /// `xTaskGetTickCount()` (ms) of the last two maxima.
    peak1: u64,
    peak2: u64,
}

/// What one iteration decided.
enum Outcome {
    Continue,
    Finish,
    Abort,
}

/// Runs the autotuner for control `index` (the `// Running autopid` line is already printed).
pub async fn run(ctx: &Ctx, index: usize, gc: &Gcode, reply: &mut Reply) {
    let target = gc.arg('S').unwrap_or(150.0);
    if gc.has('S') {
        reply.print(format!("Target: {}\n", xfw(f64::from(target), 5, 1)));
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "C float to int conversion")]
    let cycles = gc.arg('C').map_or(8, |c| (c as i32).max(8) as usize);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "C float to int conversion")]
    let look_back = gc.arg('L').map_or(200, |l| (l * 20.0) as i32).max(0) as usize;
    let (designator, out_step) = ctx.with(|b| {
        let t = &mut b.modules.temperatures;
        let c = &t.controls[index];
        let designator = c.designator.clone();
        let out_step = c.max_pwm();
        t.change(index, &mut b.io, |c| {
            if let Some(h) = c.heater.as_mut() {
                h.drive = Drive::Level(false);
            }
            c.target = 0.0;
        });
        (designator, out_step)
    });
    reply.print(format!("{designator}: Starting PID Autotune, {cycles} max cycles, control X aborts\n"));
    let mut tuner = Tuner {
        target,
        cycles,
        look_back,
        out_step,
        output: 0,
        last_inputs: vec![0.0; look_back + 1],
        look_back_count: 0,
        peaks: vec![0.0; cycles],
        peak_type: 0,
        peak_count: 0,
        first_peak: false,
        abs_max: 0.0,
        abs_min: 0.0,
        peak1: 0,
        peak2: 0,
    };
    let mut tick_ms: u64 = 0;
    loop {
        ctx.sleep_us(TICK_US, false).await;
        tick_ms += 50;
        let outcome = ctx.with(|b| {
            if b.halted {
                reply.print("Autopid aborted\n");
                return Outcome::Abort;
            }
            if tuner.peak_count >= tuner.cycles {
                reply.print(format!(
                    "WARNING: Autopid did not resolve within {} cycles, these results are probably innacurate\n",
                    tuner.cycles
                ));
                return Outcome::Finish;
            }
            let reading = b.modules.temperatures.controls[index].last_reading;
            if !reading.is_finite() {
                reply.print("ERROR: Bad temperature\n");
                return Outcome::Abort;
            }
            let now_ms = b.io.now_us / 1000;
            let drive = tuner.relay(reading);
            if let Some(drive) = drive {
                b.modules.temperatures.change(index, &mut b.io, |c| {
                    if let Some(h) = c.heater.as_mut() {
                        h.drive = drive;
                    }
                });
            }
            if tick_ms.is_multiple_of(1000) {
                reply.print(format!(
                    "// Autopid Status - {}/{} @{} {}/{}\n",
                    xfw(f64::from(reading), 5, 1),
                    xfw(f64::from(tuner.target), 5, 1),
                    tuner.output,
                    tuner.peak_count,
                    tuner.cycles
                ));
            }
            tuner.peaks_step(reading, now_ms, reply)
        });
        match outcome {
            Outcome::Continue => {}
            Outcome::Finish => {
                ctx.with(|b| {
                    let (kp, ki, kd) = tuner.finish(reply);
                    b.modules.temperatures.change(index, &mut b.io, |c| {
                        c.set_p(kp);
                        c.set_i(ki);
                        c.set_d(kd);
                    });
                    reply.print("PID Autotune Complete! The settings above have been loaded into memory, but not written to your config file.\n");
                    abort(b, index);
                });
                return;
            }
            Outcome::Abort => {
                ctx.with(|b| abort(b, index));
                return;
            }
        }
    }
}

/// `PID_Autotuner::abort`: target 0 and heater off.
fn abort(b: &mut crate::engine::Board, index: usize) {
    b.modules.temperatures.change(index, &mut b.io, |c| {
        c.target = 0.0;
        if let Some(h) = c.heater.as_mut() {
            h.drive = Drive::Level(false);
        }
    });
}

impl Tuner {
    /// Relay step: heater off above the band (and the first peak starts), `pwm(max)` below it.
    fn relay(&mut self, reading: f32) -> Option<Drive> {
        const NOISE_BAND: f32 = 0.5;
        if reading > self.target + NOISE_BAND {
            self.output = 0;
            if !self.first_peak {
                self.first_peak = true;
                self.abs_max = reading;
                self.abs_min = reading;
            }
            Some(Drive::Level(false))
        } else if reading < self.target - NOISE_BAND {
            self.output = self.out_step;
            Some(Drive::Pwm(self.out_step))
        } else {
            None
        }
    }

    /// Peak detection over the look-back window; `Finish` once the last peaks agree within 5 % of the swing.
    fn peaks_step(&mut self, reading: f32, now_ms: u64, reply: &mut Reply) -> Outcome {
        if !self.first_peak {
            return Outcome::Continue;
        }
        let (mut is_max, mut is_min) = (true, true);
        for i in (0..self.look_back).rev() {
            let val = self.last_inputs[i];
            if is_max {
                is_max = reading > val;
            }
            if is_min {
                is_min = reading < val;
            }
            self.last_inputs[i + 1] = val;
        }
        self.last_inputs[0] = reading;
        if self.look_back_count < self.look_back {
            self.look_back_count += 1;
            return Outcome::Continue;
        }
        let mut just_changed = false;
        if is_max {
            if reading > self.abs_max {
                self.abs_max = reading;
            }
            if self.peak_type == 0 {
                self.peak_type = 1;
            }
            if self.peak_type == -1 {
                self.peak_type = 1;
                just_changed = true;
                self.peak2 = self.peak1;
            }
            self.peak1 = now_ms;
            self.peaks[self.peak_count] = reading;
        } else if is_min {
            if reading < self.abs_min {
                self.abs_min = reading;
            }
            if self.peak_type == 0 {
                self.peak_type = -1;
            }
            if self.peak_type == 1 {
                self.peak_type = -1;
                self.peak_count += 1;
                just_changed = true;
            }
            if self.peak_count < self.cycles {
                self.peaks[self.peak_count] = reading;
            }
        }
        if just_changed && self.peak_count >= 4 {
            let n = self.peak_count;
            #[allow(clippy::manual_midpoint, reason = "the firmware's float arithmetic")]
            let separation = ((self.peaks[n - 1] - self.peaks[n - 2]).abs()
                + (self.peaks[n - 2] - self.peaks[n - 3]).abs())
                / 2.0;
            reply.print(format!(
                "// Cycle {n}: max: {}, min: {}, avg separation: {}\n",
                xg(f64::from(self.abs_max)),
                xg(f64::from(self.abs_min)),
                xg(f64::from(separation))
            ));
            if f64::from(separation) < 0.05 * f64::from(self.abs_max - self.abs_min) {
                return Outcome::Finish;
            }
        }
        Outcome::Continue
    }

    /// `finishUp`: prints Ku, Pu and the factors; returns Kp, Ki, Kd (C float results of double arithmetic).
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, reason = "C float arithmetic")]
    fn finish(&self, reply: &mut Reply) -> (f32, f32, f32) {
        let ku = (f64::from(4 * (2 * self.out_step)) / (f64::from(self.abs_max - self.abs_min) * FIRMWARE_PI))
            as f32;
        let pu = (self.peak1.wrapping_sub(self.peak2) as f32) / 1000.0;
        reply.print(format!("\tKu: {}, Pu: {}\n", xf(f64::from(ku), 6), xf(f64::from(pu), 6)));
        let kp = (0.6 * f64::from(ku)) as f32;
        let ki = (1.2 * f64::from(ku) / f64::from(pu)) as f32;
        let kd = (f64::from(ku * pu) * 0.075) as f32;
        reply.print(format!(
            "\tTrying:\n\tKp: {}\n\tKi: {}\n\tKd: {}\n",
            xfw(f64::from(kp), 5, 1),
            xfw(f64::from(ki), 5, 3),
            xfw(f64::from(kd), 5, 0)
        ));
        (kp, ki, kd)
    }
}

#[cfg(test)]
mod tests {
    use super::{Outcome, Tuner, FIRMWARE_PI};
    use crate::engine::{Reply, Sink};

    /// A clean 100 ± 5 °C sine of period 2 s, sampled every 50 ms: the relay starts on the first reading above the
    /// band, the fourth cycle has identical maxima, and the result is Ku = 8·255 / (π·10) and Pu = 2 s.
    #[test]
    fn a_steady_oscillation_resolves_at_the_fourth_cycle_with_its_period() {
        let mut tuner = Tuner {
            target: 100.0,
            cycles: 8,
            look_back: 4,
            out_step: 255,
            output: 0,
            last_inputs: vec![0.0; 5],
            look_back_count: 0,
            peaks: vec![0.0; 8],
            peak_type: 0,
            peak_count: 0,
            first_peak: false,
            abs_max: 0.0,
            abs_min: 0.0,
            peak1: 0,
            peak2: 0,
        };
        let mut reply = Reply::new(Sink::Capture(String::new()));
        let mut finished_at = None;
        for t_ms in (0..20_000u64).step_by(50) {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, reason = "test signal")]
            let reading = (100.0 + 5.0 * (std::f64::consts::TAU * t_ms as f64 / 2000.0).sin()) as f32;
            let _ = tuner.relay(reading);
            if matches!(tuner.peaks_step(reading, t_ms, &mut reply), Outcome::Finish) {
                finished_at = Some(t_ms);
                break;
            }
        }
        assert!(finished_at.is_some_and(|t| t > 6500 && t < 8500), "finished at {finished_at:?}");
        assert_eq!(tuner.peak_count, 4);
        assert_eq!((tuner.abs_max, tuner.abs_min), (105.0, 95.0));
        assert_eq!((tuner.peak2, tuner.peak1), (4500, 6500));
        let (kp, ki, kd) = tuner.finish(&mut reply);
        #[allow(clippy::cast_possible_truncation, reason = "C float result")]
        let ku = (2040.0 / (10.0 * FIRMWARE_PI)) as f32;
        assert!(
            (kp - 0.6 * ku).abs() < 1e-3 && (ki - 0.6 * ku).abs() < 1e-3 && (kd - 0.15 * ku).abs() < 1e-3
        );
        let Sink::Capture(text) = &reply.sink else { unreachable!() };
        assert!(
            text.contains("// Cycle 4: max: 105.000000, min: 95.000000, avg separation: 0.000000\n"),
            "{text}"
        );
        assert!(text.contains("\tKu: 64.935272, Pu: 2.000000\n"), "{text}");
    }
}
