//! Morgan SCARA (`MorganSCARASolution.cpp`): out-of-reach targets are clamped, never refused.

use crate::motion::config::float;
use bench_config::smoothie::reader::SectionMap;

/// `180 / 3.14159265359f`.
const DEG_PER_RAD: f32 = 180.0 / std::f32::consts::PI;

/// Morgan SCARA geometry.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::motion) struct Morgan {
    arm1: f32,
    arm2: f32,
    offset_x: f32,
    offset_y: f32,
    scaling_x: f32,
    scaling_y: f32,
    undefined_min: f32,
    undefined_max: f32,
}

/// `ROUND(x, 7)`.
fn round7(x: f32) -> f32 {
    (x * 1e7).round() / 1e7
}

impl Morgan {
    /// `[morgan scara]` with the firmware defaults.
    pub fn from_map(map: &SectionMap) -> Self {
        Self {
            arm1: float(map, "arm1_length", 150.0),
            arm2: float(map, "arm2_length", 150.0),
            offset_x: float(map, "morgan_offset_x", 100.0),
            offset_y: float(map, "morgan_offset_y", -60.0),
            scaling_x: float(map, "morgan_scaling_x", 1.0),
            scaling_y: float(map, "morgan_scaling_y", 1.0),
            undefined_min: float(map, "morgan_undefined_min", 0.95),
            undefined_max: float(map, "morgan_undefined_max", 0.95),
        }
    }

    /// `set_optional`: L P arm lengths, X Y offsets, A B scaling, D E undefined limits.
    pub fn set_options(&mut self, options: &[(char, f32)]) {
        for (c, v) in options {
            match c {
                'L' => self.arm1 = *v,
                'P' => self.arm2 = *v,
                'X' => self.offset_x = *v,
                'Y' => self.offset_y = *v,
                'A' => self.scaling_x = *v,
                'B' => self.scaling_y = *v,
                'D' => self.undefined_min = *v,
                'E' => self.undefined_max = *v,
                _ => {}
            }
        }
    }

    /// `get_optional` (M665 values), ascending letters.
    pub fn options(&self) -> Vec<(char, f64)> {
        let mut options = vec![
            ('L', self.arm1),
            ('P', self.arm2),
            ('X', self.offset_x),
            ('Y', self.offset_y),
            ('A', self.scaling_x),
            ('B', self.scaling_y),
            ('D', self.undefined_min),
            ('E', self.undefined_max),
        ];
        options.sort_by_key(|(c, _)| *c);
        options.into_iter().map(|(c, v)| (c, f64::from(v))).collect()
    }

    /// `cartesian_to_actuator`: arm angles in degrees, Z straight through.
    #[allow(clippy::float_cmp, reason = "the firmware compares the two arm lengths exactly")]
    pub fn inverse(&self, c: [f32; 3]) -> [f32; 3] {
        let px = (c[0] - self.offset_x) * self.scaling_x;
        let py = c[1] * self.scaling_y - self.offset_y;
        let l1sq = self.arm1 * self.arm1;
        let mut c2 = if self.arm1 == self.arm2 {
            (px * px + py * py - 2.0 * l1sq) / (2.0 * l1sq)
        } else {
            (px * px + py * py - l1sq - self.arm2 * self.arm2) / (2.0 * l1sq)
        };
        if c2 > self.undefined_max {
            c2 = self.undefined_max;
        } else if c2 < -self.undefined_min {
            c2 = -self.undefined_min;
        }
        let s2 = (1.0 - c2 * c2).sqrt();
        let k1 = self.arm1 + self.arm2 * c2;
        let k2 = self.arm2 * s2;
        let theta = -(px.atan2(py) - k1.atan2(k2));
        let psi = s2.atan2(c2);
        [theta * DEG_PER_RAD, (theta + psi) * DEG_PER_RAD, c[2]]
    }

    /// `actuator_to_cartesian`, rounded to 7 decimals.
    pub fn forward(&self, a: [f32; 3]) -> [f32; 3] {
        let ar = a[0] / DEG_PER_RAD;
        let br = a[1] / DEG_PER_RAD;
        let y1 = ar.sin() * self.arm1;
        let y2 = br.sin() * self.arm2 + y1;
        let x = ((ar.cos() * self.arm1) + (br.cos() * self.arm2)) / self.scaling_x + self.offset_x;
        let y = (y2 + self.offset_y) / self.scaling_y;
        [round7(x), round7(y), round7(a[2])]
    }
}
