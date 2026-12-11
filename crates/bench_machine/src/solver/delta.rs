//! Linear delta (spec 03 3.3.3, firmware `LinearDeltaSolution.cpp`): three vertical towers; each carriage height
//! is `z + sqrt(L² - dx² - dy²)`, and the effector is the lower intersection of the three arm spheres.
use super::composite::{finite, Core3};
use super::{SolverError, SolverKind};
use bench_config::definition::DeltaKinematics;
use glam::{DVec2, DVec3};

/// The fixed tower angles of the firmware, degrees: front left, front right, back.
const TOWER_ANGLES_DEG: [f64; 3] = [210.0, 330.0, 90.0];

/// Linear delta geometry.
#[derive(Debug, Clone, PartialEq)]
pub struct DeltaCore {
    arm_length: f64,
    towers: [DVec2; 3],
    /// Physical endstop mounting error per tower (bench only).
    height_offset: [f64; 3],
    /// Tool offset in the effector plane (bench only).
    effector: DVec2,
    /// The tower positions and squared arm length exactly as the firmware computes them in `float`.
    firmware: FirmwareGeometry,
}

/// `LinearDeltaSolution::init` in single precision.
#[derive(Debug, Clone, PartialEq)]
struct FirmwareGeometry {
    towers: [[f32; 2]; 3],
    arm_length_squared: f32,
}

impl FirmwareGeometry {
    /// The firmware's `PIOVER180` constant.
    const PI_OVER_180: f32 = 0.017_453_292;

    fn new(def: &DeltaKinematics) -> Self {
        #[allow(clippy::cast_possible_truncation)] // the firmware reads its settings as `float`
        let f = |v: f64| v as f32;
        let towers = std::array::from_fn(|i| {
            let radius = f(def.tower_radius) + f(def.tower_radius_trim[i]);
            let angle = (f(TOWER_ANGLES_DEG[i]) + f(def.tower_angle_trim_deg[i])) * Self::PI_OVER_180;
            [radius * angle.cos(), radius * angle.sin()]
        });
        let arm = f(def.arm_length);
        Self { towers, arm_length_squared: arm * arm }
    }
}

/// Firmware `Vector3` helpers, same operation order (`magsq` is `powf(x, 2)`, exactly `x * x`).
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn magsq3(a: [f32; 3]) -> f32 {
    a[0] * a[0] + a[1] * a[1] + a[2] * a[2]
}
/// The firmware's `ROUND(x, 4)`.
fn round4(x: f32) -> f32 {
    (x * 1e4).round() / 1e4
}

impl DeltaCore {
    /// The core of a definition.
    ///
    /// # Errors
    /// `NonFinite` for non-finite geometry, `Singular` when the towers are collinear or the arms do not reach.
    pub fn new(def: &DeltaKinematics) -> Result<Self, SolverError> {
        let towers = std::array::from_fn(|i| {
            let angle = (TOWER_ANGLES_DEG[i] + def.tower_angle_trim_deg[i]).to_radians();
            DVec2::from_angle(angle) * (def.tower_radius + def.tower_radius_trim[i])
        });
        let core = Self {
            arm_length: def.arm_length,
            towers,
            height_offset: def.carriage_height_offset,
            effector: DVec2::from_array(def.effector_offset),
            firmware: FirmwareGeometry::new(def),
        };
        let values = [def.arm_length, def.tower_radius, core.effector.x, core.effector.y];
        if !values.iter().chain(&def.carriage_height_offset).all(|v| v.is_finite())
            || !core.towers.iter().all(|t| t.is_finite())
        {
            return Err(SolverError::NonFinite);
        }
        let area = (core.towers[1] - core.towers[0]).perp_dot(core.towers[2] - core.towers[0]).abs();
        if area < 1e-6 || def.arm_length <= core.towers.iter().map(|t| t.length()).fold(0.0, f64::max) {
            return Err(SolverError::Singular { condition: f64::INFINITY });
        }
        Ok(core)
    }

