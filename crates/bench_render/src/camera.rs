//! Resolve a configured camera into computer-vision coordinates.
use bench_config::definition::{
    BrownConrady, CameraDefinition, CameraInfo, CameraMount, CameraProjection, Intrinsics, Lens, Transform,
};
use bench_machine::tree::{to_affine, transform_to_isometry};
use bench_types::resolution::ViewCamera;
use glam::{DAffine3, DMat3, DQuat, DVec2, DVec3};
/// Camera information exposed to image consumers.
#[derive(Clone, Debug)]
#[allow(clippy::struct_field_names)] // the suffix names the source frame
pub struct Camera {
    /// Output dimensions in pixels.
    pub size: [u32; 2],
    /// Intrinsics, row-major, in pixels (or pixels per millimetre for orthographic scales).
    pub k: [[f64; 3]; 3],
    /// World from camera, row-major. Translation is in metres.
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
    world_from_camera: DAffine3,
    pub(crate) world_from_mount: DAffine3,
}

impl Camera {
    /// Resolve a camera against the world transform of its mount.
    ///
    /// For a world or orbit camera this transform is identity. A transient pose adjustment uses the
    /// configured camera's local right, up and back axes (local −Z is the viewing direction).
    pub fn from_mount(
        definition: &CameraDefinition,
        world_from_mount: DAffine3,
        offset: Option<Transform>,
    ) -> Result<Self, String> {
        let [width, height] = [definition.image.width, definition.image.height];
        if !(16..=4096).contains(&width) || !(16..=4096).contains(&height) {
            return Err("camera requires dimensions between 16 and 4096 pixels".into());
        }
        let vision_axes = DAffine3::from_mat3(DMat3::from_diagonal(DVec3::new(1.0, -1.0, -1.0)));
        let local = match &definition.mount {
            CameraMount::Link { offset, .. } => to_affine(&transform_to_isometry(offset)) * vision_axes,
            CameraMount::ToolCarrier { offset_mm, rotation_deg } => {
                transform(Transform { translation: *offset_mm, rotation_euler_deg: *rotation_deg })
                    * vision_axes
            }
            CameraMount::World { position_mm, look_at_mm, up }
            | CameraMount::MachineFrame { position_mm, look_at_mm, up }
            | CameraMount::PartFrame { position_mm, look_at_mm, up } => look_at(
                DVec3::from_array(*position_mm),
                DVec3::from_array(*look_at_mm),
                DVec3::from_array(*up),
            )?,
            CameraMount::Orbit { target_mm, distance_mm, azimuth_deg, elevation_deg } => {
                let target = DVec3::from_array(*target_mm);
                let (sin_a, cos_a) = azimuth_deg.to_radians().sin_cos();
                let (sin_e, cos_e) = elevation_deg.to_radians().sin_cos();
                let offset = DVec3::new(cos_a * cos_e, sin_a * cos_e, sin_e) * *distance_mm;
                let up = DVec3::new(-cos_a * sin_e, -sin_a * sin_e, cos_e);
                look_at(target + offset, target, up)?
            }
        };
        let adjustment =
            offset.map_or(DAffine3::IDENTITY, |offset| vision_axes * transform(offset) * vision_axes);
        let world_from_camera = world_from_mount * local * adjustment;
        if !world_from_camera.is_finite() {
            return Err("camera transform is not finite".into());
        }
        let cx = f64::from(width) / 2.0;
        let cy = f64::from(height) / 2.0;
        let (projection, calibration, distortion) = match &definition.lens {
            Lens::Pinhole { fov_vertical_deg, intrinsics, distortion, .. } => {
                let calibration = match (fov_vertical_deg, intrinsics) {
                    (Some(fov), None) => {
                        let focal = cy / (fov.to_radians() / 2.0).tan();
                        Intrinsics { fx: focal, fy: focal, cx, cy, skew: 0.0 }
                    }
                    (None, Some(intrinsics)) => *intrinsics,
                    _ => return Err("camera requires exactly one of FOV or calibrated intrinsics".into()),
                };
                (CameraProjection::Pinhole, calibration, *distortion)
            }
            Lens::Orthographic { width_mm, .. } => {
                let scale = f64::from(width) / *width_mm;
                let height_mm = f64::from(height) / scale;
                (
                    CameraProjection::Orthographic { width_mm: *width_mm, height_mm },
                    Intrinsics { fx: scale, fy: scale, cx, cy, skew: 0.0 },
                    None,
                )
            }
        };
        let Intrinsics { fx, fy, cx, cy, skew } = calibration;
        let k = [[fx, skew, cx], [0.0, fy, cy], [0.0, 0.0, 1.0]];
        let rotation = world_from_camera.matrix3.transpose().to_cols_array_2d();
        let delta = world_from_camera.translation / 1000.0;
        let [near_mm, far_mm] = definition.lens.planes_mm();
        Ok(Self {
            size: [width, height],
            k,
            world_from_camera_metres: [
                [rotation[0][0], rotation[0][1], rotation[0][2], delta.x],
                [rotation[1][0], rotation[1][1], rotation[1][2], delta.y],
                [rotation[2][0], rotation[2][1], rotation[2][2], delta.z],
                [0.0, 0.0, 0.0, 1.0],
            ],
            rotation_quaternion: DQuat::from_mat3(&world_from_camera.matrix3).to_array(),
            rotation_matrix: rotation,
            projection,
            distortion,
            near_mm,
            far_mm,
            definition: definition.clone(),
            world_from_camera,
            world_from_mount,
        })
    }

