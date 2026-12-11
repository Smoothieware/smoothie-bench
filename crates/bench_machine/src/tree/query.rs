//! Named frames of the tree (`base`, `tool_tip`, `table`, `part_frame`, every attachment) and their lookups.
use super::node::LinkIndex;
use super::pose::TreePose;
use super::KinematicTree;
use bench_types::Isometry3;
use glam::DVec3;

/// Index of a named frame. The first four are fixed for every machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NamedFrameId(pub u16);

impl NamedFrameId {
    /// The machine base (root link frame).
    pub const BASE: Self = Self(0);
    /// The active tool mount's tool tip.
    pub const TOOL_TIP: Self = Self(1);
    /// The link carrying the part (its frame, no mount offset).
    pub const TABLE: Self = Self(2);
    /// The part frame (workpiece mount).
    pub const PART_FRAME: Self = Self(3);
}

/// A frame fixed to a link.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NamedFrame {
    /// Carrying link.
    pub link: LinkIndex,
    /// Pose relative to the link frame.
    pub offset: Isometry3,
    /// Direction of interest in the frame (tool axis for tool mounts, −Z otherwise), unit length.
    pub axis: DVec3,
}

impl KinematicTree {
    /// The id of a named frame (`base`, `tool_tip`, `table`, `part_frame`, or an attachment's reference id).
    #[must_use]
    pub fn named(&self, name: &str) -> Option<NamedFrameId> {
        self.named.get(name).copied()
    }

    /// The definition of a named frame.
    #[must_use]
    pub fn named_frame(&self, id: NamedFrameId) -> &NamedFrame {
        &self.frames[usize::from(id.0)]
    }

    /// World pose of a named frame.
    pub fn frame(&self, pose: &TreePose, id: NamedFrameId) -> Isometry3 {
        let frame = self.named_frame(id);
        pose.link(frame.link).compose(&frame.offset)
    }

    /// World pose of the tool tip.
    pub fn tool_tip(&self, pose: &TreePose) -> Isometry3 {
        self.frame(pose, NamedFrameId::TOOL_TIP)
    }

    /// Tool direction in the machine frame (unit vector).
    #[must_use]
    pub fn tool_axis(&self, pose: &TreePose) -> DVec3 {
        let frame = self.named_frame(NamedFrameId::TOOL_TIP);
        self.tool_tip(pose).transform_vector(frame.axis)
    }

    /// World pose of the part frame.
    pub fn part_frame(&self, pose: &TreePose) -> Isometry3 {
        self.frame(pose, NamedFrameId::PART_FRAME)
    }

    /// World pose of the link carrying the part.
    pub fn bed_frame(&self, pose: &TreePose) -> Isometry3 {
        self.frame(pose, NamedFrameId::TABLE)
    }

    /// Tool tip pose expressed in the part frame.
    pub fn tool_in_part(&self, pose: &TreePose) -> Isometry3 {
        self.part_frame(pose).inverse().compose(&self.tool_tip(pose))
    }
}
