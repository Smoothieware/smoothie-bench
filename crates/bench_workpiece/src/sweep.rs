//! Sweep substeps (spec 04 4.10.3, plan 04 WP-14): a body moved from one pose to another is stamped at poses
//! spaced at most `min(max_substep, pitch / 2)` apart, with the axis interpolated by spherical linear
//! interpolation so the far end of the tool moves less than one linear step per substep.
use crate::error::WorkpieceError;
use crate::stamp::{BodyPose, PreparedBody, StampBody};
use crate::types::Aabb;
use glam::DVec3;
use serde::{Deserialize, Serialize};

/// Most substeps one sweep may have; longer sweeps are split by the caller.
pub const MAX_SUBSTEPS: u64 = 100_000;

/// A body pose in `PartFrame`: position, unit axis, roll.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    /// Tip (or box centre), mm.
    pub position: DVec3,
    /// Unit body axis.
    pub axis: DVec3,
    /// Roll, radians (boxes only).
    pub roll: f64,
}

impl Pose {
    /// A pose with zero roll.
    #[must_use]
    pub fn new(position: DVec3, axis: DVec3) -> Self {
        Self { position, axis: axis.normalize(), roll: 0.0 }
    }

    /// The body pose of this pose.
    #[must_use]
    pub fn body(&self) -> BodyPose {
        BodyPose { tip: self.position, axis: self.axis, roll: self.roll }
    }
}

/// How a sweep is cut into stamps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SubstepPlan {
    /// Number of intervals between stamps (`count + 1` stamps).
    pub count: u32,
    /// Linear spacing bound used, mm.
    pub linear_step: f64,
    /// Angular spacing bound used, radians.
    pub angular_step: f64,
    /// Angle between the start and end axes, radians.
    pub angle: f64,
}

/// Plans the substeps of a sweep (`WP_SWEEP_TOO_LONG` beyond `MAX_SUBSTEPS`). A zero-length sweep yields
/// `count = 0`: one stamp at the start pose.
pub fn plan_substeps(
    start: &Pose,
    end: &Pose,
    max_substep_mm: f64,
    pitch: f64,
    tool_length: f64,
) -> Result<SubstepPlan, WorkpieceError> {
    let s_lin = max_substep_mm.min(pitch / 2.0).max(1e-6);
    let s_ang = s_lin / tool_length.max(1e-3);
    let length = (end.position - start.position).length();
    let angle = libm::acos(start.axis.dot(end.axis).clamp(-1.0, 1.0)) + (end.roll - start.roll).abs();
    let steps = (length / s_lin).max(angle / s_ang);
    let count = if steps <= 1e-12 { 0.0 } else { steps.ceil().max(1.0) };
    if count > MAX_SUBSTEPS as f64 {
        return Err(WorkpieceError::SweepTooLong(count as u64));
    }
    Ok(SubstepPlan { count: count as u32, linear_step: s_lin, angular_step: s_ang, angle })
}

/// Substeps merged into one exact swept segment (spec 04 4.10.3, the "merging collinear substeps" hook): a
/// level translation's segments are collinear, and the swept volume of a solid of revolution along a straight
/// path is the union of the swept volumes of its pieces, so merging changes no ray beyond rounding before the
/// snap. 64 substeps of `pitch / 2` span one level-0 tile, which keeps each segment's box tight on diagonal
/// moves while a tile meets only a few segments instead of hundreds.
pub const SEGMENT_SUBSTEPS: u32 = 64;

/// The items a sweep is applied as, each with its `PartFrame` box. A level translation of a vertical solid of
/// revolution (2.5D milling) gives exact swept segments of up to `SEGMENT_SUBSTEPS` substeps each, with no
/// scallops between stamps; any other sweep gives one stamp per substep pose (a zero-length sweep: one
/// stamp). The engine and the ray oracle both use this, so they agree.
#[must_use]
pub fn sweep_items(
    body: &StampBody,
    start: &Pose,
    end: &Pose,
    plan: &SubstepPlan,
    cutting_only: bool,
) -> Vec<(PreparedBody, Aabb)> {
    let aabb = |pose: &BodyPose| body.world_aabb(pose, cutting_only);
    if plan.count > 0 {
        let mut ends: Vec<u32> = (0..plan.count).step_by(SEGMENT_SUBSTEPS as usize).collect();
        ends.push(plan.count);
        let poses: Vec<BodyPose> = ends.iter().map(|&k| pose_at(start, end, plan, k)).collect();
        let segments: Option<Vec<(PreparedBody, Aabb)>> = poses
            .windows(2)
            .map(|pair| {
                PreparedBody::swept(body, &pair[0], &pair[1], cutting_only)
                    .map(|p| (p, aabb(&pair[0]).union(aabb(&pair[1]))))
            })
            .collect();
        if let Some(items) = segments {
            return items;
        }
    }
    all_poses(start, end, plan)
        .iter()
        .map(|pose| (PreparedBody::new(body, pose, cutting_only), aabb(pose)))
        .collect()
}

/// The pose of stamp `k` in `0..=count`: position by linear interpolation, axis by slerp (normalized lerp
/// below 1e-9 radians), roll linear.
#[must_use]
pub fn pose_at(start: &Pose, end: &Pose, plan: &SubstepPlan, k: u32) -> BodyPose {
    if plan.count == 0 || k == 0 {
        return start.body();
    }
    if k >= plan.count {
        return end.body();
    }
    let t = f64::from(k) / f64::from(plan.count);
    let position = start.position + (end.position - start.position) * t;
    let theta = libm::acos(start.axis.dot(end.axis).clamp(-1.0, 1.0));
    let axis = if theta < 1e-9 {
        start.axis.lerp(end.axis, t).normalize()
    } else {
        let s = libm::sin(theta);
        (start.axis * (libm::sin((1.0 - t) * theta) / s) + end.axis * (libm::sin(t * theta) / s)).normalize()
    };
    BodyPose { tip: position, axis, roll: start.roll + (end.roll - start.roll) * t }
}

/// The default milling spacing `min(pitch / 2, R_min / 4)` (spec 04 4.10.3).
#[must_use]
pub fn default_max_substep(pitch: f64, feature_radius: f64) -> f64 {
    (pitch / 2.0).min(feature_radius / 4.0).max(1e-4)
}

/// Positions of every stamp of a plan.
#[must_use]
pub fn all_poses(start: &Pose, end: &Pose, plan: &SubstepPlan) -> Vec<BodyPose> {
    (0..=plan.count).map(|k| pose_at(start, end, plan, k)).collect()
}
