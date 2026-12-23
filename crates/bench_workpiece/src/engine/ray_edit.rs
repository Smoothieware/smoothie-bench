//! The per-ray core of every edit: the initial shape of one ray and one op applied to one ray, restricted to
//! one cell layer. Tiles and the ray oracle both call these, so they agree by construction (spec 12).
use crate::lattice::LatticeDims;
use crate::ops::{EditOp, InitialShape};
use crate::ray_ops::{add_range, subtract_range, subtract_sorted_into, AddPolicy};
use crate::stamp::{PreparedBody, Ranges, RayRef, StampBody};
use crate::sweep::Pose;
use crate::types::{flags, Axis, Interval, IntervalBuf, MIN_INTERVAL_MM};
use glam::DVec3;

/// One ray restricted to one cell layer.
#[derive(Clone, Copy, Debug)]
pub struct LayerRay {
    /// Ray direction.
    pub axis: Axis,
    /// Lateral `PartFrame` coordinates (first and second plane axis).
    pub lateral: (f64, f64),
    /// Lateral offsets from the lattice origin, mm.
    pub lateral_offset: (f64, f64),
    /// Layer bounds along the ray, mm from the lattice origin.
    pub layer: (f64, f64),
    /// Point at ray coordinate 0.
    pub origin: DVec3,
    /// Snap quantum.
    pub q: f64,
}

impl LayerRay {
    /// Ray `(a, b)` of set `axis` at `level`, layer `w`.
    #[must_use]
    pub fn new(dims: &LatticeDims, axis: Axis, level: i8, a: u32, b: u32, w: i32) -> Self {
        let lateral = dims.ray_position(axis, level, a, b);
        let p = dims.pitch_at(level);
        Self::at_position(dims, axis, lateral, (f64::from(a) * p, f64::from(b) * p), w)
    }

    /// A continuous ray at an explicit part-frame lateral position.
    #[must_use]
    pub(super) fn at_position(
        dims: &LatticeDims,
        axis: Axis,
        lateral: (f64, f64),
        lateral_offset: (f64, f64),
        w: i32,
    ) -> Self {
        let (pa, pb) = axis.plane_axes();
        let mut origin = [0.0; 3];
        origin[axis.component()] = dims.origin_along(axis);
        origin[pa.component()] = lateral.0;
        origin[pb.component()] = lateral.1;
        Self {
            axis,
            lateral,
            lateral_offset,
            layer: dims.layer_bounds(w),
            origin: DVec3::from_array(origin),
            // Level invariant (plan 12 AR-02): the snap quantum and the half-open shift are those of level 0,
            // so a ray shared by two levels gets bit-identical intervals at both.
            q: dims.pitch / 4096.0,
        }
    }

    /// The ray as a stamp-query ray over its layer. The query ray sits `q / 16` past the lattice ray on both
    /// plane axes, which makes every stamp footprint half-open laterally (`[min, max)`, like the box ops): a
    /// ray exactly on a lattice-aligned wall belongs to one side only, instead of both (a closed body would
    /// remove `p / 2` too much per aligned wall).
    #[must_use]
    pub fn ray_ref(&self) -> RayRef {
        let (pa, pb) = self.axis.plane_axes();
        let shift = (pa.unit() + pb.unit()) * (self.q / 16.0);
        RayRef { axis: self.axis, origin: self.origin + shift, span: self.layer }
    }

    /// Clips `[lo, hi]` (mm from the lattice origin) to the layer, in `f32`; `None` when too short.
    #[must_use]
    pub fn clip(&self, lo: f64, hi: f64) -> Option<(f32, f32)> {
        let a = lo.max(self.layer.0) as f32;
        let b = hi.min(self.layer.1) as f32;
        (b - a >= MIN_INTERVAL_MM).then_some((a, b))
    }

    /// Whether the lateral position lies in the half-open box footprint `[min, max)` on the plane axes.
    #[must_use]
    pub fn laterally_inside(&self, min: DVec3, max: DVec3) -> bool {
        let (pa, pb) = self.axis.plane_axes();
        let inside = |c: f64, lo: f64, hi: f64| c >= lo && c < hi;
        inside(self.lateral.0, pa.coord(min), pa.coord(max))
            && inside(self.lateral.1, pb.coord(min), pb.coord(max))
    }
}

/// The body pose of a cylinder initial shape: a flat-ended solid of revolution from one end face.
pub(super) fn cylinder_body(axis: Axis, center: DVec3, radius: f64, length: f64) -> (StampBody, Pose) {
    let profile = crate::tool_profile::ToolProfile::flat(2.0 * radius, length, 0.0, length);
    let unit = axis.unit();
    (StampBody::revolved(profile), Pose::new(center - unit * (length / 2.0), unit))
}

