//! Ray against one stamp body (spec 04 4.10.2, plan 04 WP-13). Pure, `f64` inside, endpoints snapped to the
//! quantum `q = pitch / 4096` so the three sets decide lattice nodes identically. The reference oracle and the
//! engine both call `body_ray_intervals`, which is what makes them agree.
use crate::tool_profile::{Frustum, ToolProfile};
use crate::types::{Aabb, Axis};
use glam::{DQuat, DVec2, DVec3};
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

mod solid;
pub(crate) use solid::ConvexStamp;

/// Parameter ranges along a ray, mm.
pub type Ranges = SmallVec<[(f64, f64); 4]>;

/// A body that can be stamped.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum StampBody {
    /// A solid of revolution about the pose axis, tip at the pose position.
    Revolved {
        /// Profile.
        profile: ToolProfile,
        /// Radius scale (1.0 normally).
        scale: f32,
    },
    /// A box centred on the pose position; local Z is the pose axis, local X follows the roll.
    OrientedBox {
        /// Half extents along local X, Y, Z, mm.
        half_extents: DVec3,
    },
}

impl StampBody {
    /// A revolved body at scale 1.
    #[must_use]
    pub fn revolved(profile: ToolProfile) -> Self {
        StampBody::Revolved { profile, scale: 1.0 }
    }

    /// Radius of a sphere around the pose position that contains the body.
    #[must_use]
    pub fn bounding_radius(&self) -> f64 {
        match self {
            StampBody::Revolved { profile, scale } => {
                profile.max_radius_mm * f64::from(*scale) + profile.total_length_mm
            }
            StampBody::OrientedBox { half_extents } => half_extents.length(),
        }
    }

    /// `WP_TOOL_PROFILE_INVALID` for a bad profile or a non-positive half extent.
    pub fn validate(&self) -> Result<(), crate::error::WorkpieceError> {
        match self {
            StampBody::Revolved { profile, scale } => {
                if scale.is_nan() || *scale <= 0.0 {
                    return Err(crate::error::WorkpieceError::ToolProfileInvalid(
                        "scale must be positive".into(),
                    ));
                }
                profile.validate()
            }
            StampBody::OrientedBox { half_extents } => {
                if half_extents.min_element() > 0.0 && half_extents.is_finite() {
                    Ok(())
                } else {
                    Err(crate::error::WorkpieceError::ToolProfileInvalid(
                        "box half extents must be positive".into(),
                    ))
                }
            }
        }
    }

    /// Conservative `PartFrame` box of the body at `pose`; `cutting_only` limits a revolved body to its flutes.
    #[must_use]
    pub fn world_aabb(&self, pose: &BodyPose, cutting_only: bool) -> Aabb {
        match self {
            StampBody::Revolved { profile, scale } => {
                let length = if cutting_only { profile.cutting_length_mm } else { profile.total_length_mm };
                let radius = profile.max_radius_below(length) * f64::from(*scale);
                let end = pose.tip + pose.axis * length;
                let lateral = (DVec3::ONE - pose.axis * pose.axis).max(DVec3::ZERO);
                let pad = DVec3::new(lateral.x.sqrt(), lateral.y.sqrt(), lateral.z.sqrt()) * radius;
                Aabb { min: pose.tip.min(end) - pad, max: pose.tip.max(end) + pad }
            }
            StampBody::OrientedBox { half_extents } => {
                let rotation = box_rotation(pose);
                let mut reach = DVec3::ZERO;
                for (i, h) in half_extents.to_array().into_iter().enumerate() {
                    reach += (rotation * DVec3::AXES[i]).abs() * h;
                }
                Aabb { min: pose.tip - reach, max: pose.tip + reach }
            }
        }
    }
}

/// Where a body sits: tip (or box centre), unit axis, roll (boxes only).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BodyPose {
    /// Tip of a revolved body, centre of a box, `PartFrame` mm.
    pub tip: DVec3,
    /// Unit body axis.
    pub axis: DVec3,
    /// Roll about the axis, radians (irrelevant for solids of revolution).
    pub roll: f64,
}

