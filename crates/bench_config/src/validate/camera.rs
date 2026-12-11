//! Shared value and mount validation for saved definitions and transient renders.
use crate::definition::{
    BackgroundKind, CameraDefinition, CameraLight, CameraMount, Lens, LightingOverride, MachineDefinition,
    SensorEffect,
};
use crate::finding::{DefinitionFinding, DEF_CAMERA_INVALID, DEF_UNKNOWN_REFERENCE};

/// Checks a camera in the context of its machine. A draft can use the same checks as a saved definition.
#[must_use]
pub fn check_camera(
    camera: &CameraDefinition,
    machine: &MachineDefinition,
    base: &str,
) -> Vec<DefinitionFinding> {
    let mut findings = Vec::new();
    let mut require = |valid: bool, path: &str, message: &str| {
        if !valid {
            findings.push(DefinitionFinding::new(DEF_CAMERA_INVALID, format!("{base}/{path}"), message));
        }
    };
    require(camera.id.is_valid(), "id", "invalid camera id");
    match &camera.mount {
        CameraMount::World { position_mm, look_at_mm, up }
        | CameraMount::MachineFrame { position_mm, look_at_mm, up }
        | CameraMount::PartFrame { position_mm, look_at_mm, up } => require(
            valid_view(*position_mm, *look_at_mm, *up),
            "mount",
            "camera requires a finite position, a distinct target, and a nonparallel up vector",
        ),
        CameraMount::Orbit { target_mm, distance_mm, azimuth_deg, elevation_deg } => require(
            finite(target_mm)
                && distance_mm.is_finite()
                && *distance_mm > 0.0
                && azimuth_deg.is_finite()
                && (-90.0..=90.0).contains(elevation_deg),
            "mount",
            "orbit requires a finite target and angles, positive distance and elevation in -90..90 degrees",
        ),
        CameraMount::ToolCarrier { offset_mm, rotation_deg } => require(
            finite(offset_mm) && finite(rotation_deg),
            "mount",
            "tool camera offset and rotation must be finite",
        ),
        CameraMount::Link { offset, .. } => {
            require(
                finite(&offset.translation) && finite(&offset.rotation_euler_deg),
                "mount/offset",
                "camera offset and rotation must be finite",
            );
        }
    }

    let [near, far] = camera.lens.planes_mm();
    require(
        near >= 0.01 && far.is_finite() && near < far && far / near <= 1e6,
        "lens",
        "camera range requires 0.01 mm <= near < far and far / near <= 1e6",
    );
    match &camera.lens {
        Lens::Pinhole { fov_vertical_deg, intrinsics, distortion, .. } => {
            require(
                fov_vertical_deg.is_some() ^ intrinsics.is_some(),
                "lens",
                "set one of vertical FOV or calibrated intrinsics",
            );
            if let Some(fov) = fov_vertical_deg {
                require(
                    (1.0..179.0).contains(fov),
                    "lens/fov_vertical_deg",
                    "vertical FOV must be in 1..179 degrees",
                );
            }
            if let Some(k) = intrinsics {
                let max_f32 = f64::from(f32::MAX);
                require(
                    k.fx > 0.0
                        && k.fy > 0.0
                        && [k.fx, k.fy, k.cx, k.cy, k.skew].iter().all(|v| v.abs() < max_f32),
                    "lens/intrinsics",
                    "intrinsics must be finite with positive focal lengths",
                );
            }
            if let Some(d) = distortion {
                require(
                    finite(&[d.k1, d.k2, d.k3, d.p1, d.p2]),
                    "lens/distortion",
                    "distortion coefficients must be finite",
                );
            }
        }
        Lens::Orthographic { width_mm, .. } => require(
            width_mm.is_finite() && *width_mm >= 0.01,
            "lens/width_mm",
            "orthographic width must be at least 0.01 mm",
        ),
    }
    let image = &camera.image;
    require(
        (16..=4096).contains(&image.width) && (16..=4096).contains(&image.height),
        "image",
        "image dimensions must be in 16..=4096 pixels",
    );
    require(matches!(image.msaa, 1 | 2 | 4), "image/msaa", "MSAA must be 1, 2 or 4");
    require(matches!(image.supersample, 1 | 2), "image/supersample", "supersampling must be 1 or 2");
    if let BackgroundKind::Solid { rgb } = &image.background {
        require(
            rgb.iter().all(|color| (0.0..=1.0).contains(color)),
            "image/background/rgb",
            "each background colour channel must be in 0..1",
        );
    }

    require(camera.effects.len() <= 8, "effects", "a camera may have at most eight sensor effects");
    for (index, effect) in camera.effects.iter().enumerate() {
        let (valid, message) = match *effect {
            SensorEffect::Exposure { stops, gamma } => (
                (-16.0..=16.0).contains(&stops) && (0.1..=8.0).contains(&gamma),
                "exposure requires stops in -16..16 and gamma in 0.1..8",
            ),
            SensorEffect::GaussianBlur { sigma_px } => {
                ((0.0..=16.0).contains(&sigma_px), "blur sigma must be in 0..16 pixels")
            }
            SensorEffect::Noise { shot, read, .. } => (
                (0.0..=1.0).contains(&shot) && (0.0..=1.0).contains(&read),
                "noise coefficients must be in 0..1",
            ),
            SensorEffect::Vignette { strength } => {
                ((0.0..=1.0).contains(&strength), "vignette strength must be in 0..1")
            }
            SensorEffect::ChromaticAberration { strength_px } => {
                ((0.0..=32.0).contains(&strength_px), "chromatic displacement must be in 0..32 pixels")
            }
        };
        require(valid, &format!("effects/{index}"), message);
    }
    if let LightingOverride::Camera { lights, ambient } = &camera.lighting {
        require((0.0..=1.0).contains(ambient), "lighting/ambient", "camera ambient light must be in 0..1");
        require(lights.len() <= 16, "lighting/lights", "a camera may have up to sixteen lights");
        for (index, light) in lights.iter().enumerate() {
            let valid = match light {
                CameraLight::Point { position_mm, intensity } => {
                    finite(position_mm) && intensity.is_finite() && *intensity >= 0.0
                }
                CameraLight::Spot { position_mm, direction, angle_deg, intensity } => {
                    finite(position_mm)
                        && finite(direction)
                        && direction.iter().any(|v| *v != 0.0)
                        && (0.01..90.0).contains(angle_deg)
                        && intensity.is_finite()
                        && *intensity >= 0.0
                }
            };
            require(
                valid,
                &format!("lighting/lights/{index}"),
                "invalid camera light position, intensity or direction",
            );
        }
    }
    if let LightingOverride::Ring { radius_mm, intensity } = camera.lighting {
        require(
            radius_mm.is_finite() && radius_mm > 0.0,
            "lighting/radius_mm",
            "ring radius must be positive",
        );
        require(
            intensity.is_finite() && intensity >= 0.0,
            "lighting/intensity",
            "ring intensity must be non-negative",
        );
    }
    if let CameraMount::Link { link, .. } = &camera.mount {
        if !machine.tree.links.iter().any(|entry| entry.link_id == *link) {
            findings.push(DefinitionFinding::new(
                DEF_UNKNOWN_REFERENCE,
                format!("{base}/mount/link"),
                format!("camera link `{}` is not in this machine", link.as_str()),
            ));
        }
    }
    findings
}

fn finite(values: &[f64]) -> bool {
    values.iter().all(|value| value.is_finite())
}

fn valid_view(eye: [f64; 3], target: [f64; 3], up: [f64; 3]) -> bool {
    if !finite(&eye) || !finite(&target) || !finite(&up) {
        return false;
    }
    // Normalize first so the angular tolerance is independent of the chosen units and lengths.
    let look = std::array::from_fn(|i| target[i] - eye[i]);
    let length = |v: [f64; 3]| v[0].hypot(v[1]).hypot(v[2]);
    let look_length = length(look);
    let up_length = length(up);
    if !look_length.is_finite() || look_length <= 1e-9 || !up_length.is_finite() || up_length <= 1e-9 {
        return false;
    }
    let look = look.map(|value| value / look_length);
    let up = up.map(|value| value / up_length);
    length([
        look[1] * up[2] - look[2] * up[1],
        look[2] * up[0] - look[0] * up[2],
        look[0] * up[1] - look[1] * up[0],
    ]) > 1e-6
}
