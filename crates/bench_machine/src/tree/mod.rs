//! Stage B kinematic tree (spec 03 section 3.4, plan 03 step 3.5): links connected by fixed, prismatic and
//! revolute joints, validated once at build and evaluated in one pass in topological order without allocation.
mod eval;
pub mod node;
pub mod pose;
pub mod query;

pub use node::{transform_to_isometry, Joint, JointDrive, JointIndex, JointKind, Link, LinkIndex};
pub use pose::{to_affine, to_isometry, TreePose};
pub use query::{NamedFrame, NamedFrameId};

use bench_config::definition::{self as def, Attachment, JointValueSource};
use bench_config::MachineDefinition;
use bench_types::Isometry3;
use glam::DVec3;
use std::collections::HashMap;
use std::sync::Arc;
use thiserror::Error;

/// Why a tree definition cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TreeError {
    /// The root link does not exist.
    #[error("root link `{0}` does not exist")]
    UnknownRoot(String),
    /// The root names a parent joint.
    #[error("root link `{0}` has a parent joint")]
    RootHasParent(String),
    /// A second parentless link carries joints.
    #[error("link `{0}` has no parent joint but is not the root")]
    MultipleRoots(String),
    /// A parentless link that nothing hangs from and that is not the root.
    #[error("link `{0}` is not connected to the tree")]
    OrphanLink(String),
    /// A link is part of (or hangs below) a cycle.
    #[error("link `{0}` is in a cycle")]
    Cycle(String),
    /// Two links or two joints share an id.
    #[error("duplicate id `{0}`")]
    Duplicate(String),
    /// A link names a joint that does not exist.
    #[error("link `{link}` names unknown joint `{joint}`")]
    UnknownJoint {
        /// Link.
        link: String,
        /// Joint.
        joint: String,
    },
    /// A joint names a parent link that does not exist.
    #[error("joint `{joint}` names unknown parent link `{link}`")]
    UnknownLink {
        /// Joint.
        joint: String,
        /// Link.
        link: String,
    },
    /// Two links name the same parent joint.
    #[error("joint `{0}` carries two links")]
    JointWithTwoChildren(String),
    /// No link names the joint.
    #[error("joint `{0}` carries no link")]
    JointWithoutChild(String),
    /// A joint axis has zero length or is not finite.
    #[error("joint `{0}` has a zero or non-finite axis")]
    BadAxis(String),
    /// A joint names an axis the definition does not have.
    #[error("joint `{joint}` is driven by unknown axis `{axis}`")]
    UnknownAxis {
        /// Joint.
        joint: String,
        /// Axis letter.
        axis: char,
    },
    /// A joint names a solver output that does not exist.
    #[error("joint `{joint}` is driven by unknown solver output `{output}`")]
    UnknownSolverOutput {
        /// Joint.
        joint: String,
        /// Output.
        output: String,
    },
    /// A joint names a carriage outside the linear delta's three declared towers.
    #[error("joint `{joint}` is driven by unavailable linear delta tower {tower}")]
    UnknownDeltaTower {
        /// Joint.
        joint: String,
        /// Zero-based tower number.
        tower: u8,
    },
    /// A joint names an unavailable rotary delta arm.
    #[error("joint `{joint}` is driven by unavailable rotary delta arm {arm}")]
    UnknownRotaryDeltaArm {
        /// Joint.
        joint: String,
        /// Zero-based arm number.
        arm: u8,
    },
    /// Peripheral-driven joints arrive with the peripheral models (M9).
    #[error("joint `{0}` is driven by a peripheral, which is not supported yet")]
    UnsupportedDrive(String),
    /// More than 65 535 links or joints.
    #[error("tree too large")]
    TooLarge,
    /// No tool mount exists, so there is no tool tip.
    #[error("the machine has no tool mount")]
    MissingToolMount,
}

/// Source of [`KinematicTree`] ids; starts at 1 because 0 marks a pose buffer without constants.
static NEXT_TREE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// The validated tree.
#[derive(Debug, Clone)]
pub struct KinematicTree {
    links: Vec<Link>,
    joints: Vec<Joint>,
    steps: Vec<eval::EvalStep>,
    /// Process-unique id (never 0), so a pose buffer knows whose constant parts it holds.
    id: u64,
    root_origin: glam::DAffine3,
    frames: Vec<NamedFrame>,
    named: HashMap<Arc<str>, NamedFrameId>,
}

