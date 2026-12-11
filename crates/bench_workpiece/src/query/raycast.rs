//! First hit through the sampled columns of the dominant ray set.
use crate::engine::{ray_cell, TriDexelWorkpiece};
use crate::error::WorkpieceError;
use crate::tile::TileView;
use crate::types::{Axis, Interval};
use glam::DVec3;

/// First material hit in the workpiece frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    /// Distance from the origin along the normalized ray, in millimetres.
    pub distance: f64,
    /// Hit point in the part frame.
    pub point: DVec3,
    /// Estimated outward unit normal.
    pub normal: DVec3,
    /// Material ID.
    pub material: u8,
    /// Surface tag.
    pub tag: u8,
    /// Whether the ray starts inside the sampled solid.
    pub inside: bool,
    /// Whether the hit used an axis-aligned level-0 interval.
    pub exact: bool,
}

impl TriDexelWorkpiece {
    /// Cast through the stored tiles. Coarse cells stand in for their contained level-0 columns.
    #[must_use]
    pub fn ray_cast(&self, origin: DVec3, direction: DVec3, max_distance: f64) -> Option<RayHit> {
        self.cast_ray(origin, direction, max_distance, false, |_| true).ok().flatten()
    }

    /// Cast through level-0 columns, reconstructing any coarse cells through the oracle.
    ///
    /// # Errors
    /// Exact reconstruction may fail when required history is unavailable.
    pub fn ray_cast_exact(
        &self,
        origin: DVec3,
        direction: DVec3,
        max_distance: f64,
    ) -> Result<Option<RayHit>, WorkpieceError> {
        self.ray_cast_exact_filtered(origin, direction, max_distance, |_| true)
    }

    /// Cast through reconstructed columns, ignoring materials the sensor cannot detect.
    pub fn ray_cast_exact_filtered(
        &self,
        origin: DVec3,
        direction: DVec3,
        max_distance: f64,
        accepts: impl Fn(u8) -> bool,
    ) -> Result<Option<RayHit>, WorkpieceError> {
        self.cast_ray(origin, direction, max_distance, true, accepts)
    }

    fn cast_ray(
        &self,
        origin: DVec3,
        direction: DVec3,
        max_distance: f64,
        exact: bool,
        accepts: impl Fn(u8) -> bool,
    ) -> Result<Option<RayHit>, WorkpieceError> {
        let Some(direction) = direction.try_normalize() else { return Ok(None) };
        if !origin.is_finite() || !max_distance.is_finite() || max_distance < 0.0 {
            return Ok(None);
        }
        let axis = Axis::ALL
            .into_iter()
            .max_by(|a, b| direction[a.component()].abs().total_cmp(&direction[b.component()].abs()))
            .unwrap_or(Axis::Z);
        let (u, v) = axis.plane_axes();
        let (u, v, a) = (u.component(), v.component(), axis.component());
        let dims = self.dims();
        let local = origin - dims.origin;
        let aligned = direction[u] == 0.0 && direction[v] == 0.0;
        for (column, entry, exit) in
            ColumnWalker::new(dims, axis, local, direction, max_distance).into_iter().flatten()
        {
            let mut ray = self.cast_column(axis, column[0] as u32, column[1] as u32, exact)?;
            ray.retain(|(interval, _)| accepts(interval.material));
            if let Some((interval, level, distance)) =
                first_overlap(&ray, local[a], direction[a], entry, exit)
            {
                let inside = distance == 0.0 && interval.contains(local[a] as f32);
                let mut normal = -direction;
                if !inside {
                    normal = self
                        .cast_normal(axis, column, interval, direction[a] > 0.0, exact)?
                        .unwrap_or(normal);
                }
                return Ok(Some(RayHit {
                    distance,
                    point: origin + direction * distance,
                    normal,
                    material: interval.material,
                    tag: interval.tag,
                    inside,
                    exact: aligned && level == 0,
                }));
            }
        }
        Ok(None)
    }

