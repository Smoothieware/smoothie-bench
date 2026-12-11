//! Pure operations on one ray's sorted, disjoint interval list (spec 04 4.5.1). These are the only functions
//! that change interval content; the engine, the oracle and the tests all go through them.
use crate::types::{flags, Interval, IntervalBuf, MIN_INTERVAL_MM};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// What happens where added material meets existing material.
///
/// ```
/// use bench_workpiece::ray_ops::{add_range, AddPolicy};
/// use bench_workpiece::types::{Interval, IntervalBuf};
/// let mut ray: IntervalBuf = [Interval::new(0.0, 4.0, 1, 0, 0)].into_iter().collect();
/// add_range(&mut ray, 2.0, 6.0, 2, 0, 0, AddPolicy::KeepExisting);
/// assert_eq!((ray[1].lo, ray[1].hi, ray[1].material), (4.0, 6.0, 2)); // only the gap is filled
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum AddPolicy {
    /// Only fill gaps; existing intervals keep their material and tag (default for printing).
    KeepExisting,
    /// The new material replaces existing material where they overlap.
    Overwrite,
}

/// Drops intervals shorter than `MIN_INTERVAL_MM`.
pub fn drop_short(ray: &mut IntervalBuf) {
    ray.retain(|iv| iv.hi - iv.lo >= MIN_INTERVAL_MM);
}

/// Removes `[a, b)` from the ray: splits, trims or deletes intervals. Cut faces lose their stock-face flag.
pub fn subtract_range(ray: &mut IntervalBuf, a: f32, b: f32) {
    if b - a < MIN_INTERVAL_MM * 0.5 || ray.is_empty() {
        return;
    }
    if ray.iter().all(|iv| iv.hi <= a || iv.lo >= b) {
        return;
    }
    let mut out = IntervalBuf::new();
    for iv in ray.iter() {
        if iv.hi <= a || iv.lo >= b {
            out.push(*iv);
            continue;
        }
        if iv.lo < a {
            out.push(Interval { hi: a, flags: iv.flags & !flags::HI_STOCK_FACE, ..*iv });
        }
        if iv.hi > b {
            out.push(Interval { lo: b, flags: iv.flags & !flags::LO_STOCK_FACE, ..*iv });
        }
    }
    drop_short(&mut out);
    *ray = out;
}

/// `current` minus every range of `cuts` (sorted by start, may overlap), written to `out` (cleared first) in
/// one pass: the same result as copying `current` and calling `subtract_range` per cut. Each kept piece takes
/// its bounds from `current` or from a cut (no arithmetic), cut faces lose their stock-face flag, and pieces
/// shorter than the minimum are dropped when any cut met material (as `subtract_range` does). Returns whether a
/// cut met material; `out` is then the new ray, otherwise a copy of `current`.
///
/// ```
/// use bench_workpiece::ray_ops::subtract_sorted_into;
/// use bench_workpiece::types::{Interval, IntervalBuf};
/// let mut out = IntervalBuf::new();
/// let current = [Interval::new(0.0, 10.0, 1, 0, 0)];
/// assert!(subtract_sorted_into(&current, &[(2.0, 3.0), (5.0, 6.0)], &mut out));
/// let bounds: Vec<(f32, f32)> = out.iter().map(|iv| (iv.lo, iv.hi)).collect();
/// assert_eq!(bounds, [(0.0, 2.0), (3.0, 5.0), (6.0, 10.0)]);
/// ```
pub fn subtract_sorted_into(current: &[Interval], cuts: &[(f32, f32)], out: &mut IntervalBuf) -> bool {
    out.clear();
    let mut touched = false;
    for iv in current {
        let (mut lo, mut fl, mut alive) = (iv.lo, iv.flags, true);
        for &(a, b) in cuts {
            if a >= iv.hi {
                break;
            }
            if b - a < MIN_INTERVAL_MM * 0.5 || b <= lo {
                continue;
            }
            touched = true;
            if lo < a {
                out.push(Interval { lo, hi: a, flags: fl & !flags::HI_STOCK_FACE, ..*iv });
            }
            if iv.hi > b {
                lo = b;
                fl &= !flags::LO_STOCK_FACE;
            } else {
                alive = false;
                break;
            }
        }
        if alive {
            out.push(Interval { lo, flags: fl, ..*iv });
        }
    }
    if touched {
        drop_short(out);
    }
    touched
}

