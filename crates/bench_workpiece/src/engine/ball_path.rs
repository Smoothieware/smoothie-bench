//! Continuous centre paths and the first intersection of a swept ball with a convex shape.
use crate::types::Aabb;
use glam::DVec3;

#[derive(Clone, Copy)]
pub(super) struct BallPath {
    pub start: DVec3,
    pub direction: DVec3,
    pub length: f64,
    pub radius: f64,
}

impl BallPath {
    pub fn new(start: DVec3, end: DVec3, radius: f64) -> Self {
        let delta = end - start;
        Self { start, direction: delta.normalize_or_zero(), length: delta.length(), radius }
    }

    pub fn point(self, at: f64) -> DVec3 {
        self.start + self.direction * at
    }

    pub fn bounds(self, end: f64) -> Aabb {
        let padding = DVec3::splat(self.radius);
        let end = self.point(end);
        Aabb { min: self.start.min(end) - padding, max: self.start.max(end) + padding }
    }

    pub fn first_point(self, point: DVec3) -> Option<f64> {
        let offset = point - self.start;
        if offset.length() - self.radius <= roundoff(self.radius) {
            return Some(0.0);
        }
        if self.length == 0.0 {
            return None;
        }
        let along = offset.dot(self.direction);
        let lateral = offset - self.direction * along;
        let reach = sphere_reach(self.radius, lateral.length_squared())?;
        let entry = (along - reach).max(0.0);
        (entry <= self.length && along + reach >= 0.0).then_some(entry)
    }

    /// Distance to the box is piecewise quadratic along the path. Between consecutive face
    /// crossings, the set of coordinates contributing to the distance is constant.
    pub fn first_box(self, bounds: Aabb, lo: f64, hi: f64) -> Option<f64> {
        if lo > hi {
            return None;
        }
        let distance2 = |at| {
            let point = self.point(at);
            point.distance_squared(point.clamp(bounds.min, bounds.max))
        };
        if distance2(lo) <= self.radius * self.radius {
            return Some(lo);
        }
        let mut cuts = [hi; 8];
        cuts[0] = lo;
        let mut count = 1;
        for i in 0..3 {
            if self.direction[i] == 0.0 {
                continue;
            }
            for plane in [bounds.min[i], bounds.max[i]] {
                let at = (plane - self.start[i]) / self.direction[i];
                if at > lo && at < hi {
                    cuts[count] = at;
                    count += 1;
                }
            }
        }
        cuts[..count].sort_unstable_by(f64::total_cmp);
        for pair in cuts[..=count].windows(2) {
            let (lo, hi) = (pair[0], pair[1]);
            let middle = (lo + hi) * 0.5;
            let point = self.point(middle);
            let clamped = point.clamp(bounds.min, bounds.max);
            let offset = point - clamped;
            let velocity = DVec3::select(point.cmpne(clamped), self.direction, DVec3::ZERO);
            let speed2 = velocity.length_squared();
            if speed2 == 0.0 {
                if sphere_reach(self.radius, offset.length_squared()).is_some() {
                    return Some(lo);
                }
                continue;
            }
            let closest = -offset.dot(velocity) / speed2;
            let Some(reach) = sphere_reach(self.radius, (offset + velocity * closest).length_squared())
            else {
                continue;
            };
            let range = reach / speed2.sqrt();
            let entry = middle + closest - range;
            if entry <= hi && middle + closest + range >= lo {
                return Some(entry.max(lo));
            }
        }
        None
    }

    pub fn first_convex(self, signed_distance: impl Fn(DVec3) -> f64) -> Option<f64> {
        let gap = |at| signed_distance(self.point(at)).max(0.0) - self.radius;
        if gap(0.0) <= roundoff(self.radius) {
            return Some(0.0);
        }
        if self.length == 0.0 {
            return None;
        }
        // Squared distance to a convex solid is convex. Search for its minimum even when
        // the distance only touches the threshold and has no crossing that a sample can find.
        let (mut lo, mut hi) = (0.0, self.length);
        for _ in 0..72 {
            let third = (hi - lo) / 3.0;
            if gap(lo + third) <= gap(hi - third) {
                hi -= third;
            } else {
                lo += third;
            }
        }
        hi = (lo + hi) * 0.5;
        if gap(hi) > roundoff(self.radius) {
            return None;
        }
        // Use a strict threshold for the crossing. The floating point margin above is only
        // for recognizing a numerically rounded minimum, never for inflating the ball.
        if gap(hi) >= 0.0 {
            return Some(hi);
        }
        lo = 0.0;
        for _ in 0..52 {
            let mid = (lo + hi) * 0.5;
            if gap(mid) <= 0.0 {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        Some(hi)
    }
}

/// Margin for the final distance calculation, in millimetres. This is not a geometric tolerance.
pub(super) fn roundoff(scale: f64) -> f64 {
    64.0 * f64::EPSILON * scale.max(1.0)
}

fn sphere_reach(radius: f64, lateral2: f64) -> Option<f64> {
    let radial2 = radius * radius - lateral2;
    let epsilon = roundoff(radius).mul_add(2.0 * radius, f64::MIN_POSITIVE);
    (radial2 >= -epsilon).then(|| radial2.max(0.0).sqrt())
}
