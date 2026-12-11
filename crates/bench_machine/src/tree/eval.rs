//! Precomputed evaluation steps. A link pose is `parent · parent_to_joint · motion(value) · origin(child)`; the
//! constant factors are folded at build time so that evaluation does as little arithmetic as the structure
//! allows:
//!
//! - A link whose ancestors are all fixed or prismatic has a constant world rotation. Its step copies that
//!   rotation and adds a translation (`parent.t + offset + value · axis`): no matrix product at all.
//! - A revolute joint under such a link folds the parent's constant rotation into three matrices, so the child
//!   rotation is `A + cos θ · B + sin θ · C` (Rodrigues form) with no matrix product.
//!   When that joint turns about a principal axis with no extra rotation, only two columns of the constant
//!   rotation turn (12 multiplications instead of 27).
//! - Under a moving rotation, a revolute joint about a principal axis with no extra rotation rotates two columns
//!   of the parent matrix (12 multiplications); other joints do one matrix product.
//!
//! Every variant is checked against plain isometry composition (`tests/tree_eval.rs`).
use super::node::{Joint, JointKind};
use super::pose::to_affine;
use bench_types::Isometry3;
use glam::{DAffine3, DMat3, DVec3};

/// Rotation matrices closer than this to each other are treated as equal when folding.
const SAME_ROTATION: f64 = 1e-15;

/// The motion part of one step, with the constant factors folded in.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Local {
    /// Parent rotation constant, joint fixed or prismatic: `(rotation, parent.t + offset + value · axis)`.
    ConstantLinear { rotation: DMat3, offset: DVec3, axis: DVec3 },
    /// Parent rotation constant, revolute joint: rotation `a + cos θ · b + sin θ · c`, translation
    /// `parent.t + d + cos θ · e + sin θ · f` (the parent's rotation is folded into every term).
    ConstantRevolute { a: DMat3, b: DMat3, c: DMat3, d: DVec3, e: DVec3, f: DVec3 },
    /// Parent rotation constant, revolute joint about principal axis `sign · e_index` with no extra rotation:
    /// columns `j` and `k` of the constant `rotation` turn by `sign · θ`; translation
    /// `parent.t + d + cos(sign · θ) · e + sin(sign · θ) · f`.
    ConstantPrincipalRevolute { rotation: DMat3, j: usize, k: usize, sign: f64, d: DVec3, e: DVec3, f: DVec3 },
    /// Constant transform under a moving parent.
    Fixed(DAffine3),
    /// Constant translation, no rotation, under a moving parent.
    FixedShift(DVec3),
    /// `(rotation, base + value · axis)` under a moving parent.
    Prismatic { rotation: DMat3, base: DVec3, axis: DVec3 },
    /// `(identity, base + value · axis)` under a moving parent.
    PrismaticShift { base: DVec3, axis: DVec3 },
    /// Revolute joint about principal axis `index` (sign folded into `sign`), no extra rotation, under a moving
    /// parent: the parent's columns `j = index + 1` and `k = index + 2` (mod 3, precomputed) are rotated;
    /// translation `parent.t + parent · joint_origin + rotated · d`.
    PrincipalRevolute { j: usize, k: usize, sign: f64, joint_origin: DVec3, d: DVec3 },
    /// General revolute joint under a moving parent: local rotation `a + cos θ · b + sin θ · c`, local
    /// translation `d + cos θ · e + sin θ · f`.
    Revolute { a: DMat3, b: DMat3, c: DMat3, d: DVec3, e: DVec3, f: DVec3 },
}

/// One joint of the evaluation order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct EvalStep {
    pub(crate) joint: usize,
    pub(crate) parent: usize,
    pub(crate) child: usize,
    local: Local,
}

/// Rodrigues terms of `R(axis, θ) · m`: `R = cos θ · I + sin θ · [axis]× + (1 − cos θ) · axis axisᵀ`, so
/// `R · m = outer + cos θ · (m − outer) + sin θ · cross` with `outer = axis axisᵀ m` and `cross = [axis]× m`.
fn rodrigues_matrix(axis: DVec3, m: DMat3) -> (DMat3, DMat3, DMat3) {
    let cross_matrix = DMat3::from_cols(
        DVec3::new(0.0, axis.z, -axis.y),
        DVec3::new(-axis.z, 0.0, axis.x),
        DVec3::new(axis.y, -axis.x, 0.0),
    );
    let outer_matrix = DMat3::from_cols(axis * axis.x, axis * axis.y, axis * axis.z);
    let outer = outer_matrix * m;
    (outer, m - outer, cross_matrix * m)
}

