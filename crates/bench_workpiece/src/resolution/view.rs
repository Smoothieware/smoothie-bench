//! Screen-space level of a cell for a camera (spec 12 section 12.6, plan 12 AR-10). The UI ports the same
//! function for client-side decimation and checks it against a table this module emits.
use crate::types::Aabb;
use bench_types::resolution::{ViewCamera, ViewportPx};
use glam::DVec3;

/// Guard band around the frustum (fraction of the half-angle extent).
pub const FRUSTUM_GUARD: f64 = 0.1;

/// A camera prepared for many cell queries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewState {
    eye: DVec3,
    forward: DVec3,
    right: DVec3,
    up: DVec3,
    /// `tan(fov_y / 2)` for a perspective camera; `None` for orthographic.
    tan_half_y: Option<f64>,
    /// Half visible height, mm (orthographic).
    half_height_mm: f64,
    aspect: f64,
    viewport_h: f64,
    /// `sqrt(1 + tan²)` of the half angles (X, Y): how far a sphere of radius 1 widens the frustum test.
    widen: (f64, f64),
}

impl ViewState {
    /// Prepares `camera` (part frame) for `viewport`; `None` for a degenerate camera (eye on the target, up
    /// along the view direction).
    #[must_use]
    pub fn new(camera: &ViewCamera, viewport: ViewportPx) -> Option<Self> {
        let (position, target, up, tan_half_y, half_height_mm) = match camera {
            ViewCamera::Perspective { position, target, up, fov_y_deg } => {
                (position, target, up, Some((fov_y_deg.to_radians() * 0.5).tan()), 0.0)
            }
            ViewCamera::Orthographic { position, target, up, height_mm } => {
                (position, target, up, None, height_mm * 0.5)
            }
        };
        let eye = DVec3::from_array(*position);
        let forward = (DVec3::from_array(*target) - eye).try_normalize()?;
        // An up vector parallel to the view (a top view of a Z-up machine with up = Z) only fixes the roll,
        // which does not change what the camera sees at this level of detail: fall back to another axis.
        let right = [DVec3::from_array(*up), DVec3::Y, DVec3::X]
            .into_iter()
            .find_map(|candidate| forward.cross(candidate).try_normalize())?;
        let up = right.cross(forward);
        let viewport_h = f64::from(viewport.height.max(1));
        let aspect = f64::from(viewport.width.max(1)) / viewport_h;
        let widen = tan_half_y.map_or((1.0, 1.0), |ty| {
            let tx = ty * aspect;
            ((1.0 + tx * tx).sqrt(), (1.0 + ty * ty).sqrt())
        });
        Some(Self { eye, forward, right, up, tan_half_y, half_height_mm, aspect, viewport_h, widen })
    }

    /// Eye position.
    #[must_use]
    pub fn eye(&self) -> DVec3 {
        self.eye
    }

    /// Whether the box (as its bounding sphere) meets the frustum widened by [`FRUSTUM_GUARD`].
    #[must_use]
    pub fn sees(&self, bbox: &Aabb) -> bool {
        let center = (bbox.min + bbox.max) * 0.5;
        let radius = (bbox.max - bbox.min).length() * 0.5;
        let rel = center - self.eye;
        let (x, y, z) = (rel.dot(self.right), rel.dot(self.up), rel.dot(self.forward));
        if z < -radius {
            return false;
        }
        let guard = 1.0 + FRUSTUM_GUARD;
        match self.tan_half_y {
            Some(ty) => {
                let tx = ty * self.aspect;
                x.abs() <= z.max(0.0) * tx * guard + radius * self.widen.0
                    && y.abs() <= z.max(0.0) * ty * guard + radius * self.widen.1
            }
            None => {
                x.abs() <= self.half_height_mm * self.aspect * guard + radius
                    && y.abs() <= self.half_height_mm * guard + radius
            }
        }
    }

    /// Millimetres per screen pixel at the point of `bbox` nearest to the eye (at least 1 µm away, so a cell
    /// around the eye gets the finest level).
    #[must_use]
    pub fn mm_per_pixel(&self, bbox: &Aabb) -> f64 {
        match self.tan_half_y {
            Some(ty) => {
                let nearest = self.eye.clamp(bbox.min, bbox.max);
                let dist = (nearest - self.eye).length().max(1e-3);
                2.0 * dist * ty / self.viewport_h
            }
            None => 2.0 * self.half_height_mm / self.viewport_h,
        }
    }

