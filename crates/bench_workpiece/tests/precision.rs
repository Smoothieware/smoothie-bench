//! Plan 12 AR-34: sparse balanced coverage and exact worker results.
mod common;

use bench_types::SimTime;
use bench_workpiece::lattice::LatticeDims;
use bench_workpiece::ops::EditOp;
use bench_workpiece::resolution::geometry::{cell_of_tile, CellLevels};
use bench_workpiece::resolution::precision::{PrecisionPlan, PrecisionRequest};
use bench_workpiece::tile::TileView;
use bench_workpiece::types::{tile_edge, Aabb, Axis, CellId, MaterialId, TagId, TileId};
use bench_workpiece::WorkpieceError;
use common::{apply, block, face_and_pocket};
use glam::DVec3;
use std::collections::BTreeSet;

fn request(anchor: DVec3, extent: DVec3, ray_limit: usize) -> PrecisionRequest {
    PrecisionRequest {
        anchor,
        bounds: Aabb { min: anchor - extent, max: anchor + extent },
        level: -4,
        ray_limit,
    }
}

fn nominal_box(id: TileId) -> ([i32; 3], [i32; 3]) {
    // Coordinates in units of one level -4 engine tile.
    let scale = 1 << (id.level.min(3) + 4);
    ([id.u * scale, id.v * scale, id.w], [(id.u + 1) * scale, (id.v + 1) * scale, id.w + 1])
}

fn assert_balanced(leaves: &[TileId]) {
    for (i, &left) in leaves.iter().enumerate() {
        let (lo, hi) = nominal_box(left);
        for &right in &leaves[i + 1..] {
            if left.axis != right.axis {
                continue;
            }
            let (other_lo, other_hi) = nominal_box(right);
            let overlaps = [0, 1, 2].map(|d| lo[d] < other_hi[d] && other_lo[d] < hi[d]);
            assert!(!overlaps.into_iter().all(|overlaps| overlaps), "overlapping leaves {left}, {right}");
            for d in 0..3 {
                let shared_face = hi[d] == other_lo[d] || other_hi[d] == lo[d];
                let spans_face = overlaps[(d + 1) % 3] && overlaps[(d + 2) % 3];
                if shared_face && spans_face {
                    assert!(left.level.abs_diff(right.level) <= 1, "unbalanced leaves {left}, {right}");
                }
            }
        }
    }
}

#[test]
fn sparse_window_balances_faces_across_base_cell_and_layer_boundaries() {
    let dims = LatticeDims::new(DVec3::ZERO, DVec3::splat(35.0), 0.1).unwrap();
    let mut levels = CellLevels::uniform(4);
    levels.set(CellId { x: 0, y: 0, z: 0 }, 3);
    let request = request(DVec3::splat(25.6), DVec3::splat(0.08), 1_000_000);
    let plan = PrecisionPlan::build(&dims, &levels, request);
    let leaves: Vec<_> = plan.leaves().collect();
    let replaced: BTreeSet<_> = plan.replaced().collect();
    assert!(leaves.iter().any(|id| id.level == -4));
    assert!(leaves.iter().all(|id| dims.contains_tile(id)));
    let estimated_capacity: usize = leaves.iter().map(|id| usize::from(tile_edge(id.level)).pow(2)).sum();
    assert_eq!(plan.rays(), estimated_capacity);
    assert!(plan.rays() <= request.ray_limit);
    let mut effective = leaves;
    for axis in Axis::ALL {
        for level in [3, 4] {
            effective.extend(
                dims.all_tiles(axis, level)
                    .into_iter()
                    .filter(|id| levels.level(cell_of_tile(id)) == level && !replaced.contains(id)),
            );
        }
    }
    assert_balanced(&effective);
    for axis in Axis::ALL {
        for w in 0..2 {
            assert!(effective.contains(&TileId { axis, level: -4, u: 128, v: 128, w }));
        }
    }
    assert!(!effective.contains(&TileId { axis: Axis::Z, level: 4, u: 1, v: 1, w: 1 }));
}

#[test]
fn oversized_requests_shrink_around_the_anchor_and_never_lower_the_target_precision() {
    let dims = LatticeDims::new(DVec3::ZERO, DVec3::splat(100.0), 0.1).unwrap();
    let levels = CellLevels::uniform(4);
    let position = DVec3::splat(5.1);
    let point = PrecisionPlan::build(&dims, &levels, request(position, DVec3::ZERO, 1_000_000));
    assert!(point.rays() > 0);
    assert!(
        PrecisionPlan::build(&dims, &levels, request(position, DVec3::ZERO, point.rays() - 1)).rays() == 0
    );
    let large = request(position, DVec3::splat(45.0), point.rays() * 2);
    let reduced = PrecisionPlan::build(&dims, &levels, large);
    assert!((point.rays()..=large.ray_limit).contains(&reduced.rays()));
    for axis in Axis::ALL {
        assert!(reduced.leaves().any(|id| id == TileId { axis, level: -4, u: 25, v: 25, w: 0 }));
    }
    assert_eq!(reduced, PrecisionPlan::build(&dims, &levels, large));
}

