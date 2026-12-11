//! Convert step/direction command pulses to the travel fed into an actuator binding.
use crate::{CatalogueDrive, CatalogueEntry, CatalogueValue};
use std::collections::BTreeMap;
use std::f64::consts::PI;

/// Motor pulses per shaft revolution before the mechanical reduction stage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MotorPulseSource {
    /// A stepper with an external step and direction driver.
    Stepper {
        /// Motor full steps per revolution.
        full_steps_per_rev: u32,
        /// Driver command pulses per full step.
        microsteps: u32,
    },
    /// Command pulses per revolution after electronic gearing in the servo drive.
    Servo {
        /// Positive pulse count configured in the drive.
        pulses_per_rev: f64,
    },
}

impl MotorPulseSource {
    pub(crate) fn pulses_per_rev(self) -> f64 {
        match self {
            Self::Stepper { full_steps_per_rev, microsteps } => {
                f64::from(full_steps_per_rev) * f64::from(microsteps)
            }
            Self::Servo { pulses_per_rev } => pulses_per_rev,
        }
    }
}

/// Pulse scaling separated by actuator unit to prevent mixing linear and rotary axes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AxisPulseScale {
    /// Linear actuator.
    PerMillimetre(f64),
    /// Rotary actuator.
    PerDegree(f64),
}

impl CatalogueEntry {
    /// Evaluate nominal command pulses per mm or degree from the chosen drive and motor.
    /// The direct linear motor takes pulses/mm directly from its controller instead.
    pub fn pulse_scale(
        &self,
        overrides: &BTreeMap<String, CatalogueValue>,
        motor: MotorPulseSource,
    ) -> Result<AxisPulseScale, String> {
        let drive = self.drive.ok_or("entry is not an axis drive")?;
        let values = self.parameter_values(overrides)?;
        let numeric = |key| match values.get(key) {
            Some(CatalogueValue::Number(n)) if n.is_finite() && *n > 0.0 => Ok(*n),
            _ => Err(format!("params.{key}: expected a positive number")),
        };
        if drive == CatalogueDrive::Linear {
            return numeric("pulses_per_mm").map(AxisPulseScale::PerMillimetre);
        }
        let output_pulses = motor.pulses_per_rev() * numeric("reduction")?;
        let travel_per_turn = match drive {
            CatalogueDrive::Belt => numeric("belt_pitch_mm")? * numeric("pulley_teeth")?,
            CatalogueDrive::Screw => numeric("lead_mm")?,
            CatalogueDrive::Rack => PI * numeric("module_mm")? * numeric("pinion_teeth")?,
            CatalogueDrive::Capstan | CatalogueDrive::Friction => 2.0 * PI * numeric("radius_mm")?,
            CatalogueDrive::Rotary => 360.0,
            CatalogueDrive::Linear => unreachable!("handled above"),
        };
        let scale = output_pulses / travel_per_turn;
        if !scale.is_finite() || scale <= 0.0 {
            return Err("expected a finite positive pulse scale".to_owned());
        }
        if drive == CatalogueDrive::Rotary {
            Ok(AxisPulseScale::PerDegree(scale))
        } else {
            Ok(AxisPulseScale::PerMillimetre(scale))
        }
    }
}
