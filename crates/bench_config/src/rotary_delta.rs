//! Shared closed-form rotary delta geometry for design checks and runtime motion.
use crate::definition::RotaryDeltaKinematics;

fn tan30() -> f64 {
    1.0 / 3.0_f64.sqrt()
}

impl RotaryDeltaKinematics {
    #[allow(clippy::many_single_char_names)] // the symbols of the published formulas
    /// The arm angle for the point seen in one arm's plane (`delta_calcAngleYZ`).
    fn arm_angle(&self, x: f64, y: f64, z: f64) -> Option<f64> {
        let g = self;
        let y1 = -0.5 * tan30() * g.delta_f;
        let y0 = y - 0.5 * tan30() * g.delta_e;
        let a = (x * x + y0 * y0 + z * z + g.delta_rf * g.delta_rf - g.delta_re * g.delta_re - y1 * y1)
            / (2.0 * z);
        let b = (y1 - y0) / z;
        let d = -(a + b * y1).powi(2) + g.delta_rf * (b * b * g.delta_rf + g.delta_rf);
        if d < 0.0 {
            return None;
        }
        let yj = (y1 - a * b - d.sqrt()) / (b * b + 1.0);
        let zj = a + b * yj;
        Some((-zj / (y1 - yj)).atan().to_degrees() + if yj > y1 { 180.0 } else { 0.0 })
    }

    #[allow(clippy::many_single_char_names)] // the symbols of the published formulas
    /// Lower sphere intersection in firmware Cartesian coordinates. Callers apply their angle limits.
    #[must_use]
    pub fn effector_position(&self, actuators: [f64; 3]) -> Option<[f64; 3]> {
        let g = self;
        let t = (g.delta_f - g.delta_e) * tan30() / 2.0;
        let [a1_rad, a2_rad, a3_rad] = actuators.map(f64::to_radians);
        let y1 = -(t + g.delta_rf * a1_rad.cos());
        let z1 = -g.delta_rf * a1_rad.sin();
        let y2 = (t + g.delta_rf * a2_rad.cos()) * 0.5;
        let x2 = y2 * 3.0_f64.sqrt();
        let z2 = -g.delta_rf * a2_rad.sin();
        let y3 = (t + g.delta_rf * a3_rad.cos()) * 0.5;
        let x3 = -y3 * 3.0_f64.sqrt();
        let z3 = -g.delta_rf * a3_rad.sin();
        let dnm = (y2 - y1) * x3 - (y3 - y1) * x2;
        let w1 = y1 * y1 + z1 * z1;
        let w2 = x2 * x2 + y2 * y2 + z2 * z2;
        let w3 = x3 * x3 + y3 * y3 + z3 * z3;
        let a1 = (z2 - z1) * (y3 - y1) - (z3 - z1) * (y2 - y1);
        let b1 = -((w2 - w1) * (y3 - y1) - (w3 - w1) * (y2 - y1)) / 2.0;
        let a2 = -(z2 - z1) * x3 + (z3 - z1) * x2;
        let b2 = ((w2 - w1) * x3 - (w3 - w1) * x2) / 2.0;
        let a = a1 * a1 + a2 * a2 + dnm * dnm;
        let b = 2.0 * (a1 * b1 + a2 * (b2 - y1 * dnm) - z1 * dnm * dnm);
        let c = (b2 - y1 * dnm).powi(2) + b1 * b1 + dnm * dnm * (z1 * z1 - g.delta_re * g.delta_re);
        let d = b * b - 4.0 * a * c;
        if d < 0.0 {
            return None;
        }
        let z = -0.5 * (b + d.sqrt()) / a;
        let x = (a1 * z + b1) / dnm;
        let y = (a2 * z + b2) / dnm;
        let sign = if g.mirror_xy { -1.0 } else { 1.0 };
        finite([sign * x, sign * y, z - self.z_calc_offset()])
    }

    /// Firmware's outside-elbow inverse. Callers apply their angle limits.
    #[must_use]
    pub fn arm_angles(&self, point: [f64; 3]) -> Option<[f64; 3]> {
        let sign = if self.mirror_xy { -1.0 } else { 1.0 };
        let (x, y, z) = (sign * point[0], sign * point[1], point[2] + self.z_calc_offset());
        let (cos120, sin120) = (-0.5, 3.0_f64.sqrt() / 2.0);
        let angles = [
            self.arm_angle(x, y, z)?,
            self.arm_angle(x * cos120 + y * sin120, y * cos120 - x * sin120, z)?,
            self.arm_angle(x * cos120 - y * sin120, y * cos120 + x * sin120, z)?,
        ];
        finite(angles)
    }

    fn z_calc_offset(&self) -> f64 {
        -(self.delta_z_offset - self.tool_offset - self.delta_ee_offs)
    }
}

fn finite(values: [f64; 3]) -> Option<[f64; 3]> {
    values.iter().all(|value| value.is_finite()).then_some(values)
}
