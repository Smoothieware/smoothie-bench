//! Validation (spec 04 4.7, plan 04 WP-26): per-ray invariants on every stored tile, and cross-set agreement
//! on lattice nodes (the three sets must agree whether a node is material).
use crate::engine::TriDexelWorkpiece;
use crate::lattice::LatticeDims;
use crate::ray_ops::check_ray;
use crate::resolution::geometry::{cell_counts, cell_of_tile};
use crate::tile::{DenseTile, TileState, TileView};
use crate::types::{Axis, CellId, Interval, MaterialId, CELL_RAYS_AT_LEVEL_0};
use serde::{Deserialize, Serialize};

/// How much to check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValidationLevel {
    /// Ray and head invariants on at most sixteen deterministically selected tiles.
    Cheap,
    /// Ray invariants only.
    Rays,
    /// Rays plus cross-set agreement, with a deterministic node sample for large parts.
    Full,
}

/// Validation result.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ValidationReport {
    /// Rays checked.
    pub rays_checked: u64,
    /// Ray invariant failures (first ten, `tile: reason`).
    pub ray_errors: Vec<String>,
    /// Nodes compared across the three sets.
    pub nodes_checked: u64,
    /// Nodes where the sets disagree although no set has a boundary at the node.
    pub disagreements: u64,
    /// Disagreements at nodes lying on a boundary in some set (spec 04 I11 quantization leftovers: a body
    /// tangent to a ray at a node gives that ray a zero-length chord, which cannot be stored; the Z set wins).
    pub quantization_disagreements: u64,
    /// First disagreements (`x,y,z`).
    pub examples: Vec<String>,
}

impl ValidationReport {
    /// Whether nothing failed.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.ray_errors.is_empty() && self.disagreements == 0
    }
}

/// The level-0 ray `(a, b)` of set `axis` over every layer, each layer read at its cell's level; a layer whose
/// cell is too coarse to hold this ray contributes nothing.
fn ray_of(wp: &TriDexelWorkpiece, axis: Axis, a: u32, b: u32, out: &mut Vec<Interval>) {
    out.clear();
    let edge = u32::from(CELL_RAYS_AT_LEVEL_0);
    for w in 0..wp.dims().layers(axis) {
        let (ca, cb) = ((a / edge) as i32, (b / edge) as i32);
        let cell = match axis {
            Axis::Z => CellId { x: ca, y: cb, z: w },
            Axis::X => CellId { x: w, y: ca, z: cb },
            Axis::Y => CellId { x: ca, y: w, z: cb },
        };
        let level = wp.level_of(cell);
        let k = u32::try_from(level).unwrap_or(0);
        let m = (1u32 << k) - 1;
        if a & m != 0 || b & m != 0 {
            continue;
        }
        let (id, index) = wp.dims().tile_of_ray(axis, level, a >> k, b >> k, w);
        if let Some(ray) = wp.tile(&id).and_then(|t| t.ray(index)) {
            out.extend_from_slice(ray);
        }
    }
}

/// Whether the level-0 node `(i, j, k)` exists on the lattice of its cell's level.
fn node_on_cell_lattice(wp: &TriDexelWorkpiece, i: u32, j: u32, k: u32) -> bool {
    let edge = u32::from(CELL_RAYS_AT_LEVEL_0);
    let cell = CellId { x: (i / edge) as i32, y: (j / edge) as i32, z: (k / edge) as i32 };
    let m = (1u32 << u32::try_from(wp.level_of(cell)).unwrap_or(0)) - 1;
    i & m == 0 && j & m == 0 && k & m == 0
}

fn inside(ray: &[Interval], c: f32) -> bool {
    ray.iter().any(|iv| iv.contains(c))
}

fn on_boundary(ray: &[Interval], c: f32, tol: f32) -> bool {
    ray.iter().any(|iv| (iv.lo - c).abs() <= tol || (iv.hi - c).abs() <= tol)
}