/// Writes the initial content of `ray` into `out` (cleared first). `FromHeightmap` and `FromWorkpieceFile`
/// are handled before this is called (the engine refuses or imports them).
pub fn initial_ray(dims: &LatticeDims, shape: &InitialShape, ray: &LayerRay, out: &mut IntervalBuf) {
    out.clear();
    let stock = flags::LO_STOCK_FACE | flags::HI_STOCK_FACE;
    let origin = dims.origin;
    let (lo, hi, material) = match shape {
        InitialShape::Block { material } => (origin, origin + dims.extent, material.0),
        InitialShape::BlockWithOffset { min, max, material } => (*min, *max, material.0),
        InitialShape::Cylinder { axis, center, radius, length, material } => {
            let (body, pose) = cylinder_body(*axis, *center, *radius, *length);
            stock_body_ray(&body, &pose, material.0, ray, out);
            return;
        }
        InitialShape::OrientedBody { body, pose, material } => {
            stock_body_ray(body, pose, material.0, ray, out);
            return;
        }
        InitialShape::Mesh { mesh, material } => {
            stock_mesh_ray(mesh, origin, origin, material.0, ray, out);
            return;
        }
        InitialShape::PlacedMesh { mesh, origin: placed, material } => {
            stock_mesh_ray(mesh, *placed, origin, material.0, ray, out);
            return;
        }
        InitialShape::Empty | InitialShape::FromHeightmap { .. } | InitialShape::FromWorkpieceFile { .. } => {
            return
        }
    };
    if !ray.laterally_inside(lo, hi) {
        return;
    }
    let along = dims.origin_along(ray.axis);
    if let Some((a, b)) = ray.clip(ray.axis.coord(lo) - along, ray.axis.coord(hi) - along) {
        out.push(Interval::new(a, b, material, 0, stock));
    }
}

fn stock_body_ray(body: &StampBody, pose: &Pose, material: u8, ray: &LayerRay, out: &mut IntervalBuf) {
    let mut ranges = Ranges::new();
    PreparedBody::new(body, &pose.body(), false).ray_ranges(&ray.ray_ref(), ray.q, &mut ranges);
    for (a, b) in ranges {
        if let Some((a, b)) = ray.clip(a, b) {
            out.push(Interval::new(a, b, material, 0, flags::LO_STOCK_FACE | flags::HI_STOCK_FACE));
        }
    }
}

fn stock_mesh_ray(
    mesh: &crate::mesh::StockMesh,
    mesh_origin: DVec3,
    lattice_origin: DVec3,
    material: u8,
    ray: &LayerRay,
    out: &mut IntervalBuf,
) {
    // The same half-open lateral shift as stamp queries.
    let at = ray.ray_ref().origin - mesh_origin;
    let along = ray.axis.component();
    let (pa, pb) = ((along + 1) % 3, (along + 2) % 3);
    let offset = (mesh_origin - lattice_origin)[along];
    let mut ranges = Vec::new();
    mesh.ray_ranges(along, at[pa], at[pb], &mut ranges);
    for (a, b) in ranges {
        if let Some((a, b)) = ray.clip(a + offset, b + offset) {
            out.push(Interval::new(a, b, material, 0, flags::LO_STOCK_FACE | flags::HI_STOCK_FACE));
        }
    }
}

/// Applies a box op to one ray. Returns whether the ray changed.
pub fn box_ray(
    dims: &LatticeDims,
    ray: &LayerRay,
    min: DVec3,
    max: DVec3,
    add: Option<(u8, u8)>,
    buf: &mut IntervalBuf,
) -> bool {
    if !ray.laterally_inside(min, max) {
        return false;
    }
    let along = dims.origin_along(ray.axis);
    let Some((a, b)) = ray.clip(ray.axis.coord(min) - along, ray.axis.coord(max) - along) else {
        return false;
    };
    let before = buf.clone();
    match add {
        None => subtract_range(buf, a, b),
        Some((material, tag)) => add_range(buf, a, b, material, tag, 0, AddPolicy::Overwrite),
    }
    !same(&before, buf)
}

/// What a stamp does to a ray.
#[derive(Clone, Copy, Debug)]
pub enum StampAction {
    /// Remove (flutes only).
    Subtract,
    /// Add with material, tag, flags and policy.
    Add(u8, u8, u8, AddPolicy),
}