#[test]
fn simultaneous_anchors_share_one_balanced_capacity_and_deduplicate_overlap() {
    let dims = LatticeDims::new(DVec3::ZERO, DVec3::splat(75.0), 0.1).unwrap();
    let levels = CellLevels::uniform(4);
    let limit = 8_000_000;
    let left = request(DVec3::splat(4.0), DVec3::splat(10.0), limit);
    let right = request(DVec3::splat(54.0), DVec3::splat(5.0), limit);
    let overlap = request(left.anchor, DVec3::ZERO, limit);
    let right_point = request(right.anchor, DVec3::ZERO, limit);
    let minimum = PrecisionPlan::build_many(&dims, &levels, &[overlap, right_point], limit);
    assert_eq!(minimum.regions().len(), 2);
    let budget = minimum.rays() + 16 * usize::from(tile_edge(-4)).pow(2);
    let plan = PrecisionPlan::build_many(&dims, &levels, &[left, right, overlap], budget);
    assert_eq!(plan.regions().iter().map(|region| region.request).collect::<Vec<_>>(), [0, 1, 2]);
    assert!(plan.rays() <= budget);
    assert!(plan.regions()[0].bounds.max.cmplt(left.bounds.max).any());
    for (region, input) in plan.regions().iter().zip([left, right, overlap]) {
        assert!(region.bounds.min.cmple(input.anchor).all() && region.bounds.max.cmpge(input.anchor).all());
    }
    let duplicate = PrecisionPlan::build_many(&dims, &levels, &[overlap, overlap], budget);
    assert_eq!(duplicate.rays(), PrecisionPlan::build(&dims, &levels, overlap).rays());
    assert_balanced(&plan.leaves().collect::<Vec<_>>());
}

#[test]
fn precision_worker_matches_edited_stock_and_keeps_shared_rays_bitwise() {
    let mut stock = block("precision", DVec3::new(40.0, 40.0, 20.0), 0.1);
    for op in &face_and_pocket(0.1).0 {
        apply(&mut stock, op);
    }
    apply(
        &mut stock,
        &EditOp::AddBox {
            min: DVec3::new(9.95, 10.02, 19.2),
            max: DVec3::new(10.21, 10.08, 19.9),
            material: MaterialId(1),
            tag: TagId(0),
        },
    );
    let request = request(DVec3::new(10.0, 10.0, 15.0), DVec3::splat(0.1), 1_000_000);
    let hash = stock.checksum();
    let job = stock.prepare_precision_window(request).unwrap().unwrap();
    let result = job.run(100_000_000).unwrap();
    assert!(result.is_current(&stock));
    assert!(result.tiles().keys().any(|id| id.level == -4));
    assert_eq!(stock.checksum(), hash);
    let through_op = stock.op_log().len() as u64 - 1;
    let mut fine_shared_rays = 0;
    for id in result.plan().leaves() {
        let edge = usize::from(tile_edge(id.level));
        for index in 0..edge * edge {
            let (a, b) = LatticeDims::ray_of_tile(&id, index);
            if !stock.dims().ray_present(id.axis, id.level, a, b) {
                continue;
            }
            let actual = result.tiles().get(&id).and_then(|tile| tile.ray(index)).unwrap_or_default();
            let expected = stock.evaluate_ray_at(id.axis, id.level, a, b, id.w, through_op).unwrap();
            assert_eq!(actual.len(), expected.len());
            assert!(actual.iter().zip(&expected).all(|(left, right)| left.bits_eq(right)));
            if id.level != -4 || a % 16 != 0 || b % 16 != 0 {
                continue;
            }
            let (base, index) = stock.dims().tile_of_ray(id.axis, 0, a / 16, b / 16, id.w);
            let source = stock.tile(&base).and_then(|tile| tile.ray(index)).unwrap_or_default();
            assert_eq!(actual.len(), source.len());
            assert!(actual.iter().zip(source).all(|(left, right)| left.bits_eq(right)));
            fine_shared_rays += 1;
        }
    }
    assert!(fine_shared_rays > 0);
    let edit = EditOp::SubtractBox { min: DVec3::ZERO, max: DVec3::splat(11.0) };
    apply(&mut stock, &edit);
    assert!(!result.is_current(&stock));
    assert!(matches!(
        stock.prepare_precision_window(request).unwrap().unwrap().run(0),
        Err(WorkpieceError::MemoryLimit(_))
    ));
    let result = stock.prepare_precision_window(request).unwrap().unwrap().run(100_000_000).unwrap();
    stock.force_uniform_level(1, SimTime(1)).unwrap();
    assert!(!result.is_current(&stock));
}
