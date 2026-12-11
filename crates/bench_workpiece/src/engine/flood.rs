//! Six-neighbour flood fill in the level-0 occupancy lattice. One queue entry represents a whole vertical
//! run of occupied nodes. This is equivalent to visiting nodes one by one and uses less memory on solid stock.
use super::TriDexelWorkpiece;
use crate::error::WorkpieceError;
use crate::types::{Aabb, Axis, Interval};
use glam::DVec3;
use std::collections::{btree_map::Entry, BTreeMap, VecDeque};

struct OccupiedRun {
    start: u32,
    end: u32,
    lo: f32,
    hi: f32,
    visited: bool,
}

impl TriDexelWorkpiece {
    pub(super) fn flood_boxes(&self, seed: DVec3) -> Result<Vec<Aabb>, WorkpieceError> {
        if !seed.is_finite() {
            return Ok(Vec::new());
        }
        let dims = self.dims();
        let node = ((seed - dims.origin) / dims.pitch).round();
        let [x, y, z] = node.to_array().map(|v| v as u32);
        if node.min_element() < 0.0 || !dims.ray_present(Axis::Z, 0, x, y) {
            return Ok(Vec::new());
        }
        let seed_column = [x, y];
        let seed_runs = runs(&self.z_ray_exact(x, y)?, dims.pitch);
        let Some(first) = seed_runs.iter().position(|run| (run.start..run.end).contains(&z)) else {
            return Ok(Vec::new());
        };
        let mut columns = BTreeMap::from([(seed_column, seed_runs)]);
        let mut queue = VecDeque::new();
        let mut visited = 0;
        let limit = self.config().max_flood_nodes;
        visit(&mut columns.get_mut(&seed_column).expect("seed inserted")[first], &mut visited, limit)?;
        queue.push_back((seed_column, first));

        let (width, height) = dims.ray_counts(Axis::Z, 0);
        while let Some((column, index)) = queue.pop_front() {
            let run = &columns[&column][index];
            let (start, end) = (run.start, run.end);
            let [x, y] = column;
            let neighbours = [
                x.checked_sub(1).map(|nx| [nx, y]),
                (x + 1 < width).then_some([x + 1, y]),
                y.checked_sub(1).map(|ny| [x, ny]),
                (y + 1 < height).then_some([x, y + 1]),
            ];
            for neighbour in neighbours.into_iter().flatten() {
                let adjacent = match columns.entry(neighbour) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => {
                        let [x, y] = neighbour;
                        entry.insert(runs(&self.z_ray_exact(x, y)?, dims.pitch))
                    }
                };
                let first = adjacent.partition_point(|run| run.end <= start);
                for (offset, run) in adjacent[first..].iter_mut().enumerate() {
                    if run.start >= end {
                        break;
                    }
                    if !run.visited {
                        visit(run, &mut visited, limit)?;
                        queue.push_back((neighbour, first + offset));
                    }
                }
            }
        }

        let half = dims.pitch * 0.5;
        let mut boxes = Vec::new();
        for ([x, y], runs) in columns {
            let (x, y) = dims.ray_position(Axis::Z, 0, x, y);
            for run in runs.into_iter().filter(|run| run.visited) {
                boxes.push(Aabb {
                    min: DVec3::new(x - half, y - half, dims.origin.z + f64::from(run.lo)),
                    max: DVec3::new(x + half, y + half, dims.origin.z + f64::from(run.hi)),
                });
            }
        }
        Ok(boxes)
    }
}

// Consecutive occupied Z nodes are connected even across a gap too small for the lattice to sample.
// Retain the actual interval endpoints so removal also clears the material between an end node and
// the surface represented by that node.
fn runs(ray: &[Interval], pitch: f64) -> Vec<OccupiedRun> {
    let first_node = |height: f32| {
        let index = (f64::from(height) / pitch).floor() as u32;
        index + u32::from(((f64::from(index) * pitch) as f32) < height)
    };
    let mut runs: Vec<OccupiedRun> = Vec::new();
    for iv in ray {
        let (start, end) = (first_node(iv.lo), first_node(iv.hi));
        if start >= end {
            continue;
        }
        if let Some(last) = runs.last_mut().filter(|last| start <= last.end) {
            last.end = last.end.max(end);
            last.hi = last.hi.max(iv.hi);
        } else {
            runs.push(OccupiedRun { start, end, lo: iv.lo, hi: iv.hi, visited: false });
        }
    }
    runs
}

fn visit(run: &mut OccupiedRun, visited: &mut u64, limit: u64) -> Result<(), WorkpieceError> {
    *visited += u64::from(run.end - run.start);
    if *visited > limit {
        return Err(WorkpieceError::FloodLimit(limit));
    }
    run.visited = true;
    Ok(())
}