/// Subtracts sorted, disjoint ranges in one pass; equal to repeated `subtract_range`.
pub fn subtract_ranges(ray: &mut IntervalBuf, ranges: &[(f32, f32)]) {
    for &(a, b) in ranges {
        subtract_range(ray, a, b);
    }
}

/// Inserts `iv` keeping the list sorted by `lo`.
fn insert_sorted(ray: &mut IntervalBuf, iv: Interval) {
    let at = ray.partition_point(|x| x.lo < iv.lo);
    ray.insert(at, iv);
}

/// Adds `[a, b)` of material `m` with tag `t` and `fl` flags under `policy`.
pub fn add_range(ray: &mut IntervalBuf, a: f32, b: f32, m: u8, t: u8, fl: u8, policy: AddPolicy) {
    if b - a < MIN_INTERVAL_MM {
        return;
    }
    match policy {
        AddPolicy::Overwrite => {
            subtract_range(ray, a, b);
            insert_sorted(ray, Interval::new(a, b, m, t, fl));
        }
        AddPolicy::KeepExisting => {
            let mut cursor = a;
            let mut gaps: smallvec::SmallVec<[(f32, f32); 4]> = smallvec::SmallVec::new();
            for iv in ray.iter() {
                if iv.hi <= cursor {
                    continue;
                }
                if iv.lo >= b {
                    break;
                }
                if iv.lo > cursor {
                    gaps.push((cursor, iv.lo.min(b)));
                }
                cursor = cursor.max(iv.hi);
                if cursor >= b {
                    break;
                }
            }
            if cursor < b {
                gaps.push((cursor, b));
            }
            for (g0, g1) in gaps {
                if g1 - g0 >= MIN_INTERVAL_MM {
                    insert_sorted(ray, Interval::new(g0, g1, m, t, fl));
                }
            }
        }
    }
    normalize(ray);
}

/// Adds sorted, disjoint ranges; equal to repeated `add_range`.
pub fn add_ranges(ray: &mut IntervalBuf, ranges: &[(f32, f32)], m: u8, t: u8, fl: u8, policy: AddPolicy) {
    for &(a, b) in ranges {
        add_range(ray, a, b, m, t, fl, policy);
    }
}

/// Merges touching or overlapping neighbours of the same kind and drops intervals shorter than the minimum.
/// Overlaps of different kinds cannot exist (invariant I2); in release builds they are repaired by trimming
/// the earlier interval, in debug builds they assert.
pub fn normalize(ray: &mut IntervalBuf) {
    if ray.len() < 2 {
        drop_short(ray);
        return;
    }
    let mut out = IntervalBuf::new();
    for iv in ray.iter() {
        if let Some(last) = out.last_mut() {
            if last.hi >= iv.lo && last.same_kind(iv) {
                last.hi = last.hi.max(iv.hi);
                continue;
            }
            if last.hi > iv.lo {
                debug_assert!(false, "overlapping intervals of different kinds: {last:?} {iv:?}");
                last.hi = iv.lo;
            }
        }
        out.push(*iv);
    }
    drop_short(&mut out);
    *ray = out;
}

/// Total length of the intervals, mm.
#[must_use]
pub fn total_length(ray: &[Interval]) -> f64 {
    ray.iter().map(|iv| f64::from(iv.hi) - f64::from(iv.lo)).sum()
}

/// Checks I1..I3 on one ray: sorted, positive lengths of at least the minimum, no overlap, touching only
/// across kinds, material non-zero.
pub fn check_ray(ray: &[Interval]) -> Result<(), String> {
    for (i, iv) in ray.iter().enumerate() {
        if !(iv.lo.is_finite() && iv.hi.is_finite()) {
            return Err(format!("I4: interval {i} not finite"));
        }
        if iv.hi - iv.lo < MIN_INTERVAL_MM {
            return Err(format!("I1: interval {i} [{}, {}) shorter than the minimum", iv.lo, iv.hi));
        }
        if iv.material == 0 {
            return Err(format!("I3: interval {i} has material 0"));
        }
        if let Some(prev) = i.checked_sub(1).map(|p| ray[p]) {
            if prev.hi > iv.lo {
                return Err(format!("I2: intervals {} and {i} overlap", i - 1));
            }
            if prev.hi >= iv.lo && prev.same_kind(iv) {
                return Err(format!("I2: intervals {} and {i} touch with the same kind", i - 1));
            }
        }
    }
    Ok(())
}
