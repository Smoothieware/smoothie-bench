//! `MachineDefinition`: the user-facing description of a machine (spec 03 3.2 to 3.8), stored as TOML under
//! `machines/<machine_id>.toml`. The Smoothie configuration is not part of it (spec 03 3.2.0, spec 08).
//!
//! Every user-edited struct rejects unknown fields; optional fields default as documented on each field.
pub mod axes;
pub mod camera;
mod camera_info;
pub mod design;
pub mod handling;
pub mod heaters;
pub mod ids;
pub mod inputs;
pub mod kinematics;
pub mod peripherals;
pub mod pins;
pub mod sensing;
pub mod tools;
pub mod tree;

pub use axes::{
    ActuatorBinding, ActuatorRole, ActuatorUnit, AxisDefinition, AxisKind, HomeDirection, PowerOnDefinition,
    SeededActuatorPositions,
};
pub use camera::{
    BackgroundKind, BrownConrady, CameraDefinition, CameraLight, CameraMount, ColorSpace, ImageSettings,
    Intrinsics, Lens, LightingOverride, SensorEffect,
};
pub use camera_info::{CameraInfo, CameraProjection, CameraScene, CameraSceneNode};
pub use handling::{
    FeederDefinition, FeederKind, ForkClearance, GripperDefinition, SensorDefinition, SensorKind, ToolChangeSequence,
    ToolChangerDefinition, ToolChangerKind, ToolSelection, ToolSlot,
};
pub use heaters::{HeaterDefinition, HeaterFault, HeaterKind, SensorFault, ThermalModelParameters};
pub use ids::{CameraId, InputId};
pub use inputs::{InputDefinition, InputKind};
pub use kinematics::{
    CustomKinematics, DeltaKinematics, FiveAxisArrangement, FiveAxisKinematics, KinematicsDefinition,
    LinearMatrixKinematics, PolarKinematics, RotaryDeltaKinematics, ScaraKinematics,
};
pub use peripherals::{
    ExtruderDefinition, FallPolicy, FanDefinition, LaserDefinition, LaserPowerSource, PeripheralDefinition,
    PwmCurve, RelayDefinition, RelayPurpose, ServoDefinition, ServoPurpose, SpindleDefinition,
    SpindleSpeedSource, SpoolDefinition,
};
pub use pins::{PinBinding, PinOwner, PinRef};
pub use sensing::{
    AxisEnd, EndstopBasis, EndstopDefinition, ProbeDefinition, ProbeKind, ProbeTip, WorkholdingDefinition,
    WorkholdingKind, ROTARY_DELTA_HOME_OVERRUN_MM,
};
pub use tools::{ToolKind, ToolMount, ToolSelector};
pub use tree::{
    triangle_vertices, Attachment, CollisionShape, JointDefinition, JointKind, JointValueSource,
    KinematicTreeDefinition, LinkDefinition, Shape, Transform, VisualDefinition,
};

use bench_types::MachineId;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Schema version this build reads and writes.
pub const CURRENT_SCHEMA_VERSION: u32 = 2;

/// The controller board a machine is built with: decides which firmware the bench runs for it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum Controller {
    /// Smoothieboard V2 running the SmoothieV2 firmware.
    #[default]
    SmoothieboardV2,
    /// Makera Carvera: its own LPC1768 board running the Carvera community firmware.
    MakeraCarvera,
    /// Makera Carvera Air (same firmware family, model 2).
    MakeraCarveraAir,
    /// Makera Z1 (model 3).
    MakeraZ1,
    /// Makera Z1 Pro (model 4).
    MakeraZ1Pro,
}

