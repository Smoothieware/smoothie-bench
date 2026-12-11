//! `TreePose`: the world pose (machine frame) of every link for one set of joint values. Reused between
//! evaluations so that evaluation never allocates. Poses are kept as rotation matrices plus translations, which
//! compose about twice as fast as quaternions; [`TreePose::link`] converts one link to an [`Isometry3`].
use super::node::LinkIndex;
use bench_types::Isometry3;
use glam::{DAffine3, DQuat};

/// Per-link world poses, indexed by [`LinkIndex`].
#[derive(Debug, Clone, PartialEq)]
pub struct TreePose {
    pub(crate) poses: Vec<DAffine3>,
    /// Joint values of the last incremental evaluation (per joint).
    pub(crate) values: Vec<f64>,
    /// Per link: recomputed by the last incremental evaluation.
    pub(crate) dirty: Vec<bool>,
    /// `poses` and `values` agree (set by an incremental evaluation, cleared by a full one).
    pub(crate) cache_valid: bool,
    /// Id of the tree whose constant rotations (and root pose) are written in `poses`; 0 when none are.
    pub(crate) constants_of: u64,
}

impl TreePose {
    /// A pose buffer for `links` links, all at the identity.
    #[must_use]
    pub fn with_links(links: usize) -> Self {
        Self {
            poses: vec![DAffine3::IDENTITY; links],
            values: Vec::new(),
            dirty: Vec::new(),
            cache_valid: false,
            constants_of: 0,
        }
    }

    /// Number of links.
    #[must_use]
    pub fn len(&self) -> usize {
        self.poses.len()
    }

    /// Whether the buffer holds no link.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.poses.is_empty()
    }

    /// The pose of one link as a rotation matrix and translation.
    pub fn link_affine(&self, link: LinkIndex) -> DAffine3 {
        self.poses[usize::from(link.0)]
    }

    /// The pose of one link.
    pub fn link(&self, link: LinkIndex) -> Isometry3 {
        to_isometry(&self.poses[usize::from(link.0)])
    }

    /// Writes every link pose into `out` (same length).
    pub fn write_isometries(&self, out: &mut [Isometry3]) {
        for (pose, slot) in self.poses.iter().zip(out.iter_mut()) {
            *slot = to_isometry(pose);
        }
    }
}

/// A rigid transform as a rotation matrix and translation.
pub fn to_affine(isometry: &Isometry3) -> DAffine3 {
    DAffine3::from_rotation_translation(isometry.rotation, isometry.translation)
}

/// A rotation matrix and translation as a rigid transform (the matrix must be a rotation).
pub fn to_isometry(affine: &DAffine3) -> Isometry3 {
    Isometry3 { rotation: DQuat::from_mat3(&affine.matrix3).normalize(), translation: affine.translation }
}
