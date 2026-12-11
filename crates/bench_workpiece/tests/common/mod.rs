//! Shared helpers of the workpiece tests: a block of stock, a flat end mill and sweep builders.
#![allow(dead_code, missing_docs)]
use bench_types::SimTime;
use bench_workpiece::journal::ChangeSource;
use bench_workpiece::ops::{EditOp, InitialShape, StampSweep, SweepPath, WorkpieceConfig};
use bench_workpiece::stamp::StampBody;
use bench_workpiece::sweep::Pose;
use bench_workpiece::tool_profile::ToolProfile;
use bench_workpiece::types::{MaterialId, TagId};
use bench_workpiece::TriDexelWorkpiece;
use glam::DVec3;

pub const UP: DVec3 = DVec3::Z;

pub fn block(id: &str, size: DVec3, pitch: f64) -> TriDexelWorkpiece {
    let cfg =
        WorkpieceConfig::new(id, DVec3::ZERO, size, pitch, InitialShape::Block { material: MaterialId(1) });
    TriDexelWorkpiece::create(cfg, 1).expect("workpiece")
}

pub fn flat(diameter: f64) -> StampBody {
    StampBody::revolved(ToolProfile::flat(diameter, 20.0, diameter, 50.0))
}

/// A cut from `a` to `b` (tool tips) with `body`.
pub fn cut(body: &StampBody, a: DVec3, b: DVec3, pitch: f64) -> EditOp {
    EditOp::Subtract {
        sweep: StampSweep {
            body: body.clone(),
            path: SweepPath { start: Pose::new(a, UP), end: Pose::new(b, UP), max_substep_mm: pitch / 2.0 },
            tag: TagId(0),
        },
    }
}

pub fn apply(wp: &mut TriDexelWorkpiece, op: &EditOp) -> bench_workpiece::ops::EditReport {
    wp.apply(op, SimTime(0), &ChangeSource::Process("mill".into())).expect("edit")
}

/// Face the top 1 mm of a 40 x 40 x 20 block with a 10 mm flat end mill (passes 8 mm apart, past every edge),
/// then cut a 20 mm slot 3 mm deep with a 6 mm end mill. Returns the ops and the analytic removed volume.
pub fn face_and_pocket(pitch: f64) -> (Vec<EditOp>, f64) {
    let face = flat(10.0);
    let mut ops = Vec::new();
    let mut y = -2.0;
    while y <= 42.0 {
        ops.push(cut(&face, DVec3::new(-6.0, y, 19.0), DVec3::new(46.0, y, 19.0), pitch));
        y += 8.0;
    }
    let slot = flat(6.0);
    ops.push(cut(&slot, DVec3::new(10.0, 20.0, 25.0), DVec3::new(10.0, 20.0, 16.0), pitch));
    ops.push(cut(&slot, DVec3::new(10.0, 20.0, 16.0), DVec3::new(30.0, 20.0, 16.0), pitch));
    let slot_area = 20.0 * 6.0 + std::f64::consts::PI * 9.0;
    (ops, 40.0 * 40.0 * 1.0 + slot_area * 3.0)
}
