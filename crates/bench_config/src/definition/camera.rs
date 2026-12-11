//! Stored camera settings and migration from the original link-mounted camera records.
use super::{CameraId, Transform};
use bench_types::LinkId;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A simulated camera used by the headless renderer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(from = "CameraInput")]
pub struct CameraDefinition {
    /// Stable identifier in camera URLs.
    pub id: CameraId,
    /// Display name.
    pub name: String,
    /// Camera placement and the frame it follows.
    pub mount: CameraMount,
    /// Projection, clip planes and optical calibration.
    pub lens: Lens,
    /// Output image and sampling settings.
    pub image: ImageSettings,
    /// Sensor effects applied to colour in the given order.
    pub effects: Vec<SensorEffect>,
    /// Use the scene light by default, or use lights relative to the camera mount.
    pub lighting: LightingOverride,
    /// Whether this camera can be captured.
    pub enabled: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum CameraInput {
    Current(Box<CurrentCamera>),
    Legacy(LegacyCamera),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CurrentCamera {
    id: CameraId,
    #[serde(default)]
    name: String,
    mount: CameraMount,
    lens: Lens,
    image: ImageSettings,
    #[serde(default)]
    effects: Vec<SensorEffect>,
    #[serde(default)]
    lighting: LightingOverride,
    #[serde(default = "enabled")]
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyCamera {
    camera_id: CameraId,
    #[serde(default)]
    name: String,
    attached_to: LinkId,
    #[serde(default)]
    offset: Transform,
    fov_deg: f64,
    width: u32,
    height: u32,
}

impl From<CameraInput> for CameraDefinition {
    fn from(value: CameraInput) -> Self {
        match value {
            CameraInput::Current(camera) => Self {
                id: camera.id,
                name: camera.name,
                mount: camera.mount,
                lens: camera.lens,
                image: camera.image,
                effects: camera.effects,
                lighting: camera.lighting,
                enabled: camera.enabled,
            },
            CameraInput::Legacy(camera) => Self {
                id: camera.camera_id,
                name: camera.name,
                mount: CameraMount::Link { link: camera.attached_to, offset: camera.offset },
                lens: Lens::Pinhole {
                    fov_vertical_deg: Some(camera.fov_deg),
                    intrinsics: None,
                    distortion: None,
                    near_mm: near(),
                    far_mm: far(),
                },
                image: ImageSettings {
                    width: camera.width,
                    height: camera.height,
                    ..ImageSettings::default()
                },
                effects: Vec::new(),
                lighting: LightingOverride::default(),
                enabled: true,
            },
        }
    }
}

fn enabled() -> bool {
    true
}
fn near() -> f64 {
    1.0
}
fn far() -> f64 {
    5000.0
}
fn one() -> u8 {
    1
}

/// Frame and pose of a camera. Distances are millimetres and angles are degrees.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "kind", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum CameraMount {
    /// Fixed world pose. The world is the right-handed machine coordinate system, Z up.
    World {
        /// Camera origin in the selected frame.
        position_mm: [f64; 3],
        /// Point on the optical axis in the selected frame.
        look_at_mm: [f64; 3],
        /// Image-up reference in the selected frame.
        up: [f64; 3],
    },
    /// Fixed relative to the machine's base link.
    MachineFrame {
        /// Camera origin in the selected frame.
        position_mm: [f64; 3],
        /// Point on the optical axis in the selected frame.
        look_at_mm: [f64; 3],
        /// Image-up reference in the selected frame.
        up: [f64; 3],
    },
    /// Moves with the tool's carrier link. Local minus Z looks forward, local plus Y is up.
    ToolCarrier {
        /// Translation from the tool carrier frame.
        offset_mm: [f64; 3],
        /// Intrinsic XYZ rotation from the tool carrier frame.
        rotation_deg: [f64; 3],
    },
    /// Moves with the workholding mount.
    PartFrame {
        /// Camera origin in the selected frame.
        position_mm: [f64; 3],
        /// Point on the optical axis in the selected frame.
        look_at_mm: [f64; 3],
        /// Image-up reference in the selected frame.
        up: [f64; 3],
    },
    /// Looks towards a fixed world point. Azimuth rotates around world +Z from +X towards +Y.
    Orbit {
        /// Point on the optical axis, in world coordinates.
        target_mm: [f64; 3],
        /// Distance from the target.
        distance_mm: f64,
        /// Angle around the world's up axis.
        azimuth_deg: f64,
        /// Angle above the horizontal plane.
        elevation_deg: f64,
    },
    /// A named link, including the link of an existing machine-definition camera.
    Link {
        /// Link that carries the camera.
        link: LinkId,
        /// Link-local pose with the optical axis along local minus Z.
        offset: Transform,
    },
}

/// Perspective or inspection projection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "kind", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum Lens {
    /// A physical pinhole projection, optionally calibrated and distorted.
    Pinhole {
        /// Vertical field of view, in degrees. Supply either this or intrinsics.
        #[serde(default)]
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        fov_vertical_deg: Option<f64>,
        /// Calibration at the configured output dimensions.
        #[serde(default)]
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        intrinsics: Option<Intrinsics>,
        /// Brown–Conrady distortion.
        #[serde(default)]
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        distortion: Option<BrownConrady>,
        /// Near plane in millimetres.
        #[serde(default = "near")]
        near_mm: f64,
        /// Far plane in millimetres.
        #[serde(default = "far")]
        far_mm: f64,
    },
    /// Parallel rays with a fixed horizontal span.
    Orthographic {
        /// Visible width in millimetres.
        width_mm: f64,
        /// Near plane in millimetres.
        #[serde(default = "near")]
        near_mm: f64,
        /// Far plane in millimetres.
        #[serde(default = "far")]
        far_mm: f64,
    },
}

impl Lens {
    /// Metric range represented by the camera.
    pub fn planes_mm(&self) -> [f64; 2] {
        match self {
            Self::Pinhole { near_mm, far_mm, .. } | Self::Orthographic { near_mm, far_mm, .. } => {
                [*near_mm, *far_mm]
            }
        }
    }
}

/// Physical calibration in pixels at the configured output size.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct Intrinsics {
    /// Horizontal focal length in pixels.
    pub fx: f64,
    /// Vertical focal length in pixels.
    pub fy: f64,
    /// Horizontal principal point in pixels.
    pub cx: f64,
    /// Vertical principal point in pixels.
    pub cy: f64,
    #[serde(default)]
    /// Axis skew in pixels.
    pub skew: f64,
}