impl KinematicTree {
    /// Links; index 0 is the root.
    #[must_use]
    pub fn links(&self) -> &[Link] {
        &self.links
    }

    /// Joints.
    #[must_use]
    pub fn joints(&self) -> &[Joint] {
        &self.joints
    }

    /// Index of a link by id.
    #[must_use]
    pub fn link_index(&self, id: &str) -> Option<LinkIndex> {
        self.links.iter().position(|l| l.link_id.as_str() == id).map(|i| LinkIndex(i as u16))
    }

    /// Index of a joint by id.
    #[must_use]
    pub fn joint_index(&self, id: &str) -> Option<JointIndex> {
        self.joints.iter().position(|j| j.joint_id.as_str() == id).map(|i| JointIndex(i as u16))
    }

    /// A pose buffer sized for this tree.
    #[must_use]
    pub fn new_pose(&self) -> TreePose {
        TreePose::with_links(self.links.len())
    }

    /// Per-joint values (mm or degrees) from logical axis values and solver outputs.
    pub fn joint_values(&self, axes: &[f64], solver_outputs: &[f64], solver_inputs: &[f64], out: &mut [f64]) {
        for (joint, slot) in self.joints.iter().zip(out.iter_mut()) {
            let source = match joint.driven_by {
                JointDrive::Axis(i) => axes.get(i).copied().unwrap_or(0.0),
                JointDrive::SolverOutput(i) => solver_outputs.get(i).copied().unwrap_or(0.0),
                JointDrive::DeltaCarriage(i) | JointDrive::RotaryDeltaArm(i) => {
                    solver_inputs.get(i).copied().unwrap_or(0.0)
                }
                JointDrive::Constant(v) => v,
            };
            *slot = joint.value_from(source);
        }
    }

    /// Evaluates every link pose for `joint_values` (indexed by joint) into `out`, in topological order.
    pub fn evaluate(&self, joint_values: &[f64], out: &mut TreePose) {
        out.cache_valid = false;
        self.prefill(out);
        let poses = &mut out.poses;
        for step in &self.steps {
            let value = joint_values.get(step.joint).copied().unwrap_or(0.0);
            step.write(poses, value);
        }
    }

    /// Writes the parts of `out` that never change (root pose, constant rotations) unless they are already
    /// there; evaluation then writes only what joint values can change.
    fn prefill(&self, out: &mut TreePose) {
        if out.constants_of == self.id {
            return;
        }
        out.poses[0] = self.root_origin;
        for step in &self.steps {
            if let Some(rotation) = step.constant_rotation() {
                out.poses[step.child].matrix3 = rotation;
            }
        }
        out.constants_of = self.id;
    }

    /// Same result as [`KinematicTree::evaluate`] (bit for bit), but recomputes only the links below joints
    /// whose value changed since the previous incremental call on `out`. The simulator moves few joints per
    /// step, so most links keep their pose. The first call (or one after a full evaluation) evaluates
    /// everything.
    pub fn evaluate_incremental(&self, joint_values: &[f64], out: &mut TreePose) {
        if !out.cache_valid
            || out.constants_of != self.id
            || out.values.len() != self.joints.len() || out.dirty.len() != out.poses.len() {
            self.evaluate(joint_values, out);
            out.values.clear();
            out.values.extend((0..self.joints.len()).map(|j| joint_values.get(j).copied().unwrap_or(0.0)));
            out.dirty.clear();
            out.dirty.resize(out.poses.len(), false);
            out.cache_valid = true;
            return;
        }
        out.dirty[0] = false;
        for step in &self.steps {
            let value = joint_values.get(step.joint).copied().unwrap_or(0.0);
            let changed = value.to_bits() != out.values[step.joint].to_bits();
            let dirty = changed || out.dirty[step.parent];
            out.dirty[step.child] = dirty;
            if dirty {
                out.values[step.joint] = value;
                step.write(&mut out.poses, value);
            }
        }
    }
}