/// Validates a workpiece.
#[must_use]
pub fn validate(wp: &TriDexelWorkpiece, level: ValidationLevel) -> ValidationReport {
    let mut report = ValidationReport::default();
    let count = wp.tiles().count();
    let stride = if level == ValidationLevel::Cheap { count.div_ceil(16).max(1) } else { 1 };
    let start = (wp.version() as usize) % stride;
    let check_oracle = level == ValidationLevel::Full && wp.has_oracle_history;
    let oracle_stride = if check_oracle {
        wp.tiles().map(|(_, tile)| usize::from(tile.edge()).pow(2)).sum::<usize>().div_ceil(4096).max(1)
    } else {
        1
    };
    let mut ray_number = 0usize;
    for (id, tile) in wp.tiles().skip(start).step_by(stride) {
        if wp.level_of(cell_of_tile(id)) != id.level && report.ray_errors.len() < 10 {
            report.ray_errors.push(format!("{id}: I13: tile level differs from its cell"));
        }
        if tile.version > wp.version() && report.ray_errors.len() < 10 {
            report.ray_errors.push(format!("{id}: I9: tile version exceeds workpiece version"));
        }
        if matches!(tile.state, TileState::Uniform(None)) && report.ray_errors.len() < 10 {
            report.ray_errors.push(format!("{id}: I8: default empty tile is stored"));
        }
        if let TileState::Dense(dense) = &tile.state {
            if let Err(reason) = check_heads(dense, usize::from(tile.edge()).pow(2), level) {
                if report.ray_errors.len() < 10 {
                    report.ray_errors.push(format!("{id}: {reason}"));
                }
                continue;
            }
        }
        if level == ValidationLevel::Full && report.ray_errors.len() < 10 && tile.collapse_content().is_some()
        {
            report.ray_errors.push(format!("{id}: I8: dense tile can collapse"));
        }
        let layer = wp.dims().layer_bounds(id.w);
        for index in 0..usize::from(tile.edge()).pow(2) {
            let oracle_sample = check_oracle && ray_number.is_multiple_of(oracle_stride);
            ray_number += 1;
            let Some(ray) = tile.ray(index) else { continue };
            report.rays_checked += 1;
            let mut problem = check_ray(ray).err();
            if problem.is_none()
                && ray.iter().any(|iv| wp.config().materials.get(MaterialId(iv.material)).is_none())
            {
                problem = Some("I3: interval uses an unknown material".into());
            }
            if problem.is_none()
                && ray.iter().any(|iv| f64::from(iv.lo) < layer.0 - 1e-4 || f64::from(iv.hi) > layer.1 + 1e-4)
            {
                problem = Some("I14: interval outside its cell layer".into());
            }
            if problem.is_none()
                && level == ValidationLevel::Full
                && ray.iter().any(|iv| iv.lo < tile.hull.min || iv.hi > tile.hull.max)
            {
                problem = Some("I7: tile hull does not enclose the interval".into());
            }
            if problem.is_none() && oracle_sample {
                let edge = u32::from(tile.edge());
                let a = id.u as u32 * edge + index as u32 % edge;
                let b = id.v as u32 * edge + index as u32 / edge;
                match wp.evaluate_ray_at(id.axis, id.level, a, b, id.w, tile.applied_op_index) {
                    Ok(expected) if expected.as_slice() != ray => {
                        problem = Some("I12: stored ray differs from the edit history".into());
                    }
                    Err(error) => problem = Some(format!("I12: oracle unavailable: {error}")),
                    Ok(_) => {}
                }
            }
            if let Some(problem) = problem {
                if report.ray_errors.len() < 10 {
                    report.ray_errors.push(format!("{id} ray {index}: {problem}"));
                }
            }
        }
    }
    if level == ValidationLevel::Full && report.ray_errors.is_empty() {
        cross_sets(wp, &mut report);
        if let Some(problem) = unbalanced_cell(wp) {
            report.ray_errors.push(problem);
        }
    }
    report
}

fn unbalanced_cell(wp: &TriDexelWorkpiece) -> Option<String> {
    let bounds = cell_counts(wp.dims());
    for (cell, level) in wp.cell_levels().exceptions() {
        for offset in [-1, 1] {
            let neighbours = [
                CellId { x: cell.x + offset, ..cell },
                CellId { y: cell.y + offset, ..cell },
                CellId { z: cell.z + offset, ..cell },
            ];
            for neighbour in neighbours {
                let in_bounds = [neighbour.x, neighbour.y, neighbour.z]
                    .into_iter()
                    .zip(bounds)
                    .all(|(i, n)| (i as u32) < n);
                if in_bounds && level.abs_diff(wp.level_of(neighbour)) > 1 {
                    return Some(format!("I13: unbalanced adjacent cells {cell:?} and {neighbour:?}"));
                }
            }
        }
    }
    None
}

fn check_heads(dense: &DenseTile, expected: usize, level: ValidationLevel) -> Result<(), &'static str> {
    if dense.heads.len() != expected {
        return Err("I5: wrong number of ray heads");
    }
    let mut ranges = Vec::with_capacity(expected);
    let mut live = 0;
    let mut reserved = 0;
    for head in &dense.heads {
        let offset = head.offset as usize;
        let end = offset.saturating_add(usize::from(head.cap));
        if !head.present() {
            if head.cap != 0 || head.len != 0 {
                return Err("I5: absent ray has reserved space");
            }
            continue;
        }
        if end > dense.pool.len() || head.len > head.cap {
            return Err("I5: ray head extends beyond its reservation");
        }
        if end > offset {
            ranges.push((offset, end));
        }
        live += usize::from(head.len);
        reserved += usize::from(head.cap);
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair[0].1 > pair[1].0) {
        return Err("I5: ray reservations overlap");
    }
    if level == ValidationLevel::Full
        && (live != dense.live as usize || reserved + dense.dead as usize != dense.pool.len())
    {
        return Err("I6: interval counts do not match their arena");
    }
    Ok(())
}