/// One lattice ray: along `+axis`, through `origin` (the point at ray coordinate 0, the lattice origin's
/// coordinate along the axis).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayRef {
    /// Ray direction.
    pub axis: Axis,
    /// Point at ray coordinate 0.
    pub origin: DVec3,
    /// Ray coordinate range worth evaluating, mm (the lattice extent plus a margin).
    pub span: (f64, f64),
}

fn box_rotation(pose: &BodyPose) -> DQuat {
    DQuat::from_rotation_arc(DVec3::Z, pose.axis.normalize()) * DQuat::from_rotation_z(pose.roll)
}

/// Snaps to the quantum `q` (round half to even); `q = 0` disables snapping.
#[must_use]
pub fn snap(value: f64, q: f64) -> f64 {
    if q > 0.0 {
        rint(value / q) * q
    } else {
        value
    }
}

/// Round half to even, bit-identical to `libm::rint` in the default rounding mode: below `2^52` in magnitude,
/// adding and subtracting `2^52` leaves the nearest integer (the hardware rounds the sum half to even). About
/// ten times cheaper than the software `rint` on baseline x86-64, which matters at one call per ray end.
#[inline]
fn rint(x: f64) -> f64 {
    const TWO_52: f64 = 4_503_599_627_370_496.0;
    let magnitude = x.abs();
    if magnitude < TWO_52 {
        ((magnitude + TWO_52) - TWO_52).copysign(x)
    } else {
        x
    }
}

/// The ranges of `t` in `[lo, hi]` where `A t^2 + B t + C <= 0`.
fn quadratic_le_zero(a: f64, b: f64, c: f64, lo: f64, hi: f64, out: &mut Ranges) {
    if lo > hi {
        return;
    }
    let scale = a.abs().max(b.abs()).max(c.abs()).max(1.0);
    if a.abs() <= 1e-12 * scale {
        if b.abs() <= 1e-15 * scale {
            if c <= 0.0 {
                out.push((lo, hi));
            }
            return;
        }
        let root = -c / b;
        let (from, to) = if b > 0.0 { (lo, root.min(hi)) } else { (root.max(lo), hi) };
        if from <= to {
            out.push((from, to));
        }
        return;
    }
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        if a < 0.0 {
            out.push((lo, hi));
        }
        return;
    }
    // Numerically stable roots.
    let sq = disc.sqrt();
    let q = -0.5 * (b + if b >= 0.0 { sq } else { -sq });
    let (mut t1, mut t2) = if q == 0.0 { (0.0, 0.0) } else { (q / a, c / q) };
    if t1 > t2 {
        std::mem::swap(&mut t1, &mut t2);
    }
    if a > 0.0 {
        let (from, to) = (t1.max(lo), t2.min(hi));
        if from <= to {
            out.push((from, to));
        }
    } else {
        if lo <= t1.min(hi) {
            out.push((lo, t1.min(hi)));
        }
        if t2.max(lo) <= hi {
            out.push((t2.max(lo), hi));
        }
    }
}

/// A frustum with its slope precomputed (one per profile segment and pose).
#[derive(Clone, Copy, Debug)]
struct PreparedFrustum {
    f: Frustum,
    /// `(r1 - r0) / (h1 - h0)`.
    k: f64,
}

impl PreparedFrustum {
    fn new(f: Frustum) -> Self {
        Self { f, k: (f.r1 - f.r0) / (f.h1 - f.h0) }
    }
}