    /// What the board's firmware reports for `actuators` (mm of carriage height, no bench offsets): a line-by-line
    /// mirror of `LinearDeltaSolution::actuator_to_cartesian` in `float`, including its 4-decimal rounding. The
    /// machine model keeps the `f64` [`Core3::forward`]; this is for reproducing the board's own numbers.
    #[must_use]
    pub fn forward_firmware(&self, actuators: [f32; 3]) -> [f32; 3] {
        let [t1, t2, t3] = self.firmware.towers;
        let tower1 = [t1[0], t1[1], actuators[0]];
        let tower2 = [t2[0], t2[1], actuators[1]];
        let tower3 = [t3[0], t3[1], actuators[2]];
        let s12 = sub3(tower1, tower2);
        let s23 = sub3(tower2, tower3);
        let s13 = sub3(tower1, tower3);
        let normal = cross3(s12, s23);
        let (magsq_s12, magsq_s23, magsq_s13) = (magsq3(s12), magsq3(s23), magsq3(s13));
        let inv_nmag_sq = 1.0 / magsq3(normal);
        let q = 0.5 * inv_nmag_sq;
        let a = q * magsq_s23 * dot3(s12, s13);
        let b = -(q * magsq_s13 * dot3(s12, s23)); // the firmware multiplies by -1.0, which is exact
        let c = q * magsq_s12 * dot3(s13, s23);
        let circumcenter = [
            t1[0] * a + t2[0] * b + t3[0] * c,
            t1[1] * a + t2[1] * b + t3[1] * c,
            actuators[0] * a + actuators[1] * b + actuators[2] * c,
        ];
        let r_sq = 0.5 * q * magsq_s12 * magsq_s23 * magsq_s13;
        let dist = (inv_nmag_sq * (self.firmware.arm_length_squared - r_sq)).sqrt();
        std::array::from_fn(|i| round4(circumcenter[i] - normal[i] * dist))
    }

    fn heights(&self, point: DVec3) -> Result<[f64; 3], SolverError> {
        let mut out = [0.0; 3];
        for (height, tower) in out.iter_mut().zip(self.towers) {
            let radicand = self.arm_length * self.arm_length - (point.truncate() - tower).length_squared();
            if radicand < 0.0 {
                return Err(SolverError::Unreachable(
                    "the point is farther from a tower than the arm reaches",
                ));
            }
            *height = point.z + radicand.sqrt();
        }
        Ok(out)
    }
}

impl Core3 for DeltaCore {
    fn kind(&self) -> SolverKind {
        SolverKind::LinearDelta
    }

    #[allow(clippy::many_single_char_names)] // the symbols of the published formulas
    fn forward(&self, actuators: [f64; 3]) -> Result<[f64; 3], SolverError> {
        let centre: [DVec3; 3] =
            std::array::from_fn(|i| self.towers[i].extend(actuators[i] + self.height_offset[i]));
        let ab = centre[1] - centre[0];
        let ac = centre[2] - centre[0];
        let d = ab.length();
        let ex = ab / d;
        let i = ex.dot(ac);
        let ey = (ac - i * ex).normalize();
        let ez = ex.cross(ey);
        let j = ey.dot(ac);
        let x = d / 2.0;
        let y = (i * i + j * j) / (2.0 * j) - (i / j) * x;
        let below = self.arm_length * self.arm_length - x * x - y * y;
        if below < 0.0 {
            return Err(SolverError::Unreachable("the arm spheres of these carriage heights do not meet"));
        }
        // The solution under the carriages, whichever way the tower order turns `ez`.
        let z = below.sqrt() * if ez.z >= 0.0 { -1.0 } else { 1.0 };
        let p = centre[0] + x * ex + y * ey + z * ez + self.effector.extend(0.0);
        finite(p.to_array(), "degenerate carriage positions")
    }

    fn inverse(&self, point: [f64; 3]) -> Result<[f64; 3], SolverError> {
        let heights = self.heights(DVec3::from_array(point) - self.effector.extend(0.0))?;
        Ok(std::array::from_fn(|i| heights[i] - self.height_offset[i]))
    }

    fn firmware_origin(&self) -> [f64; 3] {
        // The firmware knows neither the mounting errors nor the effector offset.
        self.heights(DVec3::ZERO).unwrap_or([0.0; 3])
    }
}
