//! Collisions of the parts of a tool that do not cut (spec 05 5.4.3, plan 05 PR-07): the shank above the flutes
//! and the holder against the workpiece, and any part of the tool against fixtures or the table.
//!
//! Assumed: a table, vacuum bed or pallet is the plane the stock rests on, so a tool tip below the lattice bottom
//! over the stock's footprint hits it; a vise, fixture or chuck is the box around its footprint centred on its
//! link's origin; the shank and holder are checked against the workpiece as it is before the segment's own cut,
//! so a plunge past the flutes counts as a shank hit even where the shank has the flutes' diameter; the holder is a cylinder above the stick-out; the tool is upright for the fixture box test.
use crate::process::WorkpieceQuery;
use crate::tools::ToolDefinition;
use bench_workpiece::ops::{StampSweep, SweepPath};
use bench_workpiece::stamp::StampBody;
use bench_workpiece::sweep::{default_max_substep, Pose};
use bench_workpiece::tool_profile::ToolProfile;
use bench_workpiece::types::TagId;
use glam::DVec3;

/// Radial and axial clearance that keeps a wall the flutes have just cut from counting as touched, mm.
const CLEARANCE_MM: f64 = 0.01;

/// A fixed solid the tool must not touch, as a box in the part frame.
#[derive(Debug, Clone, PartialEq)]
pub struct FixtureBox {
    /// Workholding id.
    pub id: String,
    /// Lower corner, mm.
    pub min: DVec3,
    /// Upper corner, mm.
    pub max: DVec3,
}

/// Whether a cylinder of `diameter` from `from_mm` to `from_mm + length` along the tool axis, swept from `start`
/// to `end`, touches material.
fn cylinder_hits(
    workpiece: &dyn WorkpieceQuery,
    (start, end): (Pose, Pose),
    from_mm: f64,
    diameter: f64,
    length: f64,
) -> bool {
    let diameter = diameter - 2.0 * CLEARANCE_MM;
    if diameter <= 0.0 || length <= CLEARANCE_MM {
        return false;
    }
    let shift = |p: Pose| Pose::new(p.position + p.axis * (from_mm + CLEARANCE_MM), p.axis);
    let (start, end) = (shift(start), shift(end));
    let Some((_, top)) = workpiece.bounds() else { return false };
    // Cheap rejection: an upright body whose lowest point stays above the lattice cannot touch anything.
    let upright = start.axis.z > 0.999 && end.axis.z > 0.999;
    if upright && start.position.z.min(end.position.z) >= top.z {
        return false;
    }
    let profile = ToolProfile::flat(diameter, length, diameter, length);
    let substep = default_max_substep(workpiece.pitch_mm(), profile.feature_radius_mm);
    let sweep = StampSweep {
        body: StampBody::revolved(profile),
        path: SweepPath { start, end, max_substep_mm: substep },
        tag: TagId(0),
    };
    workpiece.sweep_overlaps(&sweep, false)
}

/// Whether the shank above the flutes touches material.
pub fn shank_hits(workpiece: &dyn WorkpieceQuery, tool: &ToolDefinition, poses: (Pose, Pose)) -> bool {
    let flute = tool.flute_length_mm;
    if flute <= 0.0 {
        return false;
    }
    let diameter = tool.shank_diameter_mm.unwrap_or(tool.diameter_mm);
    cylinder_hits(workpiece, poses, flute, diameter, tool.length_mm - flute)
}

/// Whether the holder above the stick-out touches material (tools without a holder size are not checked).
pub fn holder_hits(workpiece: &dyn WorkpieceQuery, tool: &ToolDefinition, poses: (Pose, Pose)) -> bool {
    let (Some(diameter), Some(length)) = (tool.holder_diameter_mm, tool.holder_length_mm) else {
        return false;
    };
    cylinder_hits(workpiece, poses, tool.length_mm, diameter, length)
}

/// What a tool hit among the table and the fixtures.
#[derive(Debug, Clone, PartialEq)]
pub struct FixtureHit {
    /// `the table` or the workholding id.
    pub body: String,
    /// `tool` (flutes and shank) or `holder`.
    pub tool_part: &'static str,
    /// A point that lies in both bodies, in the stock frame; `None` for a tilted tool, which the upright box test
    /// cannot place.
    pub contact: Option<DVec3>,
}

/// What the tool hits among the table and the fixtures at `start` or `end`, if anything.
pub fn fixture_hit(
    workpiece: &dyn WorkpieceQuery,
    tool: &ToolDefinition,
    (start, end): (Pose, Pose),
    fixtures: &[FixtureBox],
    table: bool,
) -> Option<FixtureHit> {
    let radius = 0.5 * tool.diameter_mm;
    for pose in [start, end] {
        let tip = pose.position;
        let upright = pose.axis.z > 0.999;
        if let (true, Some((lo, hi))) = (table, workpiece.bounds()) {
            let over = tip.x > lo.x - radius
                && tip.x < hi.x + radius
                && tip.y > lo.y - radius
                && tip.y < hi.y + radius;
            if over && tip.z < lo.z - CLEARANCE_MM {
                // The tool's axis passes through the table's surface here.
                let contact = upright.then(|| DVec3::new(tip.x, tip.y, lo.z));
                return Some(FixtureHit { body: "the table".into(), tool_part: "tool", contact });
            }
        }
        let holder_radius = 0.5 * tool.holder_diameter_mm.unwrap_or(0.0);
        let top = tool.length_mm + tool.holder_length_mm.unwrap_or(0.0);
        for body in fixtures {
            // The lowest point of the cylinder's overlap with the box, on the side of the box nearest to its axis.
            let touches = |r: f64, z0: f64, z1: f64| {
                let x = tip.x.clamp(body.min.x, body.max.x);
                let y = tip.y.clamp(body.min.y, body.max.y);
                let (dx, dy) = (tip.x - x, tip.y - y);
                let hit = dx * dx + dy * dy < r * r && tip.z + z0 < body.max.z && tip.z + z1 > body.min.z;
                hit.then(|| DVec3::new(x, y, (tip.z + z0).max(body.min.z)))
            };
            let hit = touches(radius, 0.0, tool.length_mm)
                .map(|point| ("tool", point))
                .or_else(|| touches(holder_radius, tool.length_mm, top).map(|point| ("holder", point)));
            if let Some((tool_part, point)) = hit {
                return Some(FixtureHit { body: body.id.clone(), tool_part, contact: upright.then_some(point) });
            }
        }
    }
    None
}
