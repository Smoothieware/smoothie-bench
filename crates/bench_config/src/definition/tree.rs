//! Stage B kinematic tree: links, joints, shapes and attachments (spec 03 3.4).
use super::ids::CameraId;
use bench_types::{AxisId, JointId, LinkId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The tree of links connected by joints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct KinematicTreeDefinition {
    /// Root link, usually `frame` or `base`.
    pub root: LinkId,
    /// All links.
    #[serde(default)]
    pub links: Vec<LinkDefinition>,
    /// All joints.
    #[serde(default)]
    pub joints: Vec<JointDefinition>,
}

/// A rigid body of the machine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct LinkDefinition {
    /// Link id.
    pub link_id: LinkId,
    /// Joint that carries this link; `None` only for the root.
    #[serde(default)]
    pub parent_joint: Option<JointId>,
    /// Link frame relative to the parent joint frame at joint value zero (default identity).
    #[serde(default)]
    pub origin: Transform,
    /// Shapes to draw.
    #[serde(default)]
    pub visual: Vec<VisualDefinition>,
    /// Shapes probes touch.
    #[serde(default)]
    pub collision: Vec<CollisionShape>,
    /// Tool mounts, workpiece mounts, camera mounts, probe tips, markers.
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

/// Joint type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum JointKind {
    /// No motion.
    Fixed,
    /// Translation along `axis_in_parent`, mm.
    Prismatic,
    /// Rotation about `axis_in_parent`, degrees.
    Revolute,
}

/// A joint between a parent link and the link that names it as `parent_joint`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct JointDefinition {
    /// Joint id.
    pub joint_id: JointId,
    /// Link the joint is mounted on (spec 03 lists no such field; without it the tree has no edges).
    pub parent_link: LinkId,
    /// Joint type.
    pub kind: JointKind,
    /// Unit vector in the parent link frame, dimensionless (default `[0, 0, 1]`).
    #[serde(default = "default_axis")]
    pub axis_in_parent: [f64; 3],
    /// What drives the joint value (default constant 0).
    #[serde(default = "default_source")]
    pub value_source: JointValueSource,
    /// Joint limits, mm or degrees; `None` = unlimited.
    #[serde(default)]
    pub limits: Option<(f64, f64)>,
    /// Multiplier from source value to joint value, dimensionless (default 1.0).
    #[serde(default = "default_scale")]
    pub scale: f64,
    /// Added after scaling, mm or degrees (default 0).
    #[serde(default)]
    pub offset: f64,
}

fn default_axis() -> [f64; 3] {
    [0.0, 0.0, 1.0]
}

fn default_source() -> JointValueSource {
    JointValueSource::Constant { value: 0.0 }
}

fn default_scale() -> f64 {
    1.0
}

/// Where a joint takes its value from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum JointValueSource {
    /// An output of the Stage A solver.
    SolverOutput {
        /// Solver output name.
        joint: JointId,
    },
    /// A physical carriage on a linear delta tower.
    DeltaCarriage {
        /// Zero-based firmware tower order (front left, front right, back).
        tower: u8,
    },
    /// A physical upper-arm angle on a rotary delta.
    RotaryDeltaArm {
        /// Zero-based firmware arm order.
        arm: u8,
    },
    /// A logical axis value.
    Axis {
        /// The axis.
        axis: AxisId,
    },
    /// A fixed adjustment, mm or degrees.
    Constant {
        /// The value.
        value: f64,
    },
    /// A peripheral state field (ATC carousel rotation, gripper opening).
    Peripheral {
        /// `peripheral_id`.
        peripheral: String,
        /// Field name of the peripheral state.
        field: String,
    },
}

/// A rigid transform: translation in mm, then XYZ intrinsic Euler rotation in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(default, deny_unknown_fields)]
pub struct Transform {
    /// mm (default 0).
    pub translation: [f64; 3],
    /// Degrees, XYZ intrinsic (default 0).
    pub rotation_euler_deg: [f64; 3],
}