/// The vector form of [`rodrigues_matrix`].
fn rodrigues_vector(axis: DVec3, v: DVec3) -> (DVec3, DVec3, DVec3) {
    let outer = axis * axis.dot(v);
    (outer, v - outer, axis.cross(v))
}

/// `Some((index, sign))` when `axis` is `sign · e_index`.
fn principal(axis: DVec3) -> Option<(usize, f64)> {
    let components = axis.to_array();
    let index = (0..3).find(|i| (components[*i].abs() - 1.0).abs() <= SAME_ROTATION)?;
    let others_zero = (0..3).filter(|i| *i != index).all(|i| components[i].abs() <= SAME_ROTATION);
    others_zero.then_some((index, components[index].signum()))
}

impl EvalStep {
    /// Folds `joint` and the origin of its child link. `parent_rotation` is the parent link's world rotation when
    /// it is constant (no revolute joint above it), which removes the matrix product from evaluation.
    #[allow(clippy::many_single_char_names)] // a..f are the Rodrigues terms named in `Local`.
    pub(crate) fn new(
        joint_index: usize,
        joint: &Joint,
        child_origin: &Isometry3,
        parent_rotation: Option<DMat3>,
    ) -> Self {
        let pre = joint.parent_to_joint;
        let rotation = DMat3::from_quat((pre.rotation * child_origin.rotation).normalize());
        let aligned = rotation.abs_diff_eq(DMat3::IDENTITY, SAME_ROTATION);
        let local = match (joint.kind, parent_rotation) {
            (JointKind::Fixed, Some(parent)) => Local::ConstantLinear {
                rotation: parent * rotation,
                offset: parent * pre.transform_point(child_origin.translation),
                axis: DVec3::ZERO,
            },
            (JointKind::Prismatic { axis }, Some(parent)) => Local::ConstantLinear {
                rotation: parent * rotation,
                offset: parent * pre.transform_point(child_origin.translation),
                axis: parent * (pre.rotation * axis),
            },
            (JointKind::Revolute { axis }, Some(parent)) => {
                let axis = (pre.rotation * axis).normalize();
                if let Some((index, sign)) = principal(axis).filter(|_| aligned) {
                    let mut unit = DVec3::ZERO;
                    unit[index] = 1.0;
                    let (d, e, f) = rodrigues_vector(unit, pre.rotation * child_origin.translation);
                    return Self::with_local(
                        joint_index,
                        joint,
                        &Local::ConstantPrincipalRevolute {
                            rotation: parent,
                            j: (index + 1) % 3,
                            k: (index + 2) % 3,
                            sign,
                            d: parent * (pre.translation + d),
                            e: parent * e,
                            f: parent * f,
                        },
                    );
                }
                let (a, b, c) = rodrigues_matrix(axis, rotation);
                let (d, e, f) = rodrigues_vector(axis, pre.rotation * child_origin.translation);
                Local::ConstantRevolute {
                    a: parent * a,
                    b: parent * b,
                    c: parent * c,
                    d: parent * (pre.translation + d),
                    e: parent * e,
                    f: parent * f,
                }
            }
            (JointKind::Fixed, None) => {
                let fixed = to_affine(&pre.compose(child_origin));
                if aligned {
                    Local::FixedShift(fixed.translation)
                } else {
                    Local::Fixed(fixed)
                }
            }
            (JointKind::Prismatic { axis }, None) => {
                let base = pre.transform_point(child_origin.translation);
                let axis = pre.rotation * axis;
                if aligned {
                    Local::PrismaticShift { base, axis }
                } else {
                    Local::Prismatic { rotation, base, axis }
                }
            }
            (JointKind::Revolute { axis }, None) => {
                let axis = (pre.rotation * axis).normalize();
                let d = pre.rotation * child_origin.translation;
                match principal(axis) {
                    Some((index, sign)) if aligned => Local::PrincipalRevolute {
                        j: (index + 1) % 3,
                        k: (index + 2) % 3,
                        sign,
                        joint_origin: pre.translation,
                        d,
                    },
                    _ => {
                        let (a, b, c) = rodrigues_matrix(axis, rotation);
                        let (d, e, f) = rodrigues_vector(axis, d);
                        Local::Revolute { a, b, c, d: pre.translation + d, e, f }
                    }
                }
            }
        };
        Self::with_local(joint_index, joint, &local)
    }

    fn with_local(joint_index: usize, joint: &Joint, local: &Local) -> Self {
        Self {
            joint: joint_index,
            parent: usize::from(joint.parent.0),
            child: usize::from(joint.child.0),
            local: *local,
        }
    }

