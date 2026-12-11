//! Nozzle collision and dragging (spec 05 5.5.6, plan 05 PR-11), on the workpiece as it stood before the
//! segment's edits.
//!
//! - Travel (no feed, moving): the nozzle body, a 90 degree cone from a tip face twice the bore wide up to 6 mm, swept along
//!   the path, touching material raises `FDM_TRAVEL_THROUGH_PART`. The body starts `TIP_CLEARANCE_MM` above the
//!   tip so that a nozzle resting on the layer it just printed does not count.
//! - Printing: the surface under the nozzle more than a bead height above the tip raises `FDM_NOZZLE_DRAGGING`
//!   (the bead is still deposited; the default drag policy only warns).
use super::ExtrusionProcess;
use crate::process::{ProcessOutput, WorkpieceQuery};
use crate::warnings::{FDM_NOZZLE_DRAGGING, FDM_TRAVEL_THROUGH_PART};
use bench_workpiece::ops::{StampSweep, SweepPath};
use bench_workpiece::stamp::StampBody;
use bench_workpiece::sweep::{default_max_substep, Pose};
use bench_workpiece::tool_profile::ToolProfile;
use glam::DVec3;

/// Gap kept between the nozzle tip and the body used for the travel check, mm.
pub const TIP_CLEARANCE_MM: f64 = 0.01;
/// Height of the nozzle cone body, mm.
pub const NOZZLE_BODY_MM: f64 = 5.0;

/// The nozzle body: a 90 degree cone from a tip face of twice the bore up to 6 mm, [`NOZZLE_BODY_MM`] tall.
fn nozzle_body(nozzle_mm: f64, pitch: f64) -> (StampBody, f64) {
    let profile = ToolProfile::cone(90.0, 6.0, 2.0 * nozzle_mm, NOZZLE_BODY_MM);
    let substep = default_max_substep(pitch, profile.feature_radius_mm);
    (StampBody::revolved(profile), substep)
}

/// `FDM_TRAVEL_THROUGH_PART` for a travel move from `start` to `end` (nozzle tips).
pub(super) fn travel_check(
    p: &mut ExtrusionProcess,
    start: DVec3,
    end: DVec3,
    wp: &dyn WorkpieceQuery,
    out: &mut ProcessOutput,
) {
    let (body, substep) = nozzle_body(p.params.nozzle_mm, wp.pitch_mm());
    let lift = DVec3::new(0.0, 0.0, TIP_CLEARANCE_MM);
    let sweep = StampSweep {
        body,
        path: SweepPath {
            start: Pose::new(start + lift, DVec3::Z),
            end: Pose::new(end + lift, DVec3::Z),
            max_substep_mm: substep,
        },
        tag: p.params.tag,
    };
    let hit = wp.sweep_overlaps(&sweep, false);
    p.latch(
        FDM_TRAVEL_THROUGH_PART,
        hit,
        || {
            format!(
                "travel from ({:.2}, {:.2}, {:.2}) to ({:.2}, {:.2}, {:.2}) through the part",
                start.x, start.y, start.z, end.x, end.y, end.z
            )
        },
        out,
    );
}

/// `FDM_NOZZLE_DRAGGING` when the surface under either end of a printing move is more than `height` above the tip.
pub(super) fn dragging_check(
    p: &mut ExtrusionProcess,
    start: DVec3,
    end: DVec3,
    height: f64,
    wp: &dyn WorkpieceQuery,
    out: &mut ProcessOutput,
) {
    let depth = [start, end]
        .iter()
        .filter_map(|at| wp.surface_below(at.x, at.y, at.z + 10.0 * height.max(0.1)).map(|top| top - at.z))
        .fold(f64::NEG_INFINITY, f64::max);
    p.latch(
        FDM_NOZZLE_DRAGGING,
        depth > height,
        || format!("nozzle {depth:.2} mm below the printed surface (bead height {height:.2} mm)"),
        out,
    );
}
