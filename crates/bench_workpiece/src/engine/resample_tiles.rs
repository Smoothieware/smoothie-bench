//! Transfer of sampled volume when the original edit history is unavailable.
use super::{fresh_tile, tile_ids_of, TriDexelWorkpiece};
use crate::error::WorkpieceError;
use crate::lattice::LatticeDims;
use crate::ops::{InitialShape, WorkpieceConfig};
use crate::ray_ops::normalize;
use crate::tile::{TileState, TileView};
use crate::types::{flags, Interval, IntervalBuf, MaterialId};
use glam::{DAffine3, DVec3};
use std::collections::BTreeMap;
use std::sync::Arc;

type Kind = (u8, u8, u8);

impl TriDexelWorkpiece {
    pub(super) fn resample_tiles(
        &self,
        mut target: WorkpieceConfig,
        transform: DAffine3,
        axis_permutation: bool,
    ) -> Result<(Self, f64), WorkpieceError> {
        target.initial = InitialShape::Empty;
        let mut part = Self::create(target, self.journal.epoch().saturating_add(1))?;
        let inverse = transform.inverse();
        let origin_offset = (inverse.transform_point3(part.dims.origin) - self.dims.origin) / self.dims.pitch;
        let exact = axis_permutation
            && self.levels.is_uniform()
            && part.levels.is_uniform()
            && self.dims.pitch_at(self.levels.default_level()).to_bits()
                == part.dims.pitch_at(part.levels.default_level()).to_bits()
            && self.levels.default_level() == 0
            && (origin_offset - origin_offset.round()).abs().max_element() < 1e-9;
        let mut bytes = 0;
        for id in tile_ids_of(&part.dims, &part.levels) {
            let mut tile = fresh_tile(&part.dims, id, None, 0);
            tile.ensure_dense();
            let TileState::Dense(dense) = &mut tile.state else { unreachable!() };
            let (plane_a, plane_b) = id.axis.plane_axes();
            let pitch = part.dims.pitch_at(id.level);
            let du = inverse.transform_vector3(plane_a.unit() * pitch);
            let dv = inverse.transform_vector3(plane_b.unit() * pitch);
            let direction = inverse.transform_vector3(id.axis.unit()).normalize();
            let (lo, hi) = part.dims.layer_bounds(id.w);
            let hi = hi.min(part.dims.extent_along(id.axis));
            for index in 0..dense.heads.len() {
                if !dense.heads[index].present() {
                    continue;
                }
                let (a, b) = LatticeDims::ray_of_tile(&id, index);
                let point = part.dims.origin
                    + id.axis.unit() * lo
                    + plane_a.unit() * (f64::from(a) * pitch)
                    + plane_b.unit() * (f64::from(b) * pitch);
                let origin = inverse.transform_point3(point);
                let mut intervals = if exact {
                    self.material_spans(origin, direction, hi - lo)
                } else {
                    voted_spans(self, origin, direction, du, dv, hi - lo)
                };
                for interval in &mut intervals {
                    part.cfg.materials.check(MaterialId(interval.material))?;
                    interval.lo = (lo + f64::from(interval.lo)) as f32;
                    interval.hi = (lo + f64::from(interval.hi)) as f32;
                }
                intervals.sort_unstable_by(|a, b| a.lo.total_cmp(&b.lo));
                let mut ray = IntervalBuf::from_vec(intervals);
                normalize(&mut ray);
                dense.write_ray(index, &ray, usize::from(part.cfg.max_intervals_per_ray))?;
            }
            if dense.live == 0 {
                continue;
            }
            dense.compact();
            tile.try_collapse();
            tile.refresh_hull();
            bytes += tile.byte_size() as u64;
            if bytes > part.cfg.max_memory_bytes {
                return Err(WorkpieceError::MemoryLimit(bytes));
            }
            part.tiles.insert(id, Arc::new(tile));
        }
        part.has_oracle_history = false;
        part.tags = self.tags.clone();
        part.materials = part
            .tiles
            .values()
            .flat_map(|tile| {
                (0..usize::from(tile.edge()).pow(2))
                    .filter_map(|i| tile.ray(i))
                    .flatten()
                    .map(|iv| iv.material)
            })
            .collect();
        let estimate = if exact {
            0.0
        } else {
            let source_pitch =
                self.levels.levels_in_use().map(|level| self.dims.pitch_at(level)).fold(0.0, f64::max);
            0.5 * (source_pitch + part.dims.pitch_at(part.levels.default_level()))
        };
        Ok((part, estimate))
    }
}

// Sample a 4 × 4 subgrid of equal-area footprints. Keep spans with at least half the area covered, and
// resolve mixed material metadata by greatest subgrid coverage then by a stable material/tag/flags order.
fn voted_spans(
    source: &TriDexelWorkpiece,
    origin: DVec3,
    direction: DVec3,
    u: DVec3,
    v: DVec3,
    length: f64,
) -> Vec<Interval> {
    let mut events = Vec::<(f32, Kind, i32)>::new();
    for y in [-0.375, -0.125, 0.125, 0.375] {
        for x in [-0.375, -0.125, 0.125, 0.375] {
            for interval in source.material_spans(origin + u * x + v * y, direction, length) {
                let kind = (interval.material, interval.tag, interval.flags);
                events.push((interval.lo, kind, 1));
                events.push((interval.hi, kind, -1));
            }
        }
    }
    events.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut active = BTreeMap::<Kind, i32>::new();
    let mut covered = 0;
    let mut out: Vec<Interval> = Vec::new();
    let mut start = 0.0;
    for (end, kind, delta) in events {
        if end > start && covered >= 8 {
            if let Some((&(material, tag, flags), _)) = active.iter().max_by_key(|(_, count)| *count) {
                let next = Interval::new(start, end, material, tag, flags);
                if let Some(last) =
                    out.last_mut().filter(|iv| iv.hi.to_bits() == start.to_bits() && iv.same_kind(&next))
                {
                    last.hi = end;
                } else {
                    out.push(next);
                }
            }
        }
        if end > start {
            start = end;
        }
        covered += delta;
        let count = active.entry(kind).or_default();
        *count += delta;
        if *count == 0 {
            active.remove(&kind);
        }
    }
    out
}

pub(crate) fn reverse_faces(interval: &mut Interval) {
    let lo = interval.flags & flags::LO_STOCK_FACE != 0;
    let hi = interval.flags & flags::HI_STOCK_FACE != 0;
    interval.flags &= !(flags::LO_STOCK_FACE | flags::HI_STOCK_FACE);
    if lo {
        interval.flags |= flags::HI_STOCK_FACE;
    }
    if hi {
        interval.flags |= flags::LO_STOCK_FACE;
    }
}