/// Builds and validates the tree of `definition`; `solver_outputs` are the names of the solver layout outputs.
///
/// # Errors
/// Any structural problem as a typed [`TreeError`].
pub fn build_tree(
    definition: &MachineDefinition,
    solver_outputs: &[String],
) -> Result<KinematicTree, TreeError> {
    let tree_def = &definition.tree;
    if tree_def.links.len() >= usize::from(u16::MAX) || tree_def.joints.len() >= usize::from(u16::MAX) {
        return Err(TreeError::TooLarge);
    }
    check_duplicates(tree_def)?;
    let root = tree_def
        .links
        .iter()
        .position(|l| l.link_id == tree_def.root)
        .ok_or_else(|| TreeError::UnknownRoot(tree_def.root.as_str().to_owned()))?;
    if tree_def.links[root].parent_joint.is_some() {
        return Err(TreeError::RootHasParent(tree_def.root.as_str().to_owned()));
    }
    let child_of = children_of_joints(tree_def)?;
    let parent_of: Vec<usize> = tree_def
        .joints
        .iter()
        .map(|j| {
            tree_def.links.iter().position(|l| l.link_id == j.parent_link).ok_or_else(|| {
                TreeError::UnknownLink {
                    joint: j.joint_id.as_str().to_owned(),
                    link: j.parent_link.as_str().to_owned(),
                }
            })
        })
        .collect::<Result<_, _>>()?;
    for (index, link) in tree_def.links.iter().enumerate() {
        if index != root && link.parent_joint.is_none() {
            let id = link.link_id.as_str().to_owned();
            return Err(if parent_of.contains(&index) {
                TreeError::MultipleRoots(id)
            } else {
                TreeError::OrphanLink(id)
            });
        }
    }
    // Breadth-first order from the root: the new link order (root first) and the joint evaluation order.
    let mut link_order = vec![root];
    let mut joint_order = Vec::new();
    let mut cursor = 0;
    while cursor < link_order.len() {
        let current = link_order[cursor];
        cursor += 1;
        for (joint, parent) in parent_of.iter().enumerate() {
            if *parent == current {
                joint_order.push(joint);
                link_order.push(child_of[joint]);
            }
        }
    }
    if let Some(unreached) = (0..tree_def.links.len()).find(|i| !link_order.contains(i)) {
        return Err(TreeError::Cycle(tree_def.links[unreached].link_id.as_str().to_owned()));
    }
    let mut new_index = vec![0_usize; tree_def.links.len()];
    for (new, old) in link_order.iter().enumerate() {
        new_index[*old] = new;
    }
    let joints = tree_def
        .joints
        .iter()
        .enumerate()
        .map(|(i, j)| {
            runtime_joint(definition, solver_outputs, j, new_index[parent_of[i]], new_index[child_of[i]])
        })
        .collect::<Result<Vec<_>, _>>()?;
    let links: Vec<Link> = link_order
        .iter()
        .map(|old| {
            let l = &tree_def.links[*old];
            Link {
                link_id: l.link_id.clone(),
                origin: transform_to_isometry(&l.origin),
                parent_joint: l.parent_joint.as_ref().and_then(|p| {
                    tree_def.joints.iter().position(|j| &j.joint_id == p).map(|i| JointIndex(i as u16))
                }),
                shapes: l
                    .visual
                    .iter()
                    .map(|v| (v.shape.clone(), transform_to_isometry(&v.offset)))
                    .collect(),
            }
        })
        .collect();
    let root_origin = pose::to_affine(&links[0].origin);
    // World rotation of every link that has no revolute joint above it (constant), else `None`.
    let mut constant_rotation: Vec<Option<glam::DMat3>> = vec![None; links.len()];
    constant_rotation[0] = Some(root_origin.matrix3);
    let mut steps = Vec::with_capacity(joint_order.len());
    for j in &joint_order {
        let joint = &joints[*j];
        let (parent, child) = (usize::from(joint.parent.0), usize::from(joint.child.0));
        let step = eval::EvalStep::new(*j, joint, &links[child].origin, constant_rotation[parent]);
        constant_rotation[child] = step.constant_child_rotation();
        steps.push(step);
    }
    let id = NEXT_TREE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut tree =
        KinematicTree { links, joints, steps, id, root_origin, frames: Vec::new(), named: HashMap::new() };
    add_named_frames(&mut tree, definition)?;
    Ok(tree)
}