/// Ranges of `t` where the ray `a + t u` (body space) is inside one frustum.
#[allow(clippy::float_cmp)] // `u.z == 1.0` is exact on purpose: the axis-aligned case only.
fn frustum_ranges(prepared: &PreparedFrustum, a: DVec3, u: DVec3, lo: f64, hi: f64, out: &mut Ranges) {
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
fn swept_frustum_ranges(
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

fn clip_line((lo, hi): (f64, f64), offset: f64, rate: f64, (min, max): (f64, f64)) -> Option<(f64, f64)> {
    if rate.abs() < 1e-15 {
        return (offset >= min && offset <= max).then_some((lo, hi));
    }
    let a = (min - offset) / rate;
    let b = (max - offset) / rate;
    let (lo, hi) = (lo.max(a.min(b)), hi.min(a.max(b)));
    (lo <= hi).then_some((lo, hi))
}

/// Sorts and merges ranges that overlap or touch within `1e-9`.
pub fn merge_ranges(ranges: &mut Ranges) {
    if ranges.len() < 2 {
        return;
    }
    ranges.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut out = Ranges::new();
    for &(s, e) in ranges.iter() {
        match out.last_mut() {
            Some(last) if s <= last.1 + 1e-9 => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    *ranges = out;
}

/// The disc or stadium a vertical body covers in the XY plane (`PreparedBody::z_footprint`).
#[derive(Clone, Copy, Debug)]
pub struct ZFootprint {
    from: DVec2,
    delta: DVec2,
    inverse_length2: f64,
    reach2: f64,
}

impl ZFootprint {
    /// Whether the point `(x, y)` lies within the footprint (padded at construction).
    #[inline]
    #[must_use]
    pub fn contains(&self, x: f64, y: f64) -> bool {
        let w = DVec2::new(x, y) - self.from;
        let t = (w.dot(self.delta) * self.inverse_length2).clamp(0.0, 1.0);
        (w - self.delta * t).length_squared() <= self.reach2
    }
}

/// A body at one pose with everything that does not depend on the ray precomputed (frusta, rotation).
#[derive(Clone, Debug)]
pub struct PreparedBody {
    shape: PreparedShape,
}

#[derive(Clone, Debug)]
enum PreparedShape {
    Revolved {
        frusta: Vec<PreparedFrustum>,
        tip: DVec3,
        inverse: Option<DQuat>,
    },
    /// A vertical solid of revolution translated by the horizontal `delta` from `tip`: the exact swept volume.
    Swept {
        frusta: Vec<PreparedFrustum>,
        tip: DVec3,
        delta: DVec3,
    },
    Box {
        centre: DVec3,
        inverse: DQuat,
        half: DVec3,
    },
}

impl PreparedBody {
    /// Prepares `body` at `pose`; `cutting_only` limits a revolved body to its flutes.
    #[must_use]
    pub fn new(body: &StampBody, pose: &BodyPose, cutting_only: bool) -> Self {
        Self::for_collision(body, pose, cutting_only, false)
    }

    /// Prepares a body for an overlap test with optional shank-only selection.
    pub(crate) fn for_collision(
        body: &StampBody,
        pose: &BodyPose,
        cutting_only: bool,
        ignore_flutes: bool,
    ) -> Self {
        let shape = match body {
            StampBody::Revolved { profile, scale } => {
                let limit = if cutting_only { profile.cutting_length_mm } else { profile.total_length_mm };
                let inverse = (pose.axis != DVec3::Z)
                    .then(|| DQuat::from_rotation_arc(DVec3::Z, pose.axis.normalize()).inverse());
                let frusta = profile
                    .frusta(f64::from(*scale), limit)
                    .into_iter()
                    .filter_map(|mut frustum| {
                        if ignore_flutes {
                            let bottom = profile.cutting_length_mm;
                            if frustum.h1 <= bottom {
                                return None;
                            }
                            if frustum.h0 < bottom {
                                frustum.r0 += (frustum.r1 - frustum.r0) * (bottom - frustum.h0)
                                    / (frustum.h1 - frustum.h0);
                                frustum.h0 = bottom;
                            }
                        }
                        Some(PreparedFrustum::new(frustum))
                    })
                    .collect();
                PreparedShape::Revolved { frusta, tip: pose.tip, inverse }
            }
            StampBody::OrientedBox { half_extents } => PreparedShape::Box {
                centre: pose.tip,
                inverse: box_rotation(pose).inverse(),
                half: *half_extents,
            },
        };
        Self { shape }
    }

    /// The exact volume swept by a solid of revolution with a vertical axis (`+Z`) translated horizontally
    /// from `from` to `to` (2.5D milling); `None` for any other body or motion (callers stamp poses instead).
    /// Unlike stamps spaced along the path, it leaves no scallops between stamps, so a wall on a lattice line
    /// keeps its half-open ray (`[min, max)`) at every point along the wall.
    #[must_use]
    #[allow(clippy::float_cmp)] // Exact: only an exactly vertical axis and an exactly level move qualify.
    pub fn swept(body: &StampBody, from: &BodyPose, to: &BodyPose, cutting_only: bool) -> Option<Self> {
        let StampBody::Revolved { profile, scale } = body else { return None };
        let delta = to.tip - from.tip;
        if from.axis != DVec3::Z || to.axis != DVec3::Z || delta.z != 0.0 {
            return None;
        }
        let limit = if cutting_only { profile.cutting_length_mm } else { profile.total_length_mm };
        let frusta = profile.frusta(f64::from(*scale), limit).into_iter().map(PreparedFrustum::new).collect();
        Some(Self { shape: PreparedShape::Swept { frusta, tip: from.tip, delta } })
    }

    /// For a level ray (along X or Y) of a vertical body (`+Z` axis, a stamp or a swept segment): the index of
    /// the one frustum whose height band holds the ray, when that frustum is a cylinder (`k == 0`). The ranges
    /// of every such ray then depend only on its lateral position, not on its height (the cross-section is the
    /// same disc or stadium, computed with bit-identical arithmetic), so callers may reuse them up a column of
    /// rays. `None` otherwise.
    #[must_use]
    #[allow(clippy::float_cmp)] // Exact on purpose: only a cylinder whose radius term vanishes qualifies.
    pub fn level_cylinder(&self, ray: &RayRef) -> Option<usize> {
        if ray.axis == Axis::Z {
            return None;
        }
        let (PreparedShape::Revolved { frusta, tip, inverse: None }
        | PreparedShape::Swept { frusta, tip, .. }) = &self.shape
        else {
            return None;
        };
        // The same height and slab comparisons as `frustum_ranges` and `swept_frustum_ranges` for `u.z = 0`.
        let z = ray.origin.z - tip.z;
        let mut holder = None;
        for (index, frustum) in frusta.iter().enumerate() {
            if z < frustum.f.h0 || z > frustum.f.h1 {
                continue;
            }
            if holder.is_some() || frustum.k != 0.0 {
                return None;
            }
            holder = Some(index);
        }
        holder
    }

    /// The lateral footprint of a vertical body on a Z ray: every Z ray whose `(x, y)` lies outside it, by more
    /// than `pad` mm, meets the body nowhere, so callers may skip its ray math. `None` for tilted or boxed bodies.
    /// A vertical solid of revolution, or a vertical one translated horizontally (`swept`), covers a disc or a
    /// stadium of its largest radius.
    #[must_use]
    pub fn z_footprint(&self, pad: f64) -> Option<ZFootprint> {
        let (frusta, tip, delta) = match &self.shape {
            PreparedShape::Revolved { frusta, tip, inverse: None } => (frusta, tip, DVec2::ZERO),
            PreparedShape::Swept { frusta, tip, delta } => (frusta, tip, DVec2::new(delta.x, delta.y)),
            _ => return None,
        };
        let radius = frusta.iter().fold(0.0_f64, |m, f| m.max(f.f.r0).max(f.f.r1)) + pad;
        let length2 = delta.length_squared();
        Some(ZFootprint {
            from: DVec2::new(tip.x, tip.y),
            delta,
            inverse_length2: if length2 > 0.0 { 1.0 / length2 } else { 0.0 },
            reach2: radius * radius,
        })
    }

    /// Pushes the sorted, disjoint ray-coordinate ranges (mm from the lattice origin along the ray) where
    /// `ray` is inside the body, snapped to `q`; ranges shorter than `MIN_INTERVAL_MM` are dropped.
    pub fn ray_ranges(&self, ray: &RayRef, q: f64, out: &mut Ranges) {
        self.line_ranges(ray.origin, ray.axis.unit(), ray.span, out);
        for range in out.iter_mut() {
            *range = (snap(range.0, q), snap(range.1, q));
        }
        out.retain(|r| r.1 - r.0 >= f64::from(crate::types::MIN_INTERVAL_MM));
    }

    /// Intersections of this body with a finite line along a unit direction, without lattice snapping.
    pub fn line_ranges(&self, origin: DVec3, dir: DVec3, (lo, hi): (f64, f64), out: &mut Ranges) {
        out.clear();
        match &self.shape {
            PreparedShape::Revolved { frusta, tip, inverse } => {
                // Body space: tool axis along +Z, tip at the origin. A vertical tool needs no rotation.
                let (a, u) = match inverse {
                    None => (origin - *tip, dir),
                    Some(inverse) => (*inverse * (origin - *tip), *inverse * dir),
                };
                for frustum in frusta {
                    frustum_ranges(frustum, a, u, lo, hi, out);
                }
            }
            PreparedShape::Swept { frusta, tip, delta } => {
                let a = origin - *tip;
                if *delta == DVec3::ZERO || (dir.x == 0.0 && dir.y == 0.0) {
                    // Along the axis: the closest pose on the path holds every height of the ray at once.
                    let length2 = delta.x * delta.x + delta.y * delta.y;
                    let t = if length2 > 0.0 {
                        ((a.x * delta.x + a.y * delta.y) / length2).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let a = a - *delta * t;
                    for frustum in frusta {
                        frustum_ranges(frustum, a, dir, lo, hi, out);
                    }
                } else if dir.z == 0.0 {
                    for frustum in frusta {
                        swept_frustum_ranges(frustum, a, dir, *delta, (lo, hi), out);
                    }
                } else {
                    let axis = delta.normalize();
                    let length = delta.length();
                    let offset = a.dot(axis);
                    let rate = dir.dot(axis);
                    // In each part, the nearest milling pose is either an endpoint or the
                    // orthogonal projection onto the path. Each resulting ray is affine.
                    for (from, to, base, direction) in [
                        (f64::NEG_INFINITY, 0.0, a, dir),
                        (0.0, length, a - axis * offset, dir - axis * rate),
                        (length, f64::INFINITY, a - *delta, dir),
                    ] {
                        if let Some((entry, exit)) = clip_line((lo, hi), offset, rate, (from, to)) {
                            for frustum in frusta {
                                frustum_ranges(frustum, base, direction, entry, exit, out);
                            }
                        }
                    }
                }
            }
            PreparedShape::Box { centre, inverse, half } => {
                let a = *inverse * (origin - *centre);
                let u = *inverse * dir;
                let (mut from, mut to) = (lo, hi);
                for i in 0..3 {
                    let (ai, ui, h) = (a.to_array()[i], u.to_array()[i], half.to_array()[i]);
                    if ui.abs() < 1e-12 {
                        if ai.abs() > h {
                            return;
                        }
                        continue;
                    }
                    let (s0, s1) = ((-h - ai) / ui, (h - ai) / ui);
                    from = from.max(s0.min(s1));
                    to = to.min(s0.max(s1));
                }
                if from <= to {
                    out.push((from, to));
                }
            }
        }
        merge_ranges(out);
    }
}

/// Pushes the ranges where `ray` is inside `body` at `pose` (see `PreparedBody::ray_ranges`).
pub fn body_ray_intervals(
    body: &StampBody,
    pose: &BodyPose,
    ray: &RayRef,
    cutting_only: bool,
    q: f64,
    out: &mut Ranges,
) {
    PreparedBody::new(body, pose, cutting_only).ray_ranges(ray, q, out);
}

/// Whether `point` is inside `body` at `pose`, evaluated directly from the profile function (independent of
/// the frustum quadratics; used by the reference oracle).
#[must_use]
pub fn point_in_body(body: &StampBody, pose: &BodyPose, point: DVec3, cutting_only: bool) -> bool {
    match body {
        StampBody::Revolved { profile, scale } => {
            let local = point - pose.tip;
            let h = local.dot(pose.axis);
            let limit = if cutting_only { profile.cutting_length_mm } else { profile.total_length_mm };
            if h < 0.0 || h > limit {
                return false;
            }
            let radial = (local - pose.axis * h).length();
            radial <= profile.radius_at(h) * f64::from(*scale)
        }
        StampBody::OrientedBox { half_extents } => {
            let local = box_rotation(pose).inverse() * (point - pose.tip);
            local.abs().cmple(*half_extents).all()
        }
    }
}