    /// Traverses the sampled source volume and clips each encountered material span onto the segment.
    pub(crate) fn material_spans(&self, origin: DVec3, direction: DVec3, length: f64) -> Vec<Interval> {
        let axis = Axis::ALL
            .into_iter()
            .max_by(|a, b| direction[a.component()].abs().total_cmp(&direction[b.component()].abs()))
            .unwrap_or(Axis::Z);
        let a = axis.component();
        let local = origin - self.dims().origin;
        let mut spans = Vec::new();
        for (column, entry, exit) in
            ColumnWalker::new(self.dims(), axis, local, direction, length).into_iter().flatten()
        {
            let ray = self.cast_column(axis, column[0] as u32, column[1] as u32, false).unwrap_or_default();
            for (mut interval, _) in ray {
                let start = (f64::from(interval.lo) - local[a]) / direction[a];
                let end = (f64::from(interval.hi) - local[a]) / direction[a];
                interval.lo = start.min(end).max(entry) as f32;
                interval.hi = start.max(end).min(exit) as f32;
                if interval.lo < interval.hi {
                    if direction[a] < 0.0 {
                        crate::engine::resample_tiles::reverse_faces(&mut interval);
                    }
                    spans.push(interval);
                }
            }
        }
        spans
    }

    fn cast_column(
        &self,
        axis: Axis,
        a: u32,
        b: u32,
        exact: bool,
    ) -> Result<Vec<(Interval, i8)>, WorkpieceError> {
        let dims = self.dims();
        let mut out = Vec::new();
        for w in 0..dims.layers(axis) {
            let level = self.level_of(ray_cell(axis, 0, a, b, w));
            if exact && level > 0 {
                out.extend(self.evaluate_ray_at(axis, 0, a, b, w, u64::MAX)?.into_iter().map(|iv| (iv, 0)));
            } else {
                let sample = |index: u32| {
                    if level >= 0 {
                        index >> u32::from(level as u8)
                    } else {
                        index << u32::from(level.unsigned_abs())
                    }
                };
                let (id, i) = dims.tile_of_ray(axis, level, sample(a), sample(b), w);
                if let Some(ray) = self.tile(&id).and_then(|tile| tile.ray(i)) {
                    out.extend(ray.iter().copied().map(|iv| (iv, level)));
                }
            }
        }
        Ok(out)
    }

    fn cast_normal(
        &self,
        axis: Axis,
        column: [i64; 2],
        interval: Interval,
        lower: bool,
        exact: bool,
    ) -> Result<Option<DVec3>, WorkpieceError> {
        let dims = self.dims();
        let (width, height) = dims.ray_counts(axis, 0);
        let bounds = [i64::from(width), i64::from(height)];
        let (u, v) = axis.plane_axes();
        let plane = [u.component(), v.component()];
        let endpoint = |iv: Interval| f64::from(if lower { iv.lo } else { iv.hi });
        let target = endpoint(interval);
        let mut normal = DVec3::ZERO;
        normal[axis.component()] = if lower { -1.0 } else { 1.0 };
        for d in 0..2 {
            let mut ends = [None; 2];
            for (index, shift) in [-1, 1].into_iter().enumerate() {
                let mut neighbour = column;
                neighbour[d] += shift;
                if (0..bounds[d]).contains(&neighbour[d]) {
                    ends[index] = self
                        .cast_column(axis, neighbour[0] as u32, neighbour[1] as u32, exact)?
                        .into_iter()
                        .map(|(iv, _)| endpoint(iv))
                        .min_by(|a, b| (a - target).abs().total_cmp(&(b - target).abs()));
                }
            }
            if let [Some(lo), Some(hi)] = ends {
                normal[plane[d]] = -normal[axis.component()] * (hi - lo) / (2.0 * dims.pitch);
            }
        }
        Ok(normal.try_normalize())
    }
}

