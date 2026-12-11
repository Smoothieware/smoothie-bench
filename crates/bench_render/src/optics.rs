//! Brown–Conrady reference mapping and the bounds of the undistorted raster.
use crate::camera::Camera;
use bench_config::definition::BrownConrady;
use glam::DVec2;

/// Project ideal normalized coordinates through a calibrated lens.
pub fn distort(point: DVec2, d: BrownConrady) -> DVec2 {
    let (radial, _) = radial_terms(point.length_squared(), d);
    let xy = point.x * point.y;
    let r2 = point.length_squared();
    point * radial
        + DVec2::new(
            2.0 * d.p1 * xy + d.p2 * (r2 + 2.0 * point.x * point.x),
            d.p1 * (r2 + 2.0 * point.y * point.y) + 2.0 * d.p2 * xy,
        )
}

fn radial_terms(r2: f64, d: BrownConrady) -> (f64, f64) {
    (1.0 + r2 * (d.k1 + r2 * (d.k2 + r2 * d.k3)), d.k1 + r2 * (2.0 * d.k2 + 3.0 * r2 * d.k3))
}

/// Recover the undistorted ray by inverting the Brown–Conrady Jacobian on the central branch.
///
/// Returns none when the calibration has no convergent inverse at the requested point.
#[must_use]
pub fn undistort(point: DVec2, d: BrownConrady) -> Option<DVec2> {
    let mut ray = point;
    for _ in 0..8 {
        let DVec2 { x, y } = ray;
        let (radial, slope) = radial_terms(ray.length_squared(), d);
        let xx = radial + 2.0 * x * x * slope + 2.0 * d.p1 * y + 6.0 * d.p2 * x;
        let yy = radial + 2.0 * y * y * slope + 6.0 * d.p1 * y + 2.0 * d.p2 * x;
        let xy = 2.0 * x * y * slope + 2.0 * d.p1 * x + 2.0 * d.p2 * y;
        let det = xx * yy - xy * xy;
        if !det.is_finite() || det <= 1e-8 {
            return None;
        }
        let error = distort(ray, d) - point;
        ray -= DVec2::new(yy * error.x - xy * error.y, xx * error.y - xy * error.x) / det;
    }
    (ray.is_finite() && (distort(ray, d) - point).length() < 1e-7).then_some(ray)
}

/// Geometry resolution and offset of the undistorted source image (before supersampling).
pub(crate) struct RasterBounds {
    pub offset: [i32; 2],
    pub size: [u32; 2],
    pub supersample: u8,
    pub distortion: Option<BrownConrady>,
}

impl RasterBounds {
    pub(crate) fn for_camera(camera: &Camera) -> Result<Self, String> {
        let distortion = camera.distortion.filter(|d| *d != BrownConrady::default());
        let ([width, height], [mut low, mut high]) = {
            let [width, height] = camera.size.map(f64::from);
            ([width, height], [DVec2::ZERO, DVec2::new(width, height)])
        };
        if let Some(d) = distortion {
            for y in [0.0, height / 2.0, height] {
                for x in [0.0, width / 2.0, width] {
                    let ray = camera.pixel_ray(DVec2::new(x, y));
                    let mapped = camera.ray_pixel(
                        undistort(ray, d).ok_or("lens distortion has no inverse over this image")?,
                    );
                    low = low.min(mapped - DVec2::ONE);
                    high = high.max(mapped + DVec2::ONE);
                }
            }
        }
        let extent = DVec2::new(width, height);
        let low = low.floor().max(extent * -0.5);
        let high = high.ceil().min(extent * 1.5);
        let span = high - low;
        let supersample = camera.definition.image.supersample;
        let size = [(span.x as u32) * u32::from(supersample), (span.y as u32) * u32::from(supersample)];
        if u64::from(size[0]) * u64::from(size[1]) > 4096 * 4096 {
            return Err("overscan and supersampling exceed the camera raster pixel budget".into());
        }
        Ok(Self { offset: [low.x as i32, low.y as i32], size, supersample, distortion })
    }

    pub(crate) fn is_output(&self, camera: &Camera) -> bool {
        self.size == camera.size && self.distortion.is_none()
    }

    pub(crate) fn source_camera(&self, camera: &Camera) -> Camera {
        let mut source = camera.clone();
        let scale = f64::from(self.supersample);
        source.k[0][2] -= f64::from(self.offset[0]);
        source.k[1][2] -= f64::from(self.offset[1]);
        for row in &mut source.k[..2] {
            for value in row {
                *value *= scale;
            }
        }
        source.size = self.size;
        source
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_distortion_round_trips_ten_thousand_points() {
        let d = BrownConrady { k1: -0.17, k2: 0.065, k3: -0.014, p1: 0.002, p2: -0.001 };
        for x in 0..100 {
            for y in 0..100 {
                let ray = DVec2::new(f64::from(x) / 80.0 - 0.62, f64::from(y) / 100.0 - 0.5);
                assert!((undistort(distort(ray, d), d).unwrap() - ray).length() < 1e-9);
            }
        }
    }
}
