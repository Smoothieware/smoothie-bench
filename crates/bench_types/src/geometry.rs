//! Rigid transforms in double precision.
use glam::{DAffine3, DQuat, DVec3};

/// Rigid transform (rotation plus translation).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[must_use]
pub struct Isometry3 {
    /// Rotation part.
    pub rotation: DQuat,
    /// Translation part.
    pub translation: DVec3,
}

impl Isometry3 {
    /// The identity transform.
    pub const IDENTITY: Isometry3 = Isometry3 { rotation: DQuat::IDENTITY, translation: DVec3::ZERO };

    /// `self` applied after `other`.
    pub fn compose(&self, other: &Isometry3) -> Isometry3 {
        Isometry3 {
            rotation: self.rotation * other.rotation,
            translation: self.rotation * other.translation + self.translation,
        }
    }

    /// The inverse transform.
    pub fn inverse(&self) -> Isometry3 {
        let inv = self.rotation.inverse();
        Isometry3 { rotation: inv, translation: -(inv * self.translation) }
    }

    /// Transforms a point.
    pub fn transform_point(&self, p: DVec3) -> DVec3 {
        self.rotation * p + self.translation
    }

    /// Transforms a direction vector.
    pub fn transform_vector(&self, v: DVec3) -> DVec3 {
        self.rotation * v
    }

    /// Interpolates (slerp for rotation, lerp for translation).
    pub fn lerp_slerp(&self, other: &Isometry3, t: f64) -> Isometry3 {
        Isometry3 {
            rotation: self.rotation.slerp(other.rotation, t),
            translation: self.translation.lerp(other.translation, t),
        }
    }

    /// As a glam affine transform.
    pub fn to_affine(&self) -> DAffine3 {
        DAffine3::from_rotation_translation(self.rotation, self.translation)
    }
}
