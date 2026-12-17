//! Rotary delta (`RotaryDeltaSolution.cpp`, `double` maths); actuator positions are arm angles in degrees.

use super::IkFailure;
use crate::motion::config::{boolean, double, float};
use bench_config::smoothie::reader::SectionMap;

/// Exact firmware messages (without the newline).
const ILLEGAL_MOVE: &str = "Error: RotaryDelta illegal move. HALTED";
const OUT_OF_RANGE: &str = "Error: rdelta actuator out of range. HALTED";

/// Rotary delta geometry.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::motion) struct RotaryDelta {
    e: f64,
    f: f64,
    re: f64,
    rf: f64,
    z_calc_offset: f64,
    min_angle: f32,
    max_angle: f32,
    mirror_xy: bool,
    halt_on_error: bool,
    /// `get_optional` values (M665), ascending letters.
    options: Vec<(char, f64)>,
}

/// `sqrt(3)/2`, `1/sqrt(3)`, `sqrt(3)`.
fn constants() -> (f64, f64, f64) {
    let sqrt3 = 3.0_f64.sqrt();
    (sqrt3 / 2.0, 1.0 / sqrt3, sqrt3)
}

impl RotaryDelta {
    /// `[rotary delta]` with the firmware defaults.
    pub fn from_map(map: &SectionMap) -> Self {
        let z_offset = double(map, "delta_z_offset", 290.7);
        let ee_offs = double(map, "delta_ee_offs", 15.0);
        let tool_offset = double(map, "delta_tool_offset", 30.5);
        let e = double(map, "delta_e", 131.636);
        let f = double(map, "delta_f", 190.526);
        let re = double(map, "delta_re", 270.0);
        let rf = double(map, "delta_rf", 90.0);
        // arm_options_t holds floats.
        let options =
            [('A', e), ('B', f), ('C', re), ('D', rf), ('E', z_offset), ('H', tool_offset), ('I', ee_offs)]
                .map(|(c, v)| (c, f64::from(v as f32)))
                .to_vec();
        Self {
            e,
            f,
            re,
            rf,
            z_calc_offset: -(z_offset - tool_offset - ee_offs),
            min_angle: float(map, "min_angle", -45.0),
            max_angle: float(map, "max_angle", 70.0),
            mirror_xy: boolean(map, "delta_mirror_xy", true),
            halt_on_error: boolean(map, "halt_on_error", true),
            options,
        }
    }

    /// `set_optional`: A e, B f, C re, D rf, E z offset, I end-effector offset, H tool offset, then `init()`
    /// (W, the debug flag, changes nothing here).
    pub fn set_options(&mut self, options: &[(char, f32)]) {
        let get = |letter: char| self.options.iter().find(|(c, _)| *c == letter).map_or(0.0, |(_, v)| *v);
        let (mut z_offset, mut tool_offset, mut ee_offs) = (get('E'), get('H'), get('I'));
        for (c, v) in options {
            let v = f64::from(*v);
            match c {
                'A' => self.e = v,
                'B' => self.f = v,
                'C' => self.re = v,
                'D' => self.rf = v,
                'E' => z_offset = v,
                'I' => ee_offs = v,
                'H' => tool_offset = v,
                _ => {}
            }
        }
        self.z_calc_offset = -(z_offset - tool_offset - ee_offs);
        #[allow(clippy::cast_possible_truncation)]
        let float = |v: f64| f64::from(v as f32);
        self.options = [
            ('A', self.e),
            ('B', self.f),
            ('C', self.re),
            ('D', self.rf),
            ('E', z_offset),
            ('H', tool_offset),
            ('I', ee_offs),
        ]
        .map(|(c, v)| (c, float(v)))
        .to_vec();
    }

    /// `get_optional` (M665 values), ascending letters.
    pub fn options(&self) -> &[(char, f64)] {
        &self.options
    }

    /// `delta_calcAngleYZ`.
    fn angle_yz(&self, x0: f64, y0: f64, z0: f64) -> Option<f64> {
        let (_, tan30, _) = constants();
        let y1 = -0.5 * tan30 * self.f;
        let y0 = y0 - 0.5 * tan30 * self.e;
        let a = (x0 * x0 + y0 * y0 + z0 * z0 + self.rf * self.rf - self.re * self.re - y1 * y1) / (2.0 * z0);
        let b = (y1 - y0) / z0;
        let d = -(a + b * y1) * (a + b * y1) + self.rf * (b * b * self.rf + self.rf);
        if d < 0.0 {
            return None;
        }
        let yj = (y1 - a * b - d.sqrt()) / (b * b + 1.0);
        let zj = a + b * yj;
        Some(180.0 * (-zj / (y1 - yj)).atan() / std::f64::consts::PI + if yj > y1 { 180.0 } else { 0.0 })
    }

