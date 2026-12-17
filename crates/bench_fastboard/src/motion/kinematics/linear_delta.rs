//! Linear delta (`LinearDeltaSolution.cpp`): towers at 210°, 330° and 90° with angle and radius trims.

use super::IkFailure;
use crate::motion::config::{boolean, float};
use bench_config::smoothie::reader::ConfigDocument;

/// `PIOVER180` (f32).
const PI_OVER_180: f32 = std::f32::consts::PI / 180.0;

/// The exact firmware message (`print_to_all_consoles`, without the newline).
pub(in crate::motion) const ILLEGAL_MOVE: &str = "ERROR: LinearDelta illegal move. HALTED";

/// Linear delta geometry.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::motion) struct LinearDelta {
    arm_length_squared: f32,
    towers: [[f32; 2]; 3],
    halt_on_error: bool,
    /// `get_optional` values (M665), ascending letters.
    options: Vec<(char, f64)>,
    /// Arm length, arm radius, angle trims and radius offsets (what `set_optional` changes).
    params: (f32, f32, [f32; 3], [f32; 3]),
}

/// `ROUND(x, 4)`.
fn round4(x: f32) -> f32 {
    (x * 1e4).round() / 1e4
}

impl LinearDelta {
    /// `[linear delta]` with the firmware defaults (arm 250, radius 124, no trims, halt on error).
    pub fn from_config(config: &ConfigDocument) -> Self {
        let map = config.section("linear delta").unwrap_or_default();
        let tower =
            |i: usize, what: &str, default: f32| float(&map, &format!("delta_tower{i}_{what}"), default);
        Self::new(
            float(&map, "arm_length", 250.0),
            float(&map, "arm_radius", 124.0),
            [tower(1, "angle", 0.0), tower(2, "angle", 0.0), tower(3, "angle", 0.0)],
            [tower(1, "offset", 0.0), tower(2, "offset", 0.0), tower(3, "offset", 0.0)],
            boolean(&map, "halt_on_error", true),
        )
    }

    /// `init()`: tower positions from the radius, offsets and angle trims.
    pub fn new(
        arm_length: f32,
        arm_radius: f32,
        angle: [f32; 3],
        offset: [f32; 3],
        halt_on_error: bool,
    ) -> Self {
        let base = [210.0_f32, 330.0, 90.0];
        let towers = std::array::from_fn(|i| {
            let r = arm_radius + offset[i];
            let a = (base[i] + angle[i]) * PI_OVER_180;
            [r * a.cos(), r * a.sin()]
        });
        #[allow(clippy::float_cmp, reason = "the firmware reports the trims only when one is not exactly 0")]
        let trimmed = offset.iter().chain(angle.iter()).any(|v| *v != 0.0);
        let mut options = vec![('L', f64::from(arm_length)), ('R', f64::from(arm_radius))];
        if trimmed {
            let letters = [('A', offset[0]), ('B', offset[1]), ('C', offset[2])];
            let angles = [('D', angle[0]), ('E', angle[1]), ('H', angle[2])];
            options.extend(letters.iter().chain(angles.iter()).map(|(c, v)| (*c, f64::from(*v))));
        }
        options.sort_by_key(|(c, _)| *c);
        Self {
            arm_length_squared: arm_length * arm_length,
            towers,
            halt_on_error,
            options,
            params: (arm_length, arm_radius, angle, offset),
        }
    }

    /// `set_optional`: L arm length, R radius, A B C radius offsets, D E H angle trims, then `init()`.
    pub fn set_options(&mut self, options: &[(char, f32)]) {
        let (mut l, mut r, mut angle, mut offset) = self.params;
        for (c, v) in options {
            match c {
                'L' => l = *v,
                'R' => r = *v,
                'A' => offset[0] = *v,
                'B' => offset[1] = *v,
                'C' => offset[2] = *v,
                'D' => angle[0] = *v,
                'E' => angle[1] = *v,
                'H' => angle[2] = *v,
                _ => {}
            }
        }
        *self = Self::new(l, r, angle, offset, self.halt_on_error);
    }

    /// `get_optional` (M665 values), ascending letters.
    pub fn options(&self) -> &[(char, f64)] {
        &self.options
    }

    /// `cartesian_to_actuator`: `sqrt(L² - dx² - dy²) + z` per tower; NaN halts.
    pub fn inverse(&self, c: [f32; 3]) -> Result<[f32; 3], IkFailure> {
        let a: [f32; 3] = std::array::from_fn(|i| {
            let dx = self.towers[i][0] - c[0];
            let dy = self.towers[i][1] - c[1];
            (self.arm_length_squared - dx * dx - dy * dy).sqrt() + c[2]
        });
        if a.iter().any(|v| v.is_nan()) {
            return Err(if self.halt_on_error { IkFailure::Halt(ILLEGAL_MOVE) } else { IkFailure::Skip });
        }
        Ok(a)
    }

    /// `actuator_to_cartesian`: circumcentre method, each coordinate rounded to 4 decimals.
    pub fn forward(&self, a: [f32; 3]) -> [f32; 3] {
        let t: [[f32; 3]; 3] = std::array::from_fn(|i| [self.towers[i][0], self.towers[i][1], a[i]]);
        let sub = |p: [f32; 3], q: [f32; 3]| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
        let dot = |p: [f32; 3], q: [f32; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
        let s12 = sub(t[0], t[1]);
        let s23 = sub(t[1], t[2]);
        let s13 = sub(t[0], t[2]);
        let normal = [
            s12[1] * s23[2] - s12[2] * s23[1],
            s12[2] * s23[0] - s12[0] * s23[2],
            s12[0] * s23[1] - s12[1] * s23[0],
        ];
        let magsq_s12 = dot(s12, s12);
        let magsq_s23 = dot(s23, s23);
        let magsq_s13 = dot(s13, s13);
        let inv_nmag_sq = 1.0 / dot(normal, normal);
        let q = 0.5 * inv_nmag_sq;
        let ca = q * magsq_s23 * dot(s12, s13);
        let cb = -(q * magsq_s13 * dot(s12, s23));
        let cc = q * magsq_s12 * dot(s13, s23);
        let centre: [f32; 3] = std::array::from_fn(|k| t[0][k] * ca + t[1][k] * cb + t[2][k] * cc);
        let r_sq = 0.5 * q * magsq_s12 * magsq_s23 * magsq_s13;
        let dist = (inv_nmag_sq * (self.arm_length_squared - r_sq)).sqrt();
        std::array::from_fn(|k| round4(centre[k] - normal[k] * dist))
    }
}