struct ColumnWalker {
    bounds: [i64; 2],
    column: [i64; 2],
    delta: [f64; 2],
    increment: [i64; 2],
    crossing: [f64; 2],
    entry: f64,
    end: f64,
    finished: bool,
}

impl ColumnWalker {
    fn new(
        dims: &crate::lattice::LatticeDims,
        axis: Axis,
        origin: DVec3,
        direction: DVec3,
        length: f64,
    ) -> Option<Self> {
        let (u, v) = axis.plane_axes();
        let (u, v) = (u.component(), v.component());
        let (width, height) = dims.ray_counts(axis, 0);
        let steps = [direction[u], direction[v]];
        let grid_origin = [origin[u] / dims.pitch + 0.5, origin[v] / dims.pitch + 0.5];
        let grid_direction = steps.map(|step| step / dims.pitch);
        let bounds = [width, height].map(i64::from);
        let (entry, end) = clip_plane(grid_origin, grid_direction, bounds, length)?;
        let column = std::array::from_fn(|i| {
            let coordinate = grid_origin[i] + grid_direction[i] * entry;
            let next = if steps[i] < 0.0 { coordinate.ceil() - 1.0 } else { coordinate.floor() };
            (next as i64).clamp(0, bounds[i] - 1)
        });
        let delta = grid_direction.map(|d| (1.0 / d).abs());
        let increment = steps.map(|d| if d < 0.0 { -1 } else { 1 });
        let crossing = std::array::from_fn(|i| {
            if steps[i] == 0.0 {
                f64::INFINITY
            } else {
                let edge = column[i] + i64::from(steps[i] > 0.0);
                (edge as f64 - grid_origin[i]) / grid_direction[i]
            }
        });
        Some(Self { bounds, column, delta, increment, crossing, entry, end, finished: false })
    }
}

impl Iterator for ColumnWalker {
    type Item = ([i64; 2], f64, f64);

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished || !(0..2).all(|i| (0..self.bounds[i]).contains(&self.column[i])) {
            return None;
        }
        let exit = self.end.min(self.crossing[0]).min(self.crossing[1]);
        let result = (self.column, self.entry, exit);
        if exit >= self.end {
            self.finished = true;
        } else {
            for i in 0..2 {
                if self.crossing[i] <= exit {
                    self.column[i] += self.increment[i];
                    self.crossing[i] += self.delta[i];
                }
            }
            self.entry = exit;
        }
        Some(result)
    }
}

fn clip_plane(
    origin: [f64; 2],
    direction: [f64; 2],
    size: [i64; 2],
    max_distance: f64,
) -> Option<(f64, f64)> {
    let (mut start, mut end) = (0.0f64, max_distance);
    for i in 0..2 {
        let max = size[i] as f64;
        if direction[i] == 0.0 {
            if !(0.0..max).contains(&origin[i]) {
                return None;
            }
        } else {
            let a = -origin[i] / direction[i];
            let b = (max - origin[i]) / direction[i];
            start = start.max(a.min(b));
            end = end.min(a.max(b));
        }
    }
    (start <= end).then_some((start, end))
}

fn first_overlap(
    ray: &[(Interval, i8)],
    origin: f64,
    direction: f64,
    entry: f64,
    exit: f64,
) -> Option<(Interval, i8, f64)> {
    let start = origin + direction * entry;
    let candidate = if direction > 0.0 {
        ray.get(ray.partition_point(|(iv, _)| f64::from(iv.hi) <= start))
    } else {
        let end = ray.partition_point(|(iv, _)| f64::from(iv.lo) <= start);
        end.checked_sub(1).and_then(|i| ray.get(i))
    };
    let &(iv, level) = candidate?;
    let boundary = f64::from(if direction > 0.0 { iv.lo } else { iv.hi });
    let distance = entry.max((boundary - origin) / direction);
    (distance <= exit).then_some((iv, level, distance))
}
