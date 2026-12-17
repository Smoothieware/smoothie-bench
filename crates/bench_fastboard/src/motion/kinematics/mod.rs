//! Arm solutions (`robot/arm_solutions/*.cpp`): Cartesian X Y Z to actuator positions (inverse kinematics) and
//! back (forward kinematics), `f32` like the firmware except where the firmware uses `double` (rotary delta).

mod linear_delta;
mod morgan;
mod rotary_delta;

pub(super) use linear_delta::LinearDelta;
pub(super) use morgan::Morgan;
pub(super) use rotary_delta::RotaryDelta;

use bench_config::smoothie::reader::ConfigDocument;
use bench_config::smoothie::typed::ArmSolution;

/// Why the inverse kinematics has no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum IkFailure {
    /// The firmware halts with this message (`halt_on_error` true).
    Halt(&'static str),
    /// The firmware would carry on with undefined actuator values (`halt_on_error` false); the milestone is
    /// dropped instead.
    Skip,
}

/// The arm solution of a board.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Arm {
    /// `cartesian` (and any unrecognised name).
    Cartesian,
    /// `corexy` / `hbot`: `a = x + y`, `b = x - y`.
    CoreXy,
    /// `corexz` with its reductions.
    CoreXz {
        /// `x_reduction`.
        x_reduction: f32,
        /// `z_reduction`.
        z_reduction: f32,
    },
    /// `linear_delta`, `delta`, `rostock`, `kossel`.
    LinearDelta(LinearDelta),
    /// `rotary_delta`.
    RotaryDelta(RotaryDelta),
    /// `morgan`.
    Morgan(Morgan),
}

impl Arm {
    /// Builds the arm solution the firmware selects for `kinematics`.
    pub fn from_config(config: &ConfigDocument, kinematics: &ArmSolution) -> Self {
        match kinematics {
            ArmSolution::Cartesian | ArmSolution::Unrecognised { .. } => Self::Cartesian,
            ArmSolution::CoreXy => Self::CoreXy,
            ArmSolution::CoreXz(c) => Self::CoreXz {
                x_reduction: c.x_reduction.value as f32,
                z_reduction: c.z_reduction.value as f32,
            },
            ArmSolution::LinearDelta(_) => Self::LinearDelta(LinearDelta::from_config(config)),
            ArmSolution::RotaryDelta { values } => Self::RotaryDelta(RotaryDelta::from_map(values)),
            ArmSolution::MorganScara { values } => Self::Morgan(Morgan::from_map(values)),
        }
    }

    /// Linear or rotary delta (`is_delta`): segmented at 100 segments/s by default.
    pub fn is_delta(&self) -> bool {
        matches!(self, Self::LinearDelta(_) | Self::RotaryDelta(_))
    }

    /// `get_optional`: the M665 arm values, ascending letters (empty for Cartesian, CoreXY and CoreXZ).
    pub fn options(&self) -> Vec<(char, f64)> {
        match self {
            Self::Cartesian | Self::CoreXy | Self::CoreXz { .. } => Vec::new(),
            Self::LinearDelta(d) => d.options().to_vec(),
            Self::RotaryDelta(d) => d.options().to_vec(),
            Self::Morgan(m) => m.options(),
        }
    }

    /// `set_optional`; `false` for the arms without options (Cartesian, CoreXY, CoreXZ).
    pub fn set_options(&mut self, options: &[(char, f32)]) -> bool {
        match self {
            Self::Cartesian | Self::CoreXy | Self::CoreXz { .. } => false,
            Self::LinearDelta(d) => {
                d.set_options(options);
                true
            }
            Self::RotaryDelta(d) => {
                d.set_options(options);
                true
            }
            Self::Morgan(m) => {
                m.set_options(options);
                true
            }
        }
    }

    /// `cartesian_to_actuator` for X Y Z. `homed` enables the rotary delta angle range check.
    pub fn inverse(&self, c: [f32; 3], homed: bool) -> Result<[f32; 3], IkFailure> {
        match self {
            Self::Cartesian => Ok(c),
            Self::CoreXy => Ok([c[0] + c[1], c[0] - c[1], c[2]]),
            Self::CoreXz { x_reduction, z_reduction } => {
                Ok([x_reduction * c[0] + z_reduction * c[2], x_reduction * c[0] - z_reduction * c[2], c[1]])
            }
            Self::LinearDelta(d) => d.inverse(c),
            Self::RotaryDelta(d) => d.inverse(c, homed),
            Self::Morgan(m) => Ok(m.inverse(c)),
        }
    }

    /// `actuator_to_cartesian` for the first three actuators; `None` when the rotary delta has no answer (the
    /// firmware leaves its output uninitialised).
    pub fn forward(&self, a: [f32; 3]) -> Option<[f32; 3]> {
        match self {
            Self::Cartesian => Some(a),
            Self::CoreXy => Some([0.5 * (a[0] + a[1]), 0.5 * (a[0] - a[1]), a[2]]),
            Self::CoreXz { x_reduction, z_reduction } => {
                Some([(0.5 / x_reduction) * (a[0] + a[1]), a[2], (0.5 / z_reduction) * (a[0] - a[1])])
            }
            Self::LinearDelta(d) => Some(d.forward(a)),
            Self::RotaryDelta(d) => d.forward(a),
            Self::Morgan(m) => Some(m.forward(a)),
        }
    }
}