    /// Resolved calibration to return to the image consumer.
    pub fn info(&self) -> CameraInfo {
        CameraInfo {
            size: self.size,
            k: self.k,
            world_from_camera_metres: self.world_from_camera_metres,
            rotation_quaternion: self.rotation_quaternion,
            rotation_matrix: self.rotation_matrix,
            projection: self.projection,
            distortion: self.distortion,
            near_mm: self.near_mm,
            far_mm: self.far_mm,
            definition: self.definition.clone(),
        }
    }

    /// Camera-relative point. Rebase before converting any component to f32.
    pub fn point(&self, world: DVec3) -> DVec3 {
        self.world_from_camera.matrix3.transpose() * (world - self.world_from_camera.translation)
    }

    /// Camera-relative direction without a translation.
    pub fn direction(&self, world: DVec3) -> DVec3 {
        self.world_from_camera.matrix3.transpose() * world
    }

    /// Camera frustum for a planner whose coordinates are in the part frame.
    pub fn view_in_part(&self, world_from_part: DAffine3) -> ViewCamera {
        let transform = world_from_part.inverse() * self.world_from_camera;
        let position = transform.translation.to_array();
        let target = (transform.translation + transform.matrix3.z_axis).to_array();
        let up = (-transform.matrix3.y_axis).to_array();
        match self.projection {
            CameraProjection::Pinhole => {
                // Include skew, off-centre calibration and the extra rays needed by lens distortion.
                let [width, height] = self.size.map(f64::from);
                let [low, high] = crate::optics::RasterBounds::for_camera(self).map_or(
                    [DVec2::ZERO, DVec2::new(width, height)],
                    |raster| {
                        let low = DVec2::from_array(raster.offset.map(f64::from));
                        let size =
                            DVec2::from_array(raster.size.map(f64::from)) / f64::from(raster.supersample);
                        [low, low + size]
                    },
                );
                let half_tan = [low, DVec2::new(high.x, low.y), DVec2::new(low.x, high.y), high]
                    .into_iter()
                    .map(|pixel| {
                        let ray = self.pixel_ray(pixel).abs();
                        ray.y.max(ray.x * height / width)
                    })
                    .fold(0.001, f64::max);
                let fov_y_deg = (half_tan.atan().to_degrees() * 2.0).min(178.99);
                ViewCamera::Perspective { position, target, up, fov_y_deg }
            }
            CameraProjection::Orthographic { height_mm, .. } => {
                ViewCamera::Orthographic { position, target, up, height_mm }
            }
        }
    }

    /// Optical direction of a pixel expressed in normalized camera coordinates.
    pub fn pixel_ray(&self, pixel: DVec2) -> DVec2 {
        let y = (pixel.y - self.k[1][2]) / self.k[1][1];
        DVec2::new((pixel.x - self.k[0][2] - self.k[0][1] * y) / self.k[0][0], y)
    }

    /// Perspective projection of normalized coordinates, without lens distortion.
    pub fn ray_pixel(&self, point: DVec2) -> DVec2 {
        DVec2::new(
            self.k[0][0] * point.x + self.k[0][1] * point.y + self.k[0][2],
            self.k[1][1] * point.y + self.k[1][2],
        )
    }

