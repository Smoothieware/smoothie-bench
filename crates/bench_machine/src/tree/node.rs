//! Runtime links and joints of the kinematic tree, and the conversion of definition transforms.
use bench_config::definition::{Shape, Transform};
use bench_types::{Isometry3, JointId, LinkId};
use glam::{DQuat, DVec3};

/// Index of a link; the root is 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinkIndex(pub u16);

/// Index of a joint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JointIndex(pub u16);

/// Joint motion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum JointKind {
    /// Translation along a unit axis (parent link frame), mm.
    Prismatic {
        /// Unit axis.
        axis: DVec3,
    },
    /// Rotation about a unit axis through the parent link frame origin, degrees in definition units.
    Revolute {
        /// Unit axis.
        axis: DVec3,
    },
    /// No motion.
    Fixed,
}

/// Where a joint's value comes from (definition `JointValueSource`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum JointDrive {
    /// Logical axis value, index into `MachineDefinition::axes`.
    Axis(usize),
    /// Solver output, index into the solver layout outputs.
    SolverOutput(usize),
    /// Physical linear delta carriage position, indexed in the solver inputs.
    DeltaCarriage(usize),
    /// Physical rotary delta upper-arm angle, indexed in the solver inputs.
    RotaryDeltaArm(usize),
    /// Fixed value, mm or degrees (before scale and offset).
    Constant(f64),
}

/// A joint between a parent link and a child link.
#[derive(Debug, Clone, PartialEq)]
pub struct Joint {
    /// Definition id.
    pub joint_id: JointId,
    /// Motion.
    pub kind: JointKind,
    /// Link the joint is mounted on.
    pub parent: LinkIndex,
    /// Link the joint carries.
    pub child: LinkIndex,
    /// Static offset from the parent link frame to the joint frame (identity in schema version 1).
    pub parent_to_joint: Isometry3,
    /// Value source.
    pub driven_by: JointDrive,
    /// Multiplier from the source value to the joint value.
    pub scale: f64,
    /// Added after scaling (mm or degrees).
    pub offset: f64,
    /// Joint limits in mm or degrees.
    pub limits: Option<(f64, f64)>,
}

impl Joint {
    /// The joint value (mm or degrees) for a source value.
    #[must_use]
    pub fn value_from(&self, source: f64) -> f64 {
        self.scale * source + self.offset
    }

    /// The joint's own motion for `value` (mm or degrees).
    pub fn motion(&self, value: f64) -> Isometry3 {
        match self.kind {
            JointKind::Prismatic { axis } => {
                Isometry3 { rotation: DQuat::IDENTITY, translation: axis * value }
            }
            JointKind::Revolute { axis } => Isometry3 {
                rotation: DQuat::from_axis_angle(axis, value.to_radians()),
                translation: DVec3::ZERO,
            },
            JointKind::Fixed => Isometry3::IDENTITY,
        }
    }

    /// Whether `value` violates the limits.
    #[must_use]
    pub fn out_of_limits(&self, value: f64) -> bool {
        self.limits.is_some_and(|(min, max)| value < min || value > max)
    }
}

/// A rigid body of the machine.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    /// Definition id.
    pub link_id: LinkId,
    /// Link frame relative to its parent joint frame at joint value zero.
    pub origin: Isometry3,
    /// Joint that carries it (`None` for the root).
    pub parent_joint: Option<JointIndex>,
    /// Shapes kept for bounding boxes (meshes are not loaded here).
    pub shapes: Vec<(Shape, Isometry3)>,
}

impl Link {
    /// Axis-aligned bounds of the primitive shapes in the link frame (corners of each shape's local box,
    /// transformed); mesh files are skipped. `None` without primitives.
    #[must_use]
    pub fn local_bounds(&self) -> Option<(DVec3, DVec3)> {
        let mut bounds: Option<(DVec3, DVec3)> = None;
        for (shape, offset) in &self.shapes {
            let Some(half) = half_extent(shape) else { continue };
            for corner in 0..8_u8 {
                let sign = DVec3::new(
                    if corner & 1 == 0 { -1.0 } else { 1.0 },
                    if corner & 2 == 0 { -1.0 } else { 1.0 },
                    if corner & 4 == 0 { -1.0 } else { 1.0 },
                );
                let p = offset.transform_point(half * sign);
                bounds = Some(bounds.map_or((p, p), |(lo, hi)| (lo.min(p), hi.max(p))));
            }
        }
        bounds
    }
}

/// Half extents of a primitive shape centred on its frame; `None` for meshes.
fn half_extent(shape: &Shape) -> Option<DVec3> {
    match shape {
        Shape::Box { size } => Some(DVec3::from_array(*size) * 0.5),
        Shape::Cylinder { radius, height } => Some(DVec3::new(*radius, *radius, height * 0.5)),
        Shape::Sphere { radius } => Some(DVec3::splat(*radius)),
        Shape::Capsule { radius, height } => Some(DVec3::new(*radius, *radius, height * 0.5 + radius)),
        Shape::TrianglePrism { side, height } => {
            Some(DVec3::new(side * 0.5, side / 3.0_f64.sqrt(), height * 0.5))
        }
        Shape::MeshFile { .. } => None,
    }
}

/// A definition `Transform` (translation in mm, then XYZ intrinsic Euler rotation in degrees) as an isometry:
/// `R = Rx(a) · Ry(b) · Rz(c)`.
pub fn transform_to_isometry(transform: &Transform) -> Isometry3 {
    let [a, b, c] = transform.rotation_euler_deg;
    let rotation = DQuat::from_rotation_x(a.to_radians())
        * DQuat::from_rotation_y(b.to_radians())
        * DQuat::from_rotation_z(c.to_radians());
    Isometry3 { rotation, translation: DVec3::from_array(transform.translation) }
}
