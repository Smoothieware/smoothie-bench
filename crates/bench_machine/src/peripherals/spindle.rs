//! Spindle model (spec 03 3.11): on/off from the enable pin, direction from the direction pin, commanded speed
//! from PWM duty (`rpm = clamp(curve(duty) · rpm_at_full_duty, min_rpm, max_rpm)`, zero below `min_duty`), a
//! fixed speed or a named value. The modelled speed follows a first-order lag evaluated in closed form
//! ([`SpindleCurve`]): `rpm(t) = target + (rpm₀ − target) · exp(−(t − t₀)/τ)`, re-based at every command.
use super::binding::PinRole;
use super::{PeripheralModel, PinValue};
use crate::state::PeripheralData;
use bench_config::definition::{PwmCurve, SpindleDefinition, SpindleSpeedSource};
use bench_types::SimTime;

/// Fraction of the commanded speed the spindle must reach to be ready to cut.
pub const CUTTING_READY_FRACTION: f64 = 0.9;

/// The spindle speed as a function of time since the last command (closed form, no integration).
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct SpindleCurve {
    /// Accumulated signed revolutions at the last speed change.
    #[serde(default)]
    pub reference_turns: f64,
    /// Speed at `reference_time`, rpm.
    pub reference_rpm: f64,
    /// Time of the last command.
    pub reference_time: SimTime,
    /// Speed the lag converges to, rpm (0 when off).
    pub target_rpm: f64,
    /// Time constant, µs (0: instant).
    pub tau_us: f64,
    /// Commanded counterclockwise (seen from above).
    pub counterclockwise: bool,
}

impl SpindleCurve {
    /// Integral of the same exponential used for measured speed, in revolutions.
    #[must_use]
    pub fn turns_at(&self, time: SimTime) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let dt = time.saturating_since(self.reference_time).0 as f64;
        let area = self.target_rpm * dt + self.tau_us * (self.reference_rpm - self.rpm_at(time));
        self.reference_turns + if self.counterclockwise { -area } else { area } / 60_000_000.0
    }

    /// Speed at `time`; times before the reference give the reference speed.
    #[must_use]
    pub fn rpm_at(&self, time: SimTime) -> f64 {
        if self.tau_us <= 0.0 {
            return self.target_rpm;
        }
        #[allow(clippy::cast_precision_loss)]
        let elapsed = time.saturating_since(self.reference_time).0 as f64;
        self.target_rpm + (self.reference_rpm - self.target_rpm) * (-elapsed / self.tau_us).exp()
    }
}

/// Spindle state.
#[derive(Debug, Clone)]
pub struct SpindleModel {
    definition: SpindleDefinition,
    on: bool,
    clockwise: bool,
    /// Speed from the speed source, rpm (applies while on).
    commanded_rpm: f64,
    curve: SpindleCurve,
    now: SimTime,
}

impl SpindleModel {
    /// A stopped spindle.
    #[must_use]
    pub fn new(definition: SpindleDefinition) -> Self {
        let commanded_rpm = match definition.speed_source {
            SpindleSpeedSource::Fixed { rpm } => rpm,
            _ => 0.0,
        };
        let curve = SpindleCurve {
            tau_us: definition.spin_up_time_constant_ms.max(0.0) * 1000.0,
            ..SpindleCurve::default()
        };
        Self { definition, on: false, clockwise: true, commanded_rpm, curve, now: SimTime::ZERO }
    }

    /// Commanded speed for a PWM duty fraction (the commanded speed itself for other speed sources).
    #[must_use]
    pub fn rpm_for_duty(&self, fraction: f64) -> f64 {
        let SpindleSpeedSource::Pwm { rpm_at_full_duty, min_duty, curve, .. } = self.definition.speed_source
        else {
            return self.commanded_rpm;
        };
        if fraction <= 0.0 || fraction < min_duty {
            return 0.0;
        }
        let shaped = match curve {
            PwmCurve::Linear => fraction,
        };
        let max = if self.definition.max_rpm > 0.0 { self.definition.max_rpm } else { rpm_at_full_duty };
        (shaped * rpm_at_full_duty).clamp(self.definition.min_rpm.min(max), max)
    }

    /// The speed curve in force.
    #[must_use]
    pub fn curve(&self) -> SpindleCurve {
        self.curve
    }

    /// Re-bases the lag at `now` and aims at the speed implied by `on` and `commanded_rpm`.
    fn retarget(&mut self, now: SimTime) {
        let now = now.max(self.curve.reference_time);
        self.curve.reference_turns = self.curve.turns_at(now);
        self.curve.reference_rpm = self.curve.rpm_at(now);
        self.curve.reference_time = now;
        self.curve.target_rpm = if self.on { self.commanded_rpm } else { 0.0 };
        self.curve.counterclockwise = !self.clockwise;
        self.now = self.now.max(now);
    }
}

impl PeripheralModel for SpindleModel {
    fn save_state(&self) -> Option<Vec<u8>> {
        postcard::to_stdvec(&(&self.on, &self.clockwise, &self.commanded_rpm, &self.curve, &self.now)).ok()
    }

    fn load_state(&mut self, bytes: &[u8]) -> bool {
        let Ok((on, clockwise, commanded_rpm, curve, now)) = postcard::from_bytes(bytes) else {
            return false;
        };
        self.on = on;
        self.clockwise = clockwise;
        self.commanded_rpm = commanded_rpm;
        self.curve = curve;
        self.now = now;
        true
    }

    fn id(&self) -> &str {
        &self.definition.peripheral_id
    }

    fn on_pin(&mut self, role: PinRole, value: PinValue, now: SimTime) -> bool {
        let before = (self.on, self.clockwise, self.commanded_rpm.to_bits());
        match role {
            PinRole::SpindleEnable => self.on = value.is_on(),
            PinRole::SpindleDirection => self.clockwise = !value.is_on(),
            PinRole::SpindleSpeed => {
                self.commanded_rpm = self.rpm_for_duty(value.fraction());
                if self.definition.enable_pin.is_none() {
                    self.on = self.commanded_rpm > 0.0;
                }
            }
            _ => return false,
        }
        if before == (self.on, self.clockwise, self.commanded_rpm.to_bits()) {
            return false;
        }
        self.retarget(now);
        true
    }

    fn advance(&mut self, now: SimTime) {
        self.now = self.now.max(now);
    }

    fn spindle_curve(&self) -> Option<SpindleCurve> {
        Some(self.curve)
    }

    fn snapshot(&self) -> PeripheralData {
        let rpm_actual = self.curve.rpm_at(self.now);
        let target = self.curve.target_rpm;
        PeripheralData::Spindle {
            on: self.on,
            clockwise: self.clockwise,
            rpm_target: target,
            rpm_actual,
            cutting_ready: self.on && target > 0.0 && rpm_actual >= CUTTING_READY_FRACTION * target,
        }
    }
}
