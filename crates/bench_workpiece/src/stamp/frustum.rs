//! Ray ranges inside one tool-profile frustum, still or swept along a level move.
use super::{quadratic_le_zero, Ranges};
use crate::tool_profile::Frustum;
use glam::{DVec2, DVec3};

/// A frustum with its slope precomputed (one per profile segment and pose).
#[derive(Clone, Copy, Debug)]
pub(super) struct PreparedFrustum {
    pub(super) f: Frustum,
    /// `(r1 - r0) / (h1 - h0)`.
    pub(super) k: f64,
}

impl PreparedFrustum {
    pub(super) fn new(f: Frustum) -> Self {
        Self { f, k: (f.r1 - f.r0) / (f.h1 - f.h0) }
    }
}

/// Ranges of `t` where the ray `a + t u` (body space) is inside one frustum.
#[allow(clippy::float_cmp)] // `u.z == 1.0` is exact on purpose: the axis-aligned case only.
pub(super) fn frustum_ranges(
    prepared: &PreparedFrustum,
    a: DVec3,
    u: DVec3,
    lo: f64,
    hi: f64,
    out: &mut Ranges,
) {
    let f = &prepared.f;
    // Slab h0 <= a.z + t u.z <= h1. A ray along the body axis (u.z = 1, the vertical tool on a Z ray) skips
    // the divisions; `x / 1.0 == x` exactly, so the result is the same.
    let (mut lo, mut hi) = (lo, hi);
    if u.z.abs() < 1e-12 {
        if a.z < f.h0 || a.z > f.h1 {
            return;
        }
    } else if u.z == 1.0 {
        lo = lo.max(f.h0 - a.z);
        hi = hi.min(f.h1 - a.z);
    } else {
        let (s0, s1) = ((f.h0 - a.z) / u.z, (f.h1 - a.z) / u.z);
        lo = lo.max(s0.min(s1));
        hi = hi.min(s0.max(s1));
    }
    if lo > hi {
        return;
    }
    let k = prepared.k;
    // An axial ray stays at one radius throughout a cylinder. The quadratic
    // reduces to its constant term, with the same subtraction at the boundary.
    if k == 0.0 && u.x == 0.0 && u.y == 0.0 {
        if f.r0 >= 0.0 && a.x * a.x + a.y * a.y - f.r0 * f.r0 <= 0.0 {
            out.push((lo, hi));
        }
        return;
    }
    let ra = f.r0 + k * (a.z - f.h0);
    // r(z(t)) = ra + k u.z t >= 0 keeps the real nappe of the cone.
    let kr = k * u.z;
    if kr.abs() > 1e-15 {
        let root = -ra / kr;
        if kr > 0.0 {
            lo = lo.max(root);
        } else {
            hi = hi.min(root);
        }
    } else if ra < 0.0 {
        return;
    }
    if lo > hi {
        return;
    }
    let qa = u.x * u.x + u.y * u.y - kr * kr;
    let qb = 2.0 * (a.x * u.x + a.y * u.y - ra * kr);
    let qc = a.x * a.x + a.y * a.y - ra * ra;
    quadratic_le_zero(qa, qb, qc, lo, hi, out);
}

/// Ranges of `s` where the level ray `a + s u` (body space, `u.z = 0`, `|u| = 1`) is inside the frustum swept
/// along the level `d`. At the ray's height the frustum is a disc and its sweep a stadium, which is convex, so
/// the inside set is one interval: the hull of the ray's chords through the two end discs and the band between.
#[allow(clippy::many_single_char_names)] // The ray and sweep vectors keep the notation of the doc comment.
pub(super) fn swept_frustum_ranges(
    prepared: &PreparedFrustum,
    a: DVec3,
    u: DVec3,
    d: DVec3,
    span: (f64, f64),
    out: &mut Ranges,
) {
    let f = &prepared.f;
    if a.z < f.h0 || a.z > f.h1 {
        return;
    }
    let r = f.r0 + prepared.k * (a.z - f.h0);
    if r < 0.0 {
        return;
    }
    let (p, v, d) = (DVec2::new(a.x, a.y), DVec2::new(u.x, u.y), DVec2::new(d.x, d.y));
    let (mut from, mut to) = (f64::INFINITY, f64::NEG_INFINITY);
    for centre in [DVec2::ZERO, d] {
        let w = p - centre;
        let b = w.dot(v);
        let disc = b * b - (w.length_squared() - r * r);
        if disc >= 0.0 {
            let root = disc.sqrt();
            from = from.min(-b - root);
            to = to.max(-b + root);
        }
    }
    let length = d.length();
    if length > 0.0 {
        let e = d / length;
        let n = e.perp();
        let (mut s0, mut s1) = (f64::NEG_INFINITY, f64::INFINITY);
        for (offset, slope, min, max) in [(p.dot(e), v.dot(e), 0.0, length), (p.dot(n), v.dot(n), -r, r)] {
            if slope.abs() < 1e-12 {
                if offset < min || offset > max {
                    return finish_swept(from, to, span, out);
                }
            } else {
                let (t0, t1) = ((min - offset) / slope, (max - offset) / slope);
                s0 = s0.max(t0.min(t1));
                s1 = s1.min(t0.max(t1));
            }
        }
        if s0 <= s1 {
            from = from.min(s0);
            to = to.max(s1);
        }
    }
    finish_swept(from, to, span, out);
}

fn finish_swept(from: f64, to: f64, span: (f64, f64), out: &mut Ranges) {
    let (from, to) = (from.max(span.0), to.min(span.1));
    if from <= to {
        out.push((from, to));
    }
}

pub(super) fn clip_line(
    (lo, hi): (f64, f64),
    offset: f64,
    rate: f64,
    (min, max): (f64, f64),
) -> Option<(f64, f64)> {
    if rate.abs() < 1e-15 {
        return (offset >= min && offset <= max).then_some((lo, hi));
    }
    let a = (min - offset) / rate;
    let b = (max - offset) / rate;
    let (lo, hi) = (lo.max(a.min(b)), hi.min(a.max(b)));
    (lo <= hi).then_some((lo, hi))
}
