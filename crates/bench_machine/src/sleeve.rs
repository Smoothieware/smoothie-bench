//! Corner guard of the segmenter (spec 03 3.10.1): a segment is a straight chord, so every position passed while
//! it is open must stay within a tolerance of that chord. Each such position allows a cone of chord directions
//! from the segment start; one cone inscribed in their intersection is kept, so the test costs O(1) per step.
use glam::{DQuat, DVec3};

/// The allowed chord directions of the open segment, as offsets from its start.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Sleeve {
    /// Axis and half angle, radians (`None` until a position is farther than the tolerance from the start).
    cone: Option<(DVec3, f64)>,
    /// Farthest distance from the start passed so far.
    reach: f64,
}

impl Sleeve {
    /// Records a position the chord has to pass near.
    pub(crate) fn pass(&mut self, offset: DVec3, tolerance: f64) {
        let distance = offset.length();
        self.reach = self.reach.max(distance);
        if distance <= tolerance {
            return;
        }
        let (axis, half) = (offset / distance, (tolerance / distance).asin());
        let Some((old_axis, old_half)) = self.cone else {
            self.cone = Some((axis, half));
            return;
        };
        let between = old_axis.angle_between(axis);
        if between + half <= old_half {
            self.cone = Some((axis, half));
        } else if between + old_half > half {
            let kept = ((old_half + half - between) * 0.5).max(0.0);
            let turn = DQuat::from_rotation_arc(old_axis, axis);
            let toward = ((old_half - kept) / between.max(1e-12)).clamp(0.0, 1.0);
            self.cone = Some((DQuat::IDENTITY.slerp(turn, toward) * old_axis, kept));
        }
    }

    /// Whether a chord ending at `offset` passes near every recorded position (a path turning back does not).
    pub(crate) fn admits(&self, offset: DVec3, tolerance: f64) -> bool {
        if offset.length() + tolerance < self.reach {
            return false;
        }
        self.cone.is_none_or(|(axis, half)| axis.angle_between(offset) <= half + 1e-9)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_straight_staircase_is_admitted_and_a_corner_is_not() {
        let mut sleeve = Sleeve::default();
        for i in 1..40 {
            // Steps of 0.0125 mm alternating between x and y: a 45 degree line.
            let p = DVec3::new(f64::from((i + 1) / 2), f64::from(i / 2), 0.0) * 0.0125;
            assert!(sleeve.admits(p, 0.03), "step {i}");
            sleeve.pass(p, 0.03);
        }
        let corner = sleeve.clone();
        assert!(!corner.admits(DVec3::new(0.45, 0.2375, 0.0), 0.03));
        assert!(!corner.admits(DVec3::new(0.05, 0.05, 0.0), 0.03), "turning back");
    }
}