    /// `cartesian_to_actuator`.
    pub fn inverse(&self, c: [f32; 3], homed: bool) -> Result<[f32; 3], IkFailure> {
        let (sin120, _, _) = constants();
        let cos120 = -0.5;
        let (mut x0, mut y0) = (f64::from(c[0]), f64::from(c[1]));
        if self.mirror_xy {
            x0 = -x0;
            y0 = -y0;
        }
        let z = f64::from(c[2]) + self.z_calc_offset;
        let angles = self.angle_yz(x0, y0, z).and_then(|a| {
            let b = self.angle_yz(x0 * cos120 + y0 * sin120, y0 * cos120 - x0 * sin120, z)?;
            let g = self.angle_yz(x0 * cos120 - y0 * sin120, y0 * cos120 + x0 * sin120, z)?;
            Some([a as f32, b as f32, g as f32])
        });
        let Some(angles) = angles else {
            return Err(if self.halt_on_error { IkFailure::Halt(ILLEGAL_MOVE) } else { IkFailure::Skip });
        };
        if self.halt_on_error && homed && angles.iter().any(|a| *a < self.min_angle || *a > self.max_angle) {
            return Err(IkFailure::Halt(OUT_OF_RANGE));
        }
        Ok(angles)
    }

    /// `actuator_to_cartesian` (`delta_calcForward`); `None` when the discriminant is negative.
    #[allow(clippy::many_single_char_names, reason = "the firmware's names")]
    pub fn forward(&self, a: [f32; 3]) -> Option<[f32; 3]> {
        let (_, tan30, tan60) = constants();
        let sin30 = 0.5;
        let t = (self.f - self.e) * tan30 / 2.0;
        let rad = std::f64::consts::PI / 180.0;
        let (t1, t2, t3) = (f64::from(a[0]) * rad, f64::from(a[1]) * rad, f64::from(a[2]) * rad);
        let y1 = -(t + self.rf * t1.cos());
        let z1 = -self.rf * t1.sin();
        let y2 = (t + self.rf * t2.cos()) * sin30;
        let x2 = y2 * tan60;
        let z2 = -self.rf * t2.sin();
        let y3 = (t + self.rf * t3.cos()) * sin30;
        let x3 = -y3 * tan60;
        let z3 = -self.rf * t3.sin();
        let dnm = (y2 - y1) * x3 - (y3 - y1) * x2;
        let w1 = y1 * y1 + z1 * z1;
        let w2 = x2 * x2 + y2 * y2 + z2 * z2;
        let w3 = x3 * x3 + y3 * y3 + z3 * z3;
        let a1 = (z2 - z1) * (y3 - y1) - (z3 - z1) * (y2 - y1);
        let b1 = -((w2 - w1) * (y3 - y1) - (w3 - w1) * (y2 - y1)) / 2.0;
        let a2 = -(z2 - z1) * x3 + (z3 - z1) * x2;
        let b2 = ((w2 - w1) * x3 - (w3 - w1) * x2) / 2.0;
        let qa = a1 * a1 + a2 * a2 + dnm * dnm;
        let qb = 2.0 * (a1 * b1 + a2 * (b2 - y1 * dnm) - z1 * dnm * dnm);
        let qc = (b2 - y1 * dnm) * (b2 - y1 * dnm) + b1 * b1 + dnm * dnm * (z1 * z1 - self.re * self.re);
        let d = qb * qb - 4.0 * qa * qc;
        if d < 0.0 {
            return None;
        }
        let z0 = -0.5 * (qb + d.sqrt()) / qa;
        let x0 = (a1 * z0 + b1) / dnm;
        let y0 = (a2 * z0 + b2) / dnm;
        let z0 = z0 - self.z_calc_offset;
        let (x, y) = if self.mirror_xy { (-x0, -y0) } else { (x0, y0) };
        Some([x as f32, y as f32, z0 as f32])
    }
}