    /// Homogeneous WebGPU clip coordinates for a camera-relative point in millimetres.
    pub fn clip(&self, point: DVec3) -> [f32; 4] {
        let [width, height] = self.size.map(f64::from);
        let (depth, w) = match self.projection {
            CameraProjection::Pinhole => {
                (self.far_mm / (self.far_mm - self.near_mm) * (point.z - self.near_mm), point.z)
            }
            CameraProjection::Orthographic { .. } => {
                ((point.z - self.near_mm) / (self.far_mm - self.near_mm), 1.0)
            }
        };
        let x = self.k[0][0] * point.x + self.k[0][1] * point.y + self.k[0][2] * w;
        let y = self.k[1][1] * point.y + self.k[1][2] * w;
        [(2.0 * x / width - w) as f32, (w - 2.0 * y / height) as f32, depth as f32, w as f32]
    }
}

fn transform(definition: Transform) -> DAffine3 {
    to_affine(&transform_to_isometry(&definition))
}

fn look_at(eye: DVec3, target: DVec3, up: DVec3) -> Result<DAffine3, String> {
    let forward = (target - eye).try_normalize().ok_or("camera position equals its target")?;
    let right = forward.cross(up.normalize_or_zero());
    if !right.is_finite() || right.length() <= 1e-6 {
        return Err("camera up is parallel to its viewing direction".into());
    }
    let right = right.normalize();
    let down = forward.cross(right);
    Ok(DAffine3::from_mat3_translation(DMat3::from_cols(right, down, forward), eye))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bench_config::definition::Transform;
    use serde_json::json;

    #[test]
    fn camera_projection_converts_down_and_rebases_far_from_origin() {
        let camera: CameraDefinition = serde_json::from_value(json!({
            "camera_id": "test", "attached_to": "base", "offset": Transform::default(),
            "width": 640, "height": 480, "fov_deg": 90.0
        }))
        .unwrap();
        let origin = DVec3::splat(1_000_000.0);
        let camera = Camera::from_mount(&camera, DAffine3::from_translation(origin), None).unwrap();
        let point = camera.point(origin + DVec3::new(10.0, -20.0, -100.0));
        assert_eq!(point, DVec3::new(10.0, 20.0, 100.0));
        let [x, y, _, w] = camera.clip(point);
        assert!(((x / w + 1.0) * 320.0 - 344.0).abs() < 0.01);
        assert!(((1.0 - y / w) * 240.0 - 288.0).abs() < 0.01);
    }

    #[test]
    fn camera_intrinsics_use_skew_and_principal_point() {
        let camera: CameraDefinition = serde_json::from_value(json!({
            "id": "test",
            "mount": {"kind": "world", "position_mm": [0.0, 0.0, 0.0], "look_at_mm": [0.0, 1.0, 0.0], "up": [0.0, 0.0, 1.0]},
            "lens": {"kind": "pinhole", "intrinsics": {"fx": 500.0, "fy": 510.0, "cx": 280.0, "cy": 195.0, "skew": 4.0}},
            "image": {"width": 640, "height": 480}
        })).unwrap();
        let camera = Camera::from_mount(&camera, DAffine3::IDENTITY, None).unwrap();
        let [x, y, _, w] = camera.clip(camera.point(DVec3::new(10.0, 100.0, 20.0)));
        assert!(((x / w + 1.0) * 320.0 - 329.2).abs() < 1e-4);
        assert!(((1.0 - y / w) * 240.0 - 93.0).abs() < 1e-4);
        let pixel = DVec2::new(47.0, 121.0);
        assert!((camera.ray_pixel(camera.pixel_ray(pixel)) - pixel).length() < 1e-12);
    }

    #[allow(clippy::float_cmp)] // the projected values are exactly representable
    #[test]
    fn camera_orthographic_coordinates_do_not_depend_on_depth() {
        let camera: CameraDefinition = serde_json::from_value(json!({
            "id": "top",
            "mount": {"kind": "orbit", "target_mm": [0.0, 0.0, 0.0], "distance_mm": 80.0,
                "azimuth_deg": 0.0, "elevation_deg": 90.0},
            "lens": {"kind": "orthographic", "width_mm": 200.0, "near_mm": 10.0, "far_mm": 110.0},
            "image": {"width": 200, "height": 100}
        }))
        .unwrap();
        let camera = Camera::from_mount(&camera, DAffine3::IDENTITY, None).unwrap();
        let [x, y, near, w] = camera.clip(DVec3::new(25.0, 25.0, 10.0));
        assert_eq!([x, y, near, w], [0.25, -0.5, 0.0, 1.0]);
        let [x, y, far, w] = camera.clip(DVec3::new(25.0, 25.0, 110.0));
        assert_eq!([x, y, far, w], [0.25, -0.5, 1.0, 1.0]);
        assert!(matches!(
            camera.view_in_part(DAffine3::IDENTITY),
            ViewCamera::Orthographic { height_mm: 100.0, .. }
        ));
    }
}
