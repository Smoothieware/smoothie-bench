//! Camera calibration returned by the renderer for a published machine pose.
use super::{BrownConrady, CameraDefinition, Shape};
use bench_types::workpiece::WorkpieceSummary;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Perspective or parallel projection, as exposed to image consumers.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CameraProjection {
    /// Matrix K uses pixels for the focal length and principal point.
    Pinhole,
    /// Matrix K uses pixels per millimetre for focal lengths.
    Orthographic {
        /// Visible horizontal span in millimetres.
        width_mm: f64,
        /// Visible vertical span in millimetres.
        height_mm: f64,
    },
}

/// Camera calibration in computer-vision axes: X right, Y down, Z forwards.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct CameraInfo {
    /// Output dimensions in pixels.
    pub size: [u32; 2],
    /// Intrinsics, row-major, in pixels (or pixels per millimetre for orthographic scales).
    #[serde(rename = "K")]
    pub k: [[f64; 3]; 3],
    /// World from camera, row-major. Translation is in metres.
    #[serde(rename = "T_world_camera")]
    pub world_from_camera_metres: [[f64; 4]; 4],
    /// World from camera rotation as [x, y, z, w].
    pub rotation_quaternion: [f64; 4],
    /// World from camera rotation in row-major form.
    pub rotation_matrix: [[f64; 3]; 3],
    /// Lens projection.
    pub projection: CameraProjection,
    /// Lens distortion, when configured.
    pub distortion: Option<BrownConrady>,
    /// Near plane in millimetres.
    pub near_mm: f64,
    /// Far plane in millimetres.
    pub far_mm: f64,
    /// Authored settings for this capture.
    pub definition: CameraDefinition,
}

/// A labelled drawable in a camera capture's machine coordinates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct CameraSceneNode {
    /// Stable source name.
    pub id: String,
    /// Segmentation class and instance, packed into one integer.
    pub label: u32,
    /// Primitive geometry or an authored mesh reference.
    pub shape: Shape,
    /// Linear RGBA.
    pub color: [f32; 4],
    /// Machine-frame transform in millimetres, column-major.
    pub transform: [f64; 12],
}

/// Machine geometry and the workpiece publication at a captured pose.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct CameraScene {
    /// Machine and environment geometry in stable label order.
    pub nodes: Vec<CameraSceneNode>,
    /// Machine-frame direction of incoming light.
    pub light_direction: [f64; 3],
    /// Part-frame pose in millimetres, column-major.
    pub part_transform: [f64; 12],
    /// Tile publication and geometry bounds, when a workpiece exists.
    pub workpiece: Option<WorkpieceSummary>,
}