    /// The child link's world rotation when it is constant (the parent's is and the joint does not rotate).
    pub(crate) fn constant_child_rotation(&self) -> Option<DMat3> {
        match self.local {
            Local::ConstantLinear { rotation, .. } => Some(rotation),
            _ => None,
        }
    }

    /// The part of the child's world rotation that never changes, written once per pose buffer by
    /// [`EvalStep::prefill`] so that [`EvalStep::write`] can skip it: the whole rotation for a linear step under a
    /// constant rotation, the unturned column for a principal revolute under one.
    pub(crate) fn constant_rotation(&self) -> Option<DMat3> {
        match self.local {
            Local::ConstantLinear { rotation, .. } | Local::ConstantPrincipalRevolute { rotation, .. } => {
                Some(rotation)
            }
            _ => None,
        }
    }

    /// Writes the child's world pose into `poses` from its parent's pose there. The constant rotation parts
    /// (see [`EvalStep::constant_rotation`]) must already be in `poses`; only what can change is written.
    #[inline]
    pub(crate) fn write(&self, poses: &mut [DAffine3], value: f64) {
        match &self.local {
            Local::ConstantLinear { offset, axis, .. } => {
                let translation = poses[self.parent].translation + *offset + *axis * value;
                poses[self.child].translation = translation;
            }
            Local::ConstantPrincipalRevolute { rotation, j, k, sign, d, e, f } => {
                let (sin, cos) = (value.to_radians() * *sign).sin_cos();
                let translation = poses[self.parent].translation + *d + *e * cos + *f * sin;
                let child = &mut poses[self.child];
                let column_j = rotation.col(*j);
                let column_k = rotation.col(*k);
                *child.matrix3.col_mut(*j) = column_j * cos + column_k * sin;
                *child.matrix3.col_mut(*k) = column_k * cos - column_j * sin;
                child.translation = translation;
            }
            _ => {
                let pose = self.child_pose(&poses[self.parent], value);
                poses[self.child] = pose;
            }
        }
    }

    /// The world pose of the child link from its parent's pose and the joint value (mm or degrees).
    #[inline]
    pub(crate) fn child_pose(&self, parent: &DAffine3, value: f64) -> DAffine3 {
        match &self.local {
            Local::ConstantLinear { rotation, offset, axis } => {
                DAffine3 { matrix3: *rotation, translation: parent.translation + *offset + *axis * value }
            }
            Local::ConstantRevolute { a, b, c, d, e, f } => {
                let (sin, cos) = value.to_radians().sin_cos();
                DAffine3 {
                    matrix3: *a + *b * cos + *c * sin,
                    translation: parent.translation + *d + *e * cos + *f * sin,
                }
            }
            Local::ConstantPrincipalRevolute { rotation, j, k, sign, d, e, f } => {
                let (sin, cos) = (value.to_radians() * *sign).sin_cos();
                let mut matrix3 = *rotation;
                let column_j = rotation.col(*j);
                let column_k = rotation.col(*k);
                *matrix3.col_mut(*j) = column_j * cos + column_k * sin;
                *matrix3.col_mut(*k) = column_k * cos - column_j * sin;
                DAffine3 { matrix3, translation: parent.translation + *d + *e * cos + *f * sin }
            }
            Local::Fixed(transform) => *parent * *transform,
            Local::FixedShift(shift) => {
                DAffine3 { matrix3: parent.matrix3, translation: parent.transform_point3(*shift) }
            }
            Local::Prismatic { rotation, base, axis } => DAffine3 {
                matrix3: parent.matrix3 * *rotation,
                translation: parent.transform_point3(*base + *axis * value),
            },
            Local::PrismaticShift { base, axis } => DAffine3 {
                matrix3: parent.matrix3,
                translation: parent.transform_point3(*base + *axis * value),
            },
            Local::PrincipalRevolute { j, k, sign, joint_origin, d } => {
                let (sin, cos) = (value.to_radians() * *sign).sin_cos();
                let mut matrix3 = parent.matrix3;
                let column_j = parent.matrix3.col(*j);
                let column_k = parent.matrix3.col(*k);
                *matrix3.col_mut(*j) = column_j * cos + column_k * sin;
                *matrix3.col_mut(*k) = column_k * cos - column_j * sin;
                DAffine3 { translation: parent.transform_point3(*joint_origin) + matrix3 * *d, matrix3 }
            }
            Local::Revolute { a, b, c, d, e, f } => {
                let (sin, cos) = value.to_radians().sin_cos();
                let local_rotation = *a + *b * cos + *c * sin;
                let local_translation = *d + *e * cos + *f * sin;
                DAffine3 {
                    matrix3: parent.matrix3 * local_rotation,
                    translation: parent.transform_point3(local_translation),
                }
            }
        }
    }
}
