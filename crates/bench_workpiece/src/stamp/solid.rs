//! Continuous distances and whole-ball containment for prepared stamps.
use super::{PreparedBody, PreparedFrustum, PreparedShape};
use crate::tool_profile::Frustum;
use crate::types::Aabb;
use glam::{DMat3, DQuat, DVec2, DVec3};

/// A convex component of a prepared stamp, with its exact continuous distance field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ConvexStamp {
    Box { centre: DVec3, inverse: DQuat, half: DVec3 },
    Frustum { tip: DVec3, inverse: DQuat, delta: DVec3, shape: Frustum },
}

impl ConvexStamp {
    /// A hash that is equal for equal components (`==` compares the floats, so `-0.0` and `0.0` agree here).
    /// Used to find earlier identical components without comparing against every one of them.
    pub(crate) fn identity_key(&self) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let mut mix = |value: f64| {
            // `+ 0.0` turns -0.0 into 0.0, the only two floats that compare equal with different bits.
            hash = (hash ^ (value + 0.0).to_bits()).wrapping_mul(0x0100_0000_01b3).rotate_left(29);
        };
        let vec3 = |mix: &mut dyn FnMut(f64), v: DVec3| {
            mix(v.x);
            mix(v.y);
            mix(v.z);
        };
        match self {
            Self::Box { centre, inverse, half } => {
                mix(1.0);
                vec3(&mut mix, *centre);
                [inverse.x, inverse.y, inverse.z, inverse.w].into_iter().for_each(&mut mix);
                vec3(&mut mix, *half);
            }
            Self::Frustum { tip, inverse, delta, shape } => {
                mix(2.0);
                vec3(&mut mix, *tip);
                [inverse.x, inverse.y, inverse.z, inverse.w].into_iter().for_each(&mut mix);
                vec3(&mut mix, *delta);
                [shape.h0, shape.h1, shape.r0, shape.r1].into_iter().for_each(&mut mix);
            }
        }
        hash
    }

    /// An axis-aligned box that contains the whole component, `(min, max)`.
    pub(crate) fn world_bounds(self) -> (DVec3, DVec3) {
        let (centre, rotation, half) = match self {
            Self::Box { centre, inverse, half } => (centre, inverse.conjugate(), half),
            Self::Frustum { tip, inverse, delta, shape } => {
                let Frustum { h0, h1, r0, r1 } = shape;
                let radius = r0.abs().max(r1.abs());
                let (z0, z1) = (h0.min(h1), h0.max(h1));
                // `delta.z` does not move the cross-section (heights stay between h0 and h1); it is
                // included anyway, as in `bounding_sphere`.
                let half = DVec3::new(
                    delta.x.abs() * 0.5 + radius,
                    delta.y.abs() * 0.5 + radius,
                    (z1 - z0) * 0.5 + delta.z.abs() * 0.5,
                );
                let local = DVec3::new(delta.x * 0.5, delta.y * 0.5, (z0 + z1) * 0.5);
                let rotation = inverse.conjugate();
                (tip + rotation * local, rotation, half)
            }
        };
        let matrix = DMat3::from_quat(rotation);
        let extent = DVec3::new(
            matrix.x_axis.x.abs() * half.x + matrix.y_axis.x.abs() * half.y + matrix.z_axis.x.abs() * half.z,
            matrix.x_axis.y.abs() * half.x + matrix.y_axis.y.abs() * half.y + matrix.z_axis.y.abs() * half.z,
            matrix.x_axis.z.abs() * half.x + matrix.y_axis.z.abs() * half.y + matrix.z_axis.z.abs() * half.z,
        );
        // Padding far above rounding error and far below any margin the queries use.
        let pad = DVec3::splat(1e-7);
        (centre - extent - pad, centre + extent + pad)
    }

    pub(crate) fn axis_box(bounds: Aabb) -> Self {
        Self::Box {
            centre: (bounds.min + bounds.max) * 0.5,
            inverse: DQuat::IDENTITY,
            half: (bounds.max - bounds.min) * 0.5,
        }
    }

    /// A sphere that contains the whole component: `(centre, radius)`.
    pub(crate) fn bounding_sphere(self) -> (DVec3, f64) {
        match self {
            Self::Box { centre, half, .. } => (centre, half.length()),
            Self::Frustum { tip, inverse, delta, shape } => {
                let Frustum { h0, h1, r0, r1 } = shape;
                // The tool shape is swept along `delta` in the plane only; heights stay between h0 and h1.
                let local = DVec3::new(delta.x * 0.5, delta.y * 0.5, (h0 + h1) * 0.5);
                let lateral = delta.truncate().length() * 0.5 + r0.abs().max(r1.abs());
                let axial = (h1 - h0).abs() * 0.5;
                (tip + inverse.conjugate() * local, lateral.hypot(axial) + delta.z.abs() * 0.5 + 1e-9)
            }
        }
    }

    /// Signed distance and closest point on the component's boundary.
    pub(crate) fn project(self, point: DVec3) -> (f64, DVec3) {
        match self {
            Self::Box { centre, inverse, half } => {
                let local = inverse * (point - centre);
                let offset = local.abs() - half;
                if offset.max_element() > 0.0 {
                    let nearest = local.clamp(-half, half);
                    return (local.distance(nearest), centre + inverse.conjugate() * nearest);
                }
                let side = (0..3).max_by(|&a, &b| offset[a].total_cmp(&offset[b])).unwrap_or(0);
                let mut nearest = local;
                nearest[side] = half[side].copysign(local[side]);
                (offset[side], centre + inverse.conjugate() * nearest)
            }
            Self::Frustum { tip, inverse, delta, shape } => {
                let local = inverse * (point - tip);
                let along = if delta == DVec3::ZERO {
                    DVec3::ZERO
                } else {
                    delta * (local.dot(delta) / delta.length_squared()).clamp(0.0, 1.0)
                };
                let radial = (local - along).truncate();
                let rz = DVec2::new(radial.length(), local.z);
                let Frustum { h0, h1, r0, r1 } = shape;
                // Rotating the three exposed edges of this cross-section gives the caps and mantle.
                // The centre line is not a surface. Translation replaces each circular section by
                // a stadium with the same radius and the same closest radial distance.
                let ends = [DVec2::new(r0, h0), DVec2::new(r1, h1)];
                let mut nearest = DVec2::new(rz.x.min(r0), h0);
                for candidate in [DVec2::new(rz.x.min(r1), h1), {
                    let side = ends[1] - ends[0];
                    ends[0] + side * ((rz - ends[0]).dot(side) / side.length_squared()).clamp(0.0, 1.0)
                }] {
                    if candidate.distance_squared(rz) < nearest.distance_squared(rz) {
                        nearest = candidate;
                    }
                }
                let distance = nearest.distance(rz);
                let inside = (h0..=h1).contains(&rz.y) && rz.x <= r0 + (r1 - r0) * (rz.y - h0) / (h1 - h0);
                let direction = radial
                    .try_normalize()
                    .unwrap_or_else(|| DVec2::new(-delta.y, delta.x).try_normalize().unwrap_or(DVec2::X));
                let nearest = along + (direction * nearest.x).extend(nearest.y);
                (if inside { -distance } else { distance }, tip + inverse.conjugate() * nearest)
            }
        }
    }
}