impl Controller {
    /// The firmware's model number (`Machine` enum), `None` for a Smoothieboard V2.
    #[must_use]
    pub const fn makera_model(self) -> Option<u8> {
        match self {
            Self::SmoothieboardV2 => None,
            Self::MakeraCarvera => Some(1),
            Self::MakeraCarveraAir => Some(2),
            Self::MakeraZ1 => Some(3),
            Self::MakeraZ1Pro => Some(4),
        }
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// A complete machine (spec 03 3.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct MachineDefinition {
    /// Schema version, currently 2.
    pub schema_version: u32,
    /// Machine id (`mill_3axis_300`).
    pub machine_id: MachineId,
    /// Display name.
    pub name: String,
    /// Free description (default empty).
    #[serde(default)]
    pub description: String,
    /// Controller board (default: Smoothieboard V2).
    #[serde(default, skip_serializing_if = "Controller::is_default")]
    #[ts(as = "Option<Controller>", optional)]
    pub controller: Controller,
    /// Stage A solver.
    pub kinematics: KinematicsDefinition,
    /// Logical axes and limits.
    #[serde(default)]
    pub axes: Vec<AxisDefinition>,
    /// Actuator to role mapping and calibration.
    #[serde(default)]
    pub actuators: Vec<ActuatorBinding>,
    /// Stage B tree.
    pub tree: KinematicTreeDefinition,
    /// Tool mounts.
    #[serde(default)]
    pub tools: Vec<ToolMount>,
    /// Spindles, extruders, heaters, fans, lasers, relays, changers, grippers, servos, feeders, sensors.
    #[serde(default)]
    pub peripherals: Vec<PeripheralDefinition>,
    /// Endstops.
    #[serde(default)]
    pub endstops: Vec<EndstopDefinition>,
    /// Probes.
    #[serde(default)]
    pub probes: Vec<ProbeDefinition>,
    /// Table, vise, fixture, chuck, tilting table, vacuum bed, pallet.
    #[serde(default)]
    pub workholding: Vec<WorkholdingDefinition>,
    /// Cameras.
    #[serde(default)]
    pub cameras: Vec<CameraDefinition>,
    /// Scene for renders (default: floor, no enclosure).
    #[serde(default)]
    pub environment: EnvironmentDefinition,
    /// Initial physical state.
    #[serde(default)]
    pub power_on: PowerOnDefinition,
    /// Active process models (spec 05).
    #[serde(default)]
    pub processes: Vec<ProcessSelection>,
    /// Every firmware input the bench drives.
    #[serde(default)]
    pub inputs: Vec<InputDefinition>,
    /// Pin meanings and sharing.
    #[serde(default)]
    pub pin_bindings: Vec<PinBinding>,
    /// Provenance of imported or defaulted values (spec 08 8.7).
    #[serde(default)]
    pub field_notes: Vec<FieldNote>,
    /// Crash handling and default cutter wear of the milling process.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub milling: Option<MillingOptions>,
    /// The plotter's drawing sheet when it differs from the workpiece's top face.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub plot_sheet: Option<PlotSheet>,
    /// Optional guided editor answers. The simulator consumes the ordinary definition fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub design: Option<design::MachineDesign>,
}

/// Scene around the machine for renders.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(default, deny_unknown_fields)]
pub struct EnvironmentDefinition {
    /// Draw a floor (default true).
    pub floor: bool,
    /// Enclosure shape (default none).
    pub enclosure: Option<Shape>,
    /// Key light direction, dimensionless (default `[0.3, -0.5, -0.8]`).
    pub light_direction: [f64; 3],
}

impl Default for EnvironmentDefinition {
    fn default() -> Self {
        Self { floor: true, enclosure: None, light_direction: [0.3, -0.5, -0.8] }
    }
}

/// Process model families (spec 05 `ProcessKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum ProcessKind {
    /// Material removal.
    Milling,
    /// FDM deposition.
    Extrusion,
    /// Laser marking and cutting.
    Laser,
    /// Pen plotting.
    Plotting,
    /// Pick and place.
    PickAndPlace,
    /// Probing.
    Probing,
    /// Tool changing.
    ToolChanging,
    /// Custom process.
    Custom,
}

/// What the bench does when the milling process finds a collision.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum CrashPolicy {
    /// Warn and keep running.
    #[default]
    Continue,
    /// Warn and pause the simulation.
    Pause,
}

/// A drawing sheet in the part frame (spec 05 5.7). Strokes are still recorded on the workpiece.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct PlotSheet {
    /// Corner with the lowest X and Y, mm.
    pub origin_mm: [f64; 2],
    /// Width and depth, mm.
    pub size_mm: [f64; 2],
    /// Drawing faster than this tears the paper, mm/s; absent uses the bench's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub max_feed_mm_s: Option<f64>,
}

/// Machine-level settings of the milling process (spec 05 5.4).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct MillingOptions {
    /// Reaction to a shank, holder, fixture or table collision.
    #[serde(default)]
    pub crash_policy: CrashPolicy,
    /// Life of cutters that declare none, mm^3 of aluminium; absent never wears them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tool_life_mm3: Option<f64>,
}

/// One active process model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct ProcessSelection {
    /// Process family.
    pub process: ProcessKind,
    /// Tool mount whose segments the process consumes.
    #[serde(default)]
    pub tool_mount: Option<String>,
}

/// Where a definition value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum FieldOrigin {
    /// Read from a board's `config.ini` by "import from config".
    Imported,
    /// A default chosen because the source had no value (for example travel 200 mm).
    Defaulted,
}

/// Provenance of one imported or defaulted value (spec 08 8.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct FieldNote {
    /// JSON-pointer-like path of the field (`/axes/0/max`).
    pub path: String,
    /// Origin.
    pub origin: FieldOrigin,
    /// Explanation (default empty).
    #[serde(default)]
    pub note: String,
}