/// Applies one prepared stamp to one ray; `ranges` is scratch. Returns whether the ray changed.
pub fn stamp_ray(
    prepared: &PreparedBody,
    ray: &LayerRay,
    action: StampAction,
    ranges: &mut Ranges,
    buf: &mut IntervalBuf,
) -> bool {
    prepared.ray_ranges(&ray.ray_ref(), ray.q, ranges);
    apply_ranges(ray, action, ranges, buf)
}

/// `stamp_ray` on the ray `current`, written to `buf` only when it changes (`buf` is unspecified otherwise).
/// A subtraction that misses the ray's material, the common case when consecutive stamps of a sweep overlap,
/// costs no copy. Same result as copying `current` into `buf` and calling `stamp_ray`.
pub fn stamp_ray_from(
    prepared: &PreparedBody,
    ray: &LayerRay,
    action: StampAction,
    ranges: &mut Ranges,
    current: &[Interval],
    buf: &mut IntervalBuf,
) -> bool {
    prepared.ray_ranges(&ray.ray_ref(), ray.q, ranges);
    edit_from_ranges(ray, action, ranges, current, buf)
}

/// The second half of `stamp_ray_from`: applies stamp `ranges` already computed for `ray` to `current`,
/// written to `buf` only when the ray changes. Returns whether it changed.
pub fn edit_from_ranges(
    ray: &LayerRay,
    action: StampAction,
    ranges: &Ranges,
    current: &[Interval],
    buf: &mut IntervalBuf,
) -> bool {
    if ranges.is_empty() {
        return false;
    }
    if matches!(action, StampAction::Subtract) {
        // One pass over the clipped ranges (`subtract_sorted_into`), the same result as `apply_ranges`.
        if let [(lo, hi)] = ranges.as_slice() {
            // The common case of one range: no collection and no sort.
            let Some((a, b)) = ray.clip(*lo, *hi) else { return false };
            // A miss leaves the caller's scratch buffer unused.
            if let [iv] = current {
                if iv.hi <= a || iv.lo >= b {
                    return false;
                }
            }
            return subtract_sorted_into(current, &[(a, b)], buf);
        }
        let mut cuts: smallvec::SmallVec<[(f32, f32); 4]> =
            ranges.iter().filter_map(|&(lo, hi)| ray.clip(lo, hi)).collect();
        if cuts.len() > 1 {
            cuts.sort_by(|x, y| x.0.total_cmp(&y.0));
        }
        return subtract_sorted_into(current, &cuts, buf);
    }
    buf.clear();
    buf.extend_from_slice(current);
    // For a single deposit the input is already the complete before-image.
    // Multiple ranges still track changes at each step in apply_ranges.
    if let (StampAction::Add(material, tag, fl, policy), [(lo, hi)]) = (action, ranges.as_slice()) {
        let Some((a, b)) = ray.clip(*lo, *hi) else { return false };
        add_range(buf, a, b, material, tag, fl, policy);
        return !same(current, buf);
    }
    apply_ranges(ray, action, ranges, buf)
}

/// Applies stamp ranges (from `PreparedBody::ray_ranges`) to `buf`. Returns whether the ray changed.
pub(super) fn apply_ranges(ray: &LayerRay, action: StampAction, ranges: &Ranges, buf: &mut IntervalBuf) -> bool {
    if ranges.is_empty() {
        return false;
    }
    let mut changed = false;
    for &(lo, hi) in ranges {
        let Some((a, b)) = ray.clip(lo, hi) else { continue };
        match action {
            StampAction::Subtract => {
                if buf.iter().any(|iv| iv.lo < b && iv.hi > a) {
                    subtract_range(buf, a, b);
                    changed = true;
                }
            }
            StampAction::Add(material, tag, fl, policy) => {
                let before = buf.len();
                let snapshot: IntervalBuf = buf.clone();
                add_range(buf, a, b, material, tag, fl, policy);
                changed |= buf.len() != before || !same(&snapshot, buf);
            }
        }
    }
    changed
}

/// Bitwise equality of two rays.
#[must_use]
pub fn same(a: &[Interval], b: &[Interval]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.bits_eq(y))
}

/// The tag stamp of a sweep op, or `None` for ops that are not sweeps.
#[must_use]
pub fn sweep_action(op: &EditOp) -> Option<StampAction> {
    match op {
        EditOp::Subtract { .. } => Some(StampAction::Subtract),
        EditOp::Add { sweep, params } => Some(StampAction::Add(
            params.material.0,
            sweep.tag.0,
            params.flags | flags::DEPOSITED,
            params.policy,
        )),
        _ => None,
    }
}