/// Radial and tangential Brown–Conrady coefficients.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(default, deny_unknown_fields)]
pub struct BrownConrady {
    /// First radial coefficient.
    pub k1: f64,
    /// Second radial coefficient.
    pub k2: f64,
    /// Third radial coefficient.
    pub k3: f64,
    /// First tangential coefficient.
    pub p1: f64,
    /// Second tangential coefficient.
    pub p2: f64,
}

/// Sampling and background of a render.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct ImageSettings {
    /// Output width in pixels.
    pub width: u32,
    /// Output height in pixels.
    pub height: u32,
    #[serde(default = "one")]
    /// Colour multisampling count requested from Vulkan.
    pub msaa: u8,
    #[serde(default)]
    /// Colour for unobstructed pixels.
    pub background: BackgroundKind,
    #[serde(default)]
    /// Output transfer function.
    pub color_space: ColorSpace,
    #[serde(default = "one")]
    /// Raster scale before downsampling.
    pub supersample: u8,
}

impl Default for ImageSettings {
    fn default() -> Self {
        Self {
            width: 640,
            height: 480,
            msaa: 1,
            background: BackgroundKind::default(),
            color_space: ColorSpace::default(),
            supersample: 1,
        }
    }
}

/// Colour of pixels where no scene geometry is visible.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "kind", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum BackgroundKind {
    #[default]
    /// Vertical colour gradient.
    Gradient,
    /// Uniform colour.
    Solid {
        /// RGB channels in linear space.
        rgb: [f32; 3],
    },
    /// Alpha of zero where no geometry is visible.
    Transparent,
}

/// Transfer function used when encoding colour.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum ColorSpace {
    #[default]
    /// Standard sRGB transfer function.
    Srgb,
    /// Linear light values.
    Linear,
}

/// Deterministic colour-only sensor effects.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "kind", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum SensorEffect {
    /// Adjust global exposure and gamma.
    Exposure {
        /// Exposure gain in powers of two.
        stops: f32,
        /// Optical tone exponent.
        gamma: f32,
    },
    /// Blur neighbouring colour pixels.
    #[serde(alias = "blur")]
    GaussianBlur {
        /// Gaussian standard deviation in output pixels.
        sigma_px: f32,
    },
    /// Apply reproducible read and shot noise.
    Noise {
        #[serde(default)]
        /// Signal-dependent variance factor.
        shot: f32,
        #[serde(default)]
        /// Signal-independent standard deviation.
        read: f32,
        #[serde(default)]
        /// Seed mixed with camera identity and simulation time.
        seed: u32,
    },
    /// Darken the edges of the sensor.
    Vignette {
        /// Attenuation at the image corners.
        strength: f32,
    },
    /// Displace red and blue away from green.
    ChromaticAberration {
        /// Red and blue channel displacement at the edges.
        strength_px: f32,
    },
}

/// Scene lights by default. Camera overrides are relative to the mount's local axes.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "kind", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum LightingOverride {
    #[default]
    /// Use the configured machine scene light.
    Scene,
    /// Light the scene with camera mount attachments.
    Camera {
        /// Lights carried by the mount.
        lights: Vec<CameraLight>,
        /// Constant light level.
        ambient: f32,
    },
    /// Circular bank of emitters around the lens, aligned with the optical axis.
    Ring {
        /// Distance from the optical axis in millimetres.
        radius_mm: f64,
        /// Combined linear intensity of the ring.
        intensity: f32,
    },
}

/// Light attached to a camera mount.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "kind", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum CameraLight {
    /// Emit light in all directions.
    Point {
        /// Origin in the camera mount frame.
        position_mm: [f64; 3],
        /// Linear intensity at the reference distance.
        intensity: f32,
    },
    /// Emit light inside a cone.
    Spot {
        /// Origin in the camera mount frame.
        position_mm: [f64; 3],
        /// Optical axis in the camera mount frame.
        direction: [f64; 3],
        /// Half-angle of the outer cone, in degrees.
        angle_deg: f32,
        /// Linear intensity at the reference distance.
        intensity: f32,
    },
}