fn check_duplicates(tree_def: &def::KinematicTreeDefinition) -> Result<(), TreeError> {
    for (i, link) in tree_def.links.iter().enumerate() {
        if tree_def.links[..i].iter().any(|l| l.link_id == link.link_id) {
            return Err(TreeError::Duplicate(link.link_id.as_str().to_owned()));
        }
    }
    for (i, joint) in tree_def.joints.iter().enumerate() {
        if tree_def.joints[..i].iter().any(|j| j.joint_id == joint.joint_id) {
            return Err(TreeError::Duplicate(joint.joint_id.as_str().to_owned()));
        }
    }
    Ok(())
}

/// For each joint, the index of the one link that names it as parent joint.
fn children_of_joints(tree_def: &def::KinematicTreeDefinition) -> Result<Vec<usize>, TreeError> {
    let mut child_of: Vec<Option<usize>> = vec![None; tree_def.joints.len()];
    for (index, link) in tree_def.links.iter().enumerate() {
        let Some(parent) = &link.parent_joint else { continue };
        let joint = tree_def.joints.iter().position(|j| &j.joint_id == parent).ok_or_else(|| {
            TreeError::UnknownJoint {
                link: link.link_id.as_str().to_owned(),
                joint: parent.as_str().to_owned(),
            }
        })?;
        if child_of[joint].replace(index).is_some() {
            return Err(TreeError::JointWithTwoChildren(parent.as_str().to_owned()));
        }
    }
    child_of
        .into_iter()
        .zip(&tree_def.joints)
        .map(|(child, j)| child.ok_or_else(|| TreeError::JointWithoutChild(j.joint_id.as_str().to_owned())))
        .collect()
}

fn runtime_joint(
    definition: &MachineDefinition,
    solver_outputs: &[String],
    j: &def::JointDefinition,
    parent: usize,
    child: usize,
) -> Result<Joint, TreeError> {
    let name = || j.joint_id.as_str().to_owned();
    let axis = DVec3::from_array(j.axis_in_parent);
    let unit = axis.try_normalize();
    let kind = match j.kind {
        def::JointKind::Fixed => JointKind::Fixed,
        def::JointKind::Prismatic => {
            JointKind::Prismatic { axis: unit.ok_or_else(|| TreeError::BadAxis(name()))? }
        }
        def::JointKind::Revolute => {
            JointKind::Revolute { axis: unit.ok_or_else(|| TreeError::BadAxis(name()))? }
        }
    };
    let driven_by = match &j.value_source {
        JointValueSource::Axis { axis } => JointDrive::Axis(
            definition
                .axes
                .iter()
                .position(|a| a.axis_id == *axis)
                .ok_or(TreeError::UnknownAxis { joint: name(), axis: axis.0 })?,
        ),
        JointValueSource::SolverOutput { joint } => {
            JointDrive::SolverOutput(solver_outputs.iter().position(|o| o == joint.as_str()).ok_or_else(
                || TreeError::UnknownSolverOutput { joint: name(), output: joint.as_str().to_owned() },
            )?)
        }
        JointValueSource::DeltaCarriage { tower } => {
            let present = matches!(definition.kinematics, def::KinematicsDefinition::Delta(_))
                && *tower < 3
                && definition.actuators.iter().any(|actuator| {
                    matches!(actuator.role, def::ActuatorRole::Coupled { solver_input } if solver_input == *tower)
                });
            if !present {
                return Err(TreeError::UnknownDeltaTower { joint: name(), tower: *tower });
            }
            JointDrive::DeltaCarriage(usize::from(*tower))
        }
        JointValueSource::RotaryDeltaArm { arm } => {
            let present = matches!(definition.kinematics, def::KinematicsDefinition::RotaryDelta(_))
                && *arm < 3
                && definition.actuators.iter().any(|actuator| {
                    matches!(actuator.role, def::ActuatorRole::Coupled { solver_input } if solver_input == *arm)
                });
            if !present {
                return Err(TreeError::UnknownRotaryDeltaArm { joint: name(), arm: *arm });
            }
            JointDrive::RotaryDeltaArm(usize::from(*arm))
        }
        JointValueSource::Constant { value } => JointDrive::Constant(*value),
        JointValueSource::Peripheral { .. } => return Err(TreeError::UnsupportedDrive(name())),
    };
    Ok(Joint {
        joint_id: j.joint_id.clone(),
        kind,
        parent: LinkIndex(parent as u16),
        child: LinkIndex(child as u16),
        parent_to_joint: Isometry3::IDENTITY,
        driven_by,
        scale: j.scale,
        offset: j.offset,
        limits: j.limits,
    })
}

