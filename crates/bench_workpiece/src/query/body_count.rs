//! Connected components of occupied Z rays. Diagonal-only contacts are excluded.
use crate::engine::TriDexelWorkpiece;
use crate::error::WorkpieceError;
use crate::types::{Axis, Interval};
use glam::DVec3;

/// One connected body: a point inside it and its volume (Z rays).
#[derive(Clone, Copy, Debug)]
pub struct Body {
    /// A point in the body's material, workpiece frame, mm.
    pub seed: DVec3,
    /// Volume, mm^3.
    pub volume_mm3: f64,
}

#[derive(Clone, Copy)]
struct Span {
    lo: f32,
    hi: f32,
    component: usize,
}

impl TriDexelWorkpiece {
    /// Counts bodies by joining touching intervals along a Z ray and overlapping intervals on neighbouring
    /// Z rays. Thin diagonal links can be missed. With `exact`, coarse cells use the level-0 oracle.
    ///
    /// # Errors
    /// Exact reconstruction fails, or the component index runs out of its memory budget.
    pub fn body_count(&self, exact: bool) -> Result<u64, WorkpieceError> {
        Ok(self.bodies(exact)?.len() as u64)
    }

    /// The connected bodies of [`Self::body_count`], in ray order of their first interval.
    ///
    /// # Errors
    /// As [`Self::body_count`].
    pub fn bodies(&self, exact: bool) -> Result<Vec<Body>, WorkpieceError> {
        let dims = self.dims();
        let (columns, rows) = dims.ray_counts(Axis::Z, 0);
        let mut previous = vec![Vec::<Span>::new(); columns as usize];
        let mut current = previous.clone();
        let mut parents = Vec::new();
        // Per component: its first interval's middle and the length of its own intervals.
        let mut found: Vec<(DVec3, f64)> = Vec::new();
        for row in 0..rows {
            for col in 0..columns {
                let c = col as usize;
                let ray = if exact { self.z_ray_exact(col, row)? } else { self.z_ray(col, row) };
                current[c].clear();
                append_spans(&mut current[c], &ray, &mut parents, self.config().max_memory_bytes)?;
                for span in &current[c] {
                    let (x, y) = dims.ray_position(Axis::Z, 0, col, row);
                    let middle = dims.origin.z + f64::from(span.lo + span.hi) * 0.5;
                    found.push((DVec3::new(x, y, middle), f64::from(span.hi - span.lo)));
                }
                connect(&current[c], &previous[c], &mut parents);
                if c > 0 {
                    connect(&current[c], &current[c - 1], &mut parents);
                }
            }
            std::mem::swap(&mut previous, &mut current);
        }
        let area = dims.pitch * dims.pitch;
        let mut bodies: std::collections::BTreeMap<usize, Body> = std::collections::BTreeMap::new();
        for (id, (seed, length)) in found.into_iter().enumerate() {
            let body = bodies.entry(root(&mut parents, id)).or_insert(Body { seed, volume_mm3: 0.0 });
            body.volume_mm3 += length * area;
        }
        Ok(bodies.into_values().collect())
    }
}

fn append_spans(
    spans: &mut Vec<Span>,
    ray: &[Interval],
    parents: &mut Vec<usize>,
    budget: u64,
) -> Result<(), WorkpieceError> {
    for interval in ray {
        if let Some(last) = spans.last_mut().filter(|last| interval.lo <= last.hi) {
            last.hi = last.hi.max(interval.hi);
            continue;
        }
        let component = parents.len();
        let bytes = (component as u64 + 1) * size_of::<usize>() as u64;
        if bytes > budget {
            return Err(WorkpieceError::MemoryLimit(bytes));
        }
        parents.try_reserve(1).map_err(|_| WorkpieceError::MemoryLimit(bytes))?;
        parents.push(component);
        spans.push(Span { lo: interval.lo, hi: interval.hi, component });
    }
    Ok(())
}

fn root(parents: &mut [usize], mut id: usize) -> usize {
    while id != parents[id] {
        parents[id] = parents[parents[id]];
        id = parents[id];
    }
    id
}

fn connect(a: &[Span], b: &[Span], parents: &mut [usize]) {
    let (mut i, mut j) = (0, 0);
    while let (Some(a), Some(b)) = (a.get(i), b.get(j)) {
        if a.lo < b.hi && b.lo < a.hi {
            let (a, b) = (root(parents, a.component), root(parents, b.component));
            parents[a.max(b)] = a.min(b);
        }
        if a.hi <= b.hi {
            i += 1;
        } else {
            j += 1;
        }
    }
}
