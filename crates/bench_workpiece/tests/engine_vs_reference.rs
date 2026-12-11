//! Seeded differential comparison with independent point classification, plan 04 WP-27.
#![cfg(feature = "reference")]
mod common;

use bench_workpiece::ops::{AddParams, EditOp, StampSweep, SweepPath};
use bench_workpiece::ray_ops::AddPolicy;
use bench_workpiece::reference::ReferenceWorkpiece;
use bench_workpiece::stamp::StampBody;
use bench_workpiece::sweep::{plan_substeps, pose_at, Pose};
use bench_workpiece::tool_profile::ToolProfile;
use bench_workpiece::types::{MaterialId, TagId};
use glam::DVec3;

fn number(state: &mut u32) -> u32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state
}

fn scenario(seed: u32) {
    let extent = DVec3::new(20.0, 20.0, 10.0);
    let pitch = 0.2;
    let mut engine = common::block("oracle", extent, pitch);
    let mut model = ReferenceWorkpiece::block(extent, pitch, 1);
    let mut state = seed;
    let count = number(&mut state) % 50 + 1;
    let mut operations = Vec::new();
    for _ in 0..count {
        let unit = |state: &mut u32| f64::from(number(state)) / f64::from(u32::MAX);
        let random = |state: &mut u32| DVec3::new(unit(state), unit(state), unit(state));
        let tip = random(&mut state) * extent;
        let end = tip + (random(&mut state) - DVec3::splat(0.5)) * 2.0;
        let axis = (random(&mut state) - DVec3::splat(0.5)) * 0.5 + DVec3::Z;
        let start = Pose::new(tip, axis);
        let end = Pose::new(end, axis);
        let profile = match number(&mut state) % 5 {
            0 => ToolProfile::flat(1.8, 1.2, 1.8, 1.6),
            1 => ToolProfile::ball(1.8, 1.2, 1.8, 1.6, 0.01),
            2 => ToolProfile::bull_nose(1.8, 0.2, 1.2, 1.8, 1.6, 0.01),
            3 => ToolProfile::cone(90.0, 1.8, 0.0, 1.6),
            _ => ToolProfile::drill(1.8, 118.0, 1.2, 1.6),
        };
        let body = StampBody::revolved(profile);
        let max_substep_mm = 0.1;
        let plan = plan_substeps(&start, &end, max_substep_mm, pitch, body.bounding_radius()).unwrap();
        let material = if number(&mut state).is_multiple_of(5) { 2 } else { 0 };
        for step in 0..=plan.count {
            let pose = pose_at(&start, &end, &plan, step);
            model.stamp(&body, Pose::new(pose.tip, pose.axis), material);
        }
        let sweep = StampSweep { body, path: SweepPath { start, end, max_substep_mm }, tag: TagId(0) };
        let op = if material == 0 {
            EditOp::Subtract { sweep }
        } else {
            EditOp::Add {
                sweep,
                params: AddParams { material: MaterialId(material), policy: AddPolicy::Overwrite, flags: 0 },
            }
        };
        common::apply(&mut engine, &op);
        operations.push(op);
    }
    let [nx, ny, nz] = model.counts();
    for y in 0..ny {
        for x in 0..nx {
            let ray = engine.z_ray(x as u32, y as u32);
            let mut ray = ray.iter().peekable();
            for z in 0..nz {
                let height = (z as f64 * pitch) as f32;
                while ray.peek().is_some_and(|iv| iv.hi <= height) {
                    ray.next();
                }
                let stored = ray.peek().filter(|iv| iv.contains(height)).map_or(0, |iv| iv.material);
                let (expected, near_boundary) = model.sample([x, y, z]);
                assert!(
                    stored == expected || near_boundary,
                    "seed={seed} node=({x}, {y}, {z}) stored={stored} expected={expected}, operations={operations:?}",
                );
            }
        }
    }
}

#[test]
fn seeded_sweeps_agree_with_the_independent_voxel_model() {
    for seed in 1_u32..=200 {
        scenario(seed.wrapping_mul(0x9e37_79b9));
    }
}