const DOWN: DVec3 = DVec3::new(0.0, 0.0, -1.0);

/// Fixed frames `base`, `tool_tip`, `table`, `part_frame`, then every attachment by its reference id.
fn add_named_frames(tree: &mut KinematicTree, definition: &MachineDefinition) -> Result<(), TreeError> {
    let mut attachments: Vec<(String, NamedFrame, &Attachment)> = Vec::new();
    for link_def in &definition.tree.links {
        let link = tree.link_index(link_def.link_id.as_str()).unwrap_or(LinkIndex(0));
        for attachment in &link_def.attachments {
            let (offset, axis) = match attachment {
                Attachment::ToolMount { offset, tool_axis, .. } => {
                    (offset, DVec3::from_array(*tool_axis).try_normalize().unwrap_or(DOWN))
                }
                Attachment::WorkpieceMount { offset, .. }
                | Attachment::CameraMount { offset, .. }
                | Attachment::ProbeTip { offset, .. }
                | Attachment::Marker { offset, .. } => (offset, DOWN),
            };
            let frame = NamedFrame { link, offset: transform_to_isometry(offset), axis };
            attachments.push((attachment.reference_id().to_owned(), frame, attachment));
        }
    }
    let base = NamedFrame { link: LinkIndex(0), offset: Isometry3::IDENTITY, axis: DOWN };
    let tool = tool_tip_frame(tree, definition, &attachments)?;
    let part = attachments
        .iter()
        .find(|(_, _, a)| matches!(a, Attachment::WorkpieceMount { .. }))
        .map(|(_, f, _)| *f)
        .or_else(|| {
            definition.workholding.first().and_then(|w| {
                tree.link_index(w.attached_to.as_str()).map(|link| NamedFrame {
                    link,
                    offset: transform_to_isometry(&w.mount_offset),
                    axis: DOWN,
                })
            })
        })
        .unwrap_or(base);
    let table = NamedFrame { offset: Isometry3::IDENTITY, ..part };
    for (name, frame) in [("base", base), ("tool_tip", tool), ("table", table), ("part_frame", part)] {
        push_frame(tree, name, frame);
    }
    for (name, frame, _) in attachments {
        if !tree.named.contains_key(name.as_str()) {
            push_frame(tree, &name, frame);
        }
    }
    Ok(())
}

fn push_frame(tree: &mut KinematicTree, name: &str, frame: NamedFrame) {
    let id = NamedFrameId(tree.frames.len() as u16);
    tree.frames.push(frame);
    tree.named.insert(Arc::from(name), id);
}

/// The default tool mount: the first `tools` entry (its attachment when present, else its link), else the first
/// tool mount attachment.
fn tool_tip_frame(
    tree: &KinematicTree,
    definition: &MachineDefinition,
    attachments: &[(String, NamedFrame, &Attachment)],
) -> Result<NamedFrame, TreeError> {
    let mount_attachment = |id: &str| {
        attachments
            .iter()
            .find(|(name, _, a)| name == id && matches!(a, Attachment::ToolMount { .. }))
            .map(|(_, f, _)| *f)
    };
    if let Some(mount) = definition.tools.first() {
        if let Some(frame) = mount_attachment(&mount.mount_id) {
            return Ok(frame);
        }
        if let Some(link) = tree.link_index(mount.attached_to.as_str()) {
            let axis = DVec3::from_array(mount.tool_axis).try_normalize().unwrap_or(DOWN);
            return Ok(NamedFrame { link, offset: Isometry3::IDENTITY, axis });
        }
    }
    attachments
        .iter()
        .find(|(_, _, a)| matches!(a, Attachment::ToolMount { .. }))
        .map(|(_, f, _)| *f)
        .ok_or(TreeError::MissingToolMount)
}