/// Something attached to a link frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum Attachment {
    /// Where a tool is held.
    ToolMount {
        /// Mount id (matches a `ToolMount.mount_id`).
        mount_id: String,
        /// Pose relative to the link.
        #[serde(default)]
        offset: Transform,
        /// Direction the tool points in the mount frame, dimensionless.
        tool_axis: [f64; 3],
    },
    /// Where the workpiece is held.
    WorkpieceMount {
        /// Mount id.
        mount_id: String,
        /// Pose relative to the link.
        #[serde(default)]
        offset: Transform,
    },
    /// Where a camera rides.
    CameraMount {
        /// Camera id.
        camera_id: CameraId,
        /// Pose relative to the link.
        #[serde(default)]
        offset: Transform,
    },
    /// A probe tip.
    ProbeTip {
        /// `probe_id`.
        probe_id: String,
        /// Pose relative to the link.
        #[serde(default)]
        offset: Transform,
    },
    /// A named reference point.
    Marker {
        /// Marker name.
        name: String,
        /// Pose relative to the link.
        #[serde(default)]
        offset: Transform,
    },
}

impl Attachment {
    /// The id the attachment can be referenced by (mount, camera, probe or marker name).
    #[must_use]
    pub fn reference_id(&self) -> &str {
        match self {
            Self::ToolMount { mount_id, .. } | Self::WorkpieceMount { mount_id, .. } => mount_id,
            Self::CameraMount { camera_id, .. } => camera_id.as_str(),
            Self::ProbeTip { probe_id, .. } => probe_id,
            Self::Marker { name, .. } => name,
        }
    }
}

/// A drawn shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct VisualDefinition {
    /// Geometry.
    pub shape: Shape,
    /// Pose relative to the link (default identity).
    #[serde(default)]
    pub offset: Transform,
    /// Linear RGBA 0..1 (default mid grey, opaque).
    #[serde(default = "default_color")]
    pub color: [f32; 4],
    /// Named render material. Most shapes use only their colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub material_name: Option<String>,
}

fn default_color() -> [f32; 4] {
    [0.5, 0.5, 0.5, 1.0]
}

/// A collision shape (probes touch it; collisions warn).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct CollisionShape {
    /// Geometry.
    pub shape: Shape,
    /// Pose relative to the link (default identity).
    #[serde(default)]
    pub offset: Transform,
    /// Whether conductive and inductive probes can detect the shape (default false).
    #[serde(default)]
    pub conductive: bool,
}

/// Primitive or mesh geometry; all lengths in mm, centred on the shape frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum Shape {
    /// Box with edge lengths, mm.
    Box {
        /// Size along X, Y, Z, mm.
        size: [f64; 3],
    },
    /// Cylinder along Z.
    Cylinder {
        /// mm.
        radius: f64,
        /// mm.
        height: f64,
    },
    /// Sphere.
    Sphere {
        /// mm.
        radius: f64,
    },
    /// Capsule along Z.
    Capsule {
        /// mm.
        radius: f64,
        /// Cylinder part height, mm.
        height: f64,
    },
    /// Equilateral prism along Z with its centroid at the origin and apex along +Y.
    TrianglePrism {
        /// Length of one side, mm.
        side: f64,
        /// Thickness along Z, mm.
        height: f64,
    },
    /// GLB or STL file under `data_dir/meshes/` or a shipped template.
    MeshFile {
        /// Relative path.
        path: String,
        /// Dimensionless scale (default 1.0).
        #[serde(default = "default_scale")]
        scale: f64,
    },
}

/// Counterclockwise XY vertices of an equilateral triangle centred at its centroid.
#[must_use]
pub fn triangle_vertices(side: f64) -> [[f64; 2]; 3] {
    let inradius = side * 3.0_f64.sqrt() / 6.0;
    [[-side / 2.0, -inradius], [side / 2.0, -inradius], [0.0, 2.0 * inradius]]
}