    /// Raw (unfloored) wanted level of `bbox`: `log2(mm_per_px * target_pixels_per_cell / full_pitch)`, or
    /// `None` when the camera does not see the box; also the screen pixels covered by one cell edge squared.
    #[must_use]
    pub fn raw_level(
        &self,
        bbox: &Aabb,
        full_pitch_mm: f64,
        target_pixels_per_cell: f64,
    ) -> Option<(f64, f64)> {
        if !self.sees(bbox) {
            return None;
        }
        let mm_px = self.mm_per_pixel(bbox);
        let edge = (bbox.max - bbox.min).max_element();
        let pixels = (edge / mm_px).powi(2).min(1e12);
        Some(((mm_px * target_pixels_per_cell / full_pitch_mm).log2(), pixels))
    }
}

/// Integer level from a raw level: `clamp(floor(raw), 0, k_max)`.
#[must_use]
pub fn level_of_raw(raw: f64, k_max: i8) -> i8 {
    if raw.is_nan() {
        return k_max;
    }
    raw.floor().clamp(0.0, f64::from(k_max)) as i8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam(z: f64) -> ViewState {
        let camera = ViewCamera::Perspective {
            position: [5.0, 5.0, z],
            target: [5.0, 5.0, 0.0],
            up: [0.0, 1.0, 0.0],
            fov_y_deg: 45.0,
        };
        ViewState::new(&camera, ViewportPx { width: 1600, height: 900 }).expect("camera")
    }

    fn cell() -> Aabb {
        Aabb { min: DVec3::ZERO, max: DVec3::new(10.0, 10.0, 1.0) }
    }

    #[test]
    fn an_up_vector_along_the_view_falls_back_to_another_axis() {
        let camera = ViewCamera::Perspective {
            position: [5.0, 5.0, 50.0],
            target: [5.0, 5.0, 0.0],
            up: [0.0, 0.0, 1.0],
            fov_y_deg: 45.0,
        };
        let view = ViewState::new(&camera, ViewportPx { width: 1600, height: 900 }).expect("top view");
        assert!(view.sees(&cell()));
    }

    #[test]
    fn closer_cameras_want_finer_levels() {
        let mut last = f64::INFINITY;
        for z in [5000.0, 2000.0, 800.0, 300.0, 100.0, 30.0, 10.0, 3.0] {
            let (raw, _) = cam(z).raw_level(&cell(), 0.1, 1.5).expect("seen");
            assert!(raw <= last, "z {z}: {raw} > {last}");
            last = raw;
        }
        assert_eq!(level_of_raw(last, 6), 0);
        assert_eq!(level_of_raw(cam(5000.0).raw_level(&cell(), 0.1, 1.5).expect("seen").0, 6), 6);
    }

    #[test]
    fn boxes_behind_or_beside_the_camera_are_not_seen() {
        let v = cam(100.0);
        let behind = Aabb { min: DVec3::new(0.0, 0.0, 200.0), max: DVec3::new(10.0, 10.0, 210.0) };
        assert!(v.raw_level(&behind, 0.1, 1.5).is_none());
        let beside = Aabb { min: DVec3::new(500.0, 0.0, 0.0), max: DVec3::new(510.0, 10.0, 1.0) };
        assert!(!v.sees(&beside));
        let ortho = ViewCamera::Orthographic {
            position: [5.0, 5.0, 100.0],
            target: [5.0, 5.0, 0.0],
            up: [0.0, 1.0, 0.0],
            height_mm: 90.0,
        };
        let o = ViewState::new(&ortho, ViewportPx { width: 900, height: 900 }).expect("ortho");
        assert!((o.mm_per_pixel(&cell()) - 0.1).abs() < 1e-12);
        assert!(ViewState::new(
            &ViewCamera::Orthographic {
                position: [0.0; 3],
                target: [0.0; 3],
                up: [0.0, 0.0, 1.0],
                height_mm: 1.0
            },
            ViewportPx { width: 1, height: 1 }
        )
        .is_none());
    }
}