impl PreparedBody {
    pub(crate) fn convex_components(&self, mut visit: impl FnMut(ConvexStamp)) {
        match &self.shape {
            // A ring is non-convex. Its outer cylinder alone would erase the core.
            PreparedShape::Ring { .. } => {}
            PreparedShape::Box { centre, inverse, half } => {
                visit(ConvexStamp::Box { centre: *centre, inverse: *inverse, half: *half });
            }
            PreparedShape::Revolved { frusta, tip, inverse } => {
                for frustum in frusta {
                    visit(ConvexStamp::Frustum {
                        tip: *tip,
                        inverse: inverse.unwrap_or(DQuat::IDENTITY),
                        delta: DVec3::ZERO,
                        shape: frustum.f,
                    });
                }
            }
            PreparedShape::Swept { frusta, tip, delta } => {
                for frustum in frusta {
                    visit(ConvexStamp::Frustum {
                        tip: *tip,
                        inverse: DQuat::IDENTITY,
                        delta: *delta,
                        shape: frustum.f,
                    });
                }
            }
        }
    }

    /// Certifies that the entire closed ball lies within one of the prepared convex volumes.
    /// A ball spanning several adjoining frusta may return false.
    #[must_use]
    pub(crate) fn contains_ball(&self, centre: DVec3, radius: f64) -> bool {
        let inside_profile = |local: DVec3, frusta: &[PreparedFrustum]| {
            let radial = local.x.hypot(local.y);
            frusta.iter().any(|frustum| {
                let f = &frustum.f;
                let slope = frustum.k;
                local.z - radius > f.h0
                    && local.z + radius < f.h1
                    && radial + radius * slope.hypot(1.0) < f.r0 + slope * (local.z - f.h0)
            })
        };
        match &self.shape {
            PreparedShape::Ring { tip, inverse, inside, outside } => {
                let local = *inverse * (centre - *tip);
                let r = local.x.hypot(local.y);
                local.z > radius && local.z + radius < outside.f.h1 &&
                    r + radius < outside.f.r0 &&
                    r > inside.f.r0 + inside.k * local.z + radius * inside.k.hypot(1.0)
            }
            PreparedShape::Box { centre: origin, inverse, half } => {
                ((*inverse * (centre - *origin)).abs() + DVec3::splat(radius)).cmplt(*half).all()
            }
            PreparedShape::Revolved { frusta, tip, inverse } => {
                let local = centre - *tip;
                inside_profile(inverse.map_or(local, |rotation| rotation * local), frusta)
            }
            PreparedShape::Swept { frusta, tip, delta } => {
                let local = centre - *tip;
                let along = if *delta == DVec3::ZERO {
                    0.0
                } else {
                    (local.dot(*delta) / delta.length_squared()).clamp(0.0, 1.0)
                };
                inside_profile(local - *delta * along, frusta)
            }
        }
    }
}