fn cross_sets(wp: &TriDexelWorkpiece, report: &mut ValidationReport) {
    let dims: &LatticeDims = wp.dims();
    let (nx, ny, nz) =
        (dims.rays_along(Axis::X, 0), dims.rays_along(Axis::Y, 0), dims.rays_along(Axis::Z, 0));
    let total = u64::from(nx) * u64::from(ny) * u64::from(nz);
    if total > 2_000_000 {
        cross_sets_sample(wp, report, [nx, ny], total);
        return;
    }
    let p = dims.pitch;
    // Two snap quanta (spec 04 4.8: endpoints are snapped to pitch / 4096).
    let tol = (p / 2048.0) as f32;
    let mut z_ray = Vec::new();
    let mut x_ray = Vec::new();
    let mut y_ray = Vec::new();
    // Z rays are indexed (x, y), X rays (y, z), Y rays (x, z).
    let x_rays: Vec<Vec<Interval>> = (0..nz)
        .flat_map(|k| (0..ny).map(move |j| (j, k)))
        .map(|(j, k)| {
            ray_of(wp, Axis::X, j, k, &mut x_ray);
            x_ray.clone()
        })
        .collect();
    for i in 0..nx {
        for k in 0..nz {
            ray_of(wp, Axis::Y, i, k, &mut y_ray);
            for j in 0..ny {
                if !node_on_cell_lattice(wp, i, j, k) {
                    continue;
                }
                ray_of(wp, Axis::Z, i, j, &mut z_ray);
                let (x, y, z) =
                    ((f64::from(i) * p) as f32, (f64::from(j) * p) as f32, (f64::from(k) * p) as f32);
                let in_z = inside(&z_ray, z);
                let in_x = inside(&x_rays[(k * ny + j) as usize], x);
                let in_y = inside(&y_ray, y);
                report.nodes_checked += 1;
                if in_z != in_x || in_z != in_y {
                    let x_ray = &x_rays[(k * ny + j) as usize];
                    if on_boundary(&z_ray, z, tol)
                        || on_boundary(x_ray, x, tol)
                        || on_boundary(&y_ray, y, tol)
                    {
                        report.quantization_disagreements += 1;
                        continue;
                    }
                    report.disagreements += 1;
                    if report.examples.len() < 10 {
                        report.examples.push(format!("{i},{j},{k}: z={in_z} x={in_x} y={in_y}"));
                    }
                }
            }
        }
    }
}

fn cross_sets_sample(
    wp: &TriDexelWorkpiece,
    report: &mut ValidationReport,
    [width, depth]: [u32; 2],
    total: u64,
) {
    let pitch = wp.dims().pitch;
    let tol = (pitch / 2048.0) as f32;
    let stride = total.div_ceil(2_000_000) as usize | 1;
    let mut rays = [Vec::new(), Vec::new(), Vec::new()];
    let plane = u64::from(width) * u64::from(depth);
    for index in (0..total).step_by(stride) {
        let i = (index % u64::from(width)) as u32;
        let j = ((index % plane) / u64::from(width)) as u32;
        let k = (index / plane) as u32;
        if !node_on_cell_lattice(wp, i, j, k) {
            continue;
        }
        ray_of(wp, Axis::X, j, k, &mut rays[0]);
        ray_of(wp, Axis::Y, i, k, &mut rays[1]);
        ray_of(wp, Axis::Z, i, j, &mut rays[2]);
        let coords = [i, j, k].map(|index| (f64::from(index) * pitch) as f32);
        let [in_x, in_y, in_z] = std::array::from_fn(|axis| inside(&rays[axis], coords[axis]));
        report.nodes_checked += 1;
        if in_z != in_x || in_z != in_y {
            if rays.iter().zip(coords).any(|(ray, c)| on_boundary(ray, c, tol)) {
                report.quantization_disagreements += 1;
            } else {
                report.disagreements += 1;
                if report.examples.len() < 10 {
                    report.examples.push(format!("{i},{j},{k}: z={in_z} x={in_x} y={in_y}"));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Interval;

    #[test]
    fn invalid_head_data_is_reported_before_reading_the_pool() {
        let content = [Interval::new(0.0, 1.0, 1, 0, 0)];
        let original = DenseTile::filled_for_edit(4, &content);
        assert!(check_heads(&original, 16, ValidationLevel::Full).is_ok());
        let mut dense = original.clone();
        dense.heads[1].offset = dense.heads[0].offset;
        assert_eq!(check_heads(&dense, 16, ValidationLevel::Cheap), Err("I5: ray reservations overlap"));
        let mut dense = original.clone();
        dense.heads[0].len = dense.heads[0].cap + 1;
        assert_eq!(
            check_heads(&dense, 16, ValidationLevel::Cheap),
            Err("I5: ray head extends beyond its reservation")
        );
        let mut dense = original;
        dense.live -= 1;
        assert_eq!(
            check_heads(&dense, 16, ValidationLevel::Full),
            Err("I6: interval counts do not match their arena")
        );
    }
}
