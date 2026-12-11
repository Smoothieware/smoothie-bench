//! Boolean membership and geometric bounds for the stock operations at a continuous query.
use super::{ball_path::BallPath, ray_edit::cylinder_body, TriDexelWorkpiece};
use crate::error::WorkpieceError;
use crate::mesh::StockMesh;
use crate::ops::{EditOp, InitialShape};
use crate::ray_ops::AddPolicy;
use crate::stamp::{ConvexStamp, PreparedBody};
use crate::sweep::{plan_substeps, sweep_items};
use crate::triangle_mesh::{closest_on_triangle, Triangle};
use crate::types::{Aabb, MaterialId};
use glam::DVec3;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone)]
enum Solid {
    Convex(ConvexStamp),
    Mesh(StockMesh, DVec3),
}

impl Solid {
    fn project(&self, point: DVec3) -> (f64, DVec3) {
        match self {
            Self::Convex(solid) => solid.project(point),
            Self::Mesh(mesh, offset) => {
                let local = point - *offset;
                let Some(index) = mesh.collision_mesh() else { return (f64::INFINITY, point) };
                let nearest = index.nearest_surface(local);
                let distance = local.distance(nearest);
                let mut ranges = Vec::new();
                // Use the stock oracle's winding, rather than even/odd parity, for overlapping shells.
                mesh.ray_ranges(0, local.y, local.z, &mut ranges);
                let inside = ranges.iter().any(|&(lo, hi)| (lo..=hi).contains(&local.x));
                (if inside { -distance } else { distance }, nearest + *offset)
            }
        }
    }

    fn first(&self, path: BallPath) -> Option<f64> {
        match self {
            Self::Convex(solid) => path.first_convex(|point| solid.project(point).0),
            Self::Mesh(mesh, offset) => {
                if self.project(path.start).0 <= path.radius {
                    return Some(0.0);
                }
                mesh.collision_mesh()?
                    .ball_hit(path.start - *offset, path.direction * path.length, path.radius)
                    .map(|t| t * path.length)
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Boundary<'a> {
    Solid(&'a Solid),
    Facet(Triangle),
}

impl Boundary<'_> {
    fn project(self, point: DVec3) -> (f64, DVec3) {
        match self {
            Self::Solid(solid) => solid.project(point),
            Self::Facet(triangle) => {
                let nearest = closest_on_triangle(point, triangle);
                (point.distance(nearest), nearest)
            }
        }
    }
    fn plane(self, near: DVec3) -> Option<(DVec3, f64)> {
        let (normal, point) = match self {
            Self::Facet([a, b, c]) => ((b - a).cross(c - a).try_normalize()?, a),
            Self::Solid(Solid::Convex(ConvexStamp::Box { centre, inverse, half })) => {
                let local = *inverse * (near - *centre);
                let offset = local.abs() - *half;
                let side = (0..3).max_by(|&a, &b| offset[a].total_cmp(&offset[b]))?;
                let mut unit = DVec3::ZERO;
                unit[side] = 1.0;
                let normal = inverse.conjugate() * unit;
                (normal, *centre + normal * half[side].copysign(local[side]))
            }
            Self::Solid(_) => return None,
        };
        Some((normal, normal.dot(point)))
    }
}

#[derive(Clone, Copy)]
enum Edit {
    Add(MaterialId, AddPolicy),
    Cut,
}

struct Piece {
    solid: Solid,
    edit: Edit,
    /// Contains the whole piece; lets queries skip pieces that cannot matter near a point.
    sphere: (DVec3, f64),
    /// An axis-aligned box that contains the whole piece (infinite for a mesh).
    bounds: (DVec3, DVec3),
    /// False once a later cut of the identical region replaced the piece (dropped when `prepare` ends).
    live: bool,
}

impl Piece {
    /// Whether the piece may be within `margin` of `point`. A piece for which this is false has a signed
    /// distance above `margin` there.
    fn near(&self, point: DVec3, margin: f64) -> bool {
        self.sphere.0.distance(point) - self.sphere.1 <= margin + 1e-9
    }

    /// `near`, also requiring the point to be within `margin` of the piece's bounding box. A piece for which
    /// this is false has a signed distance above `margin` at `point` too, so it can neither decide the
    /// outcome nor matter to a caller that ignores pieces beyond `margin`.
    fn near_tail(&self, point: DVec3, margin: f64) -> bool {
        if !self.near(point, margin) {
            return false;
        }
        let gap = (self.bounds.0 - point).max(point - self.bounds.1).max(DVec3::ZERO);
        let reach = margin + 1e-9 + 1e-7;
        gap.length_squared() <= reach * reach
    }
}

const AIR: u8 = 1;
const ACCEPTED: u8 = 2;
const REJECTED: u8 = 4;

pub(super) struct History {
    pieces: Vec<Piece>,
    /// Convex pieces by `ConvexStamp::identity_key`, as indexes into `pieces` (only while preparing).
    same: HashMap<u64, Vec<usize>>,
    lattice: ConvexStamp,
    pub bounds: Aabb,
}

impl History {
    pub fn prepare(stock: &TriDexelWorkpiece, query: Aabb) -> Result<Self, WorkpieceError> {
        if !stock.has_oracle_history() {
            return Err(WorkpieceError::LogTruncated("stock has no reconstructible edit history".into()));
        }
        let dims = stock.dims();
        let bounds = Aabb { min: dims.origin, max: dims.origin + dims.extent };
        let mut history = Self { pieces: Vec::new(), same: HashMap::new(), lattice: ConvexStamp::axis_box(bounds), bounds };
        let ops = stock.op_log();
        let last = (ops.len() as u64).saturating_sub(1);
        let reset = ops.last_reset_at_or_before(last);
        if ops.truncated_before().is_some_and(|before| reset < before) {
            return Err(WorkpieceError::LogTruncated(format!("op {reset} was dropped from the op log")));
        }
        // Runs of collinear subtractions of one body are one convex piece per item instead of one per segment.
        let mut held: Option<(Arc<EditOp>, u32)> = None;
        for logged in ops.range(reset, last) {
            if logged.bbox.is_some_and(|bounds| !bounds.intersects(&query)) {
                continue;
            }
            if let Some((op, count)) = held.take() {
                if count < super::screening::MERGE_MAX {
                    if let Some(merged) = super::screening::merge_collinear(&op, &logged.op) {
                        held = Some((Arc::new(merged), count + 1));
                        continue;
                    }
                }
                history.push_op(&op, dims, &query)?;
            }
            if matches!(*logged.op, EditOp::Subtract { .. }) {
                held = Some((logged.op, 1));
            } else {
                history.push_op(&logged.op, dims, &query)?;
            }
        }
        if let Some((op, _)) = held {
            history.push_op(&op, dims, &query)?;
        }
        history.pieces.retain(|piece| piece.live);
        history.same = HashMap::new();
        if history.pieces.len() > 16_384 {
            return Err(WorkpieceError::ProbeQueryInvalid(
                "ball sweep spans too many edit components".into(),
            ));
        }
        Ok(history)
    }

    /// Adds the pieces of one logged op.
    fn push_op(&mut self, op: &EditOp, dims: &crate::lattice::LatticeDims,
        query: &Aabb,
    ) -> Result<(), WorkpieceError> {
        match op {
            EditOp::Reset { shape } => self.reset(shape, dims.origin),
            EditOp::SubtractBox { min, max } => {
                self.push_box(Aabb { min: *min, max: *max }, Edit::Cut);
            }
            EditOp::SubtractBoxes { boxes } => {
                for &bounds in boxes.iter().filter(|bounds| bounds.intersects(query)) {
                    self.push_box(bounds, Edit::Cut);
                }
            }
            EditOp::AddBox { min, max, material, .. } => {
                self
                    .push_box(Aabb { min: *min, max: *max }, Edit::Add(*material, AddPolicy::Overwrite));
            }
            EditOp::Subtract { sweep } | EditOp::Add { sweep, .. } => {
                let edit = match op {
                    EditOp::Add { params, .. } => Edit::Add(params.material, params.policy),
                    _ => Edit::Cut,
                };
                let path = &sweep.path;
                let plan = plan_substeps(
                    &path.start,
                    &path.end,
                    path.max_substep_mm,
                    dims.pitch,
                    sweep.body.bounding_radius(),
                )?;
                let cutting = matches!(edit, Edit::Cut);
                for (body, bounds) in sweep_items(&sweep.body, &path.start, &path.end, &plan, cutting) {
                    if bounds.intersects(query) {
                        self.push_body(&body, edit);
                    }
                }
            }
            EditOp::Refixture { .. } | EditOp::LayerOp { .. } | EditOp::DeleteConnectedBody { .. } => {}
        }
        Ok(())
    }

    /// The pieces near `point` that can still change the outcome, with their distances, in history order.
    /// A deep cut or overwriting addition fixes the outcome whatever came before it, so the scan runs
    /// newest first and stops at the first one. Pieces farther than `ignore_beyond` are skipped. `subset`
    /// (ascending piece indexes from `candidates`) limits the scan to pieces that can be near.
    fn deciding_tail(
        &self,
        subset: Option<&[u32]>,
        point: DVec3,
        margin: f64,
        ignore_beyond: f64,
    ) -> Vec<(&Piece, f64)> {
        let mut tail: Vec<(&Piece, f64)> = Vec::new();
        let mut visit = |index: usize| -> bool {
            let piece = &self.pieces[index];
            if !piece.near_tail(point, margin) {
                return false;
            }
            let distance = piece.solid.project(point).0;
            if distance > ignore_beyond {
                return false;
            }
            let decides = distance < -margin && matches!(piece.edit, Edit::Cut | Edit::Add(_, AddPolicy::Overwrite));
            tail.push((piece, distance));
            decides
        };
        match subset {
            Some(indexes) => {
                for &index in indexes.iter().rev() {
                    if visit(index as usize) {
                        break;
                    }
                }
            }
            None => {
                for index in (0..self.pieces.len()).rev() {
                    if visit(index) {
                        break;
                    }
                }
            }
        }
        tail.reverse();
        tail
    }

    /// Indexes (ascending) of the pieces that can be near `point` within `margin`.
    fn candidates(&self, point: DVec3, margin: f64) -> Vec<u32> {
        (0..self.pieces.len() as u32).filter(|&i| self.pieces[i as usize].near_tail(point, margin)).collect()
    }

    fn reset(&mut self, shape: &InitialShape, origin: DVec3) {
        let addition = |id| Edit::Add(id, AddPolicy::Overwrite);
        match shape {
            InitialShape::Block { material } => self.push_box(self.bounds, addition(*material)),
            InitialShape::BlockWithOffset { min, max, material } => {
                self.push_box(Aabb { min: *min, max: *max }, addition(*material));
            }
            InitialShape::Cylinder { axis, center, radius, length, material } => {
                let (body, pose) = cylinder_body(*axis, *center, *radius, *length);
                self.push_body(&PreparedBody::new(&body, &pose.body(), false), addition(*material));
            }
            InitialShape::OrientedBody { body, pose, material } => {
                self.push_body(&PreparedBody::new(body, &pose.body(), false), addition(*material));
            }
            InitialShape::Mesh { mesh, material } => {
                self.pieces.push(Piece {
                    solid: Solid::Mesh(mesh.clone(), origin),
                    edit: addition(*material),
                    sphere: (DVec3::ZERO, f64::INFINITY),
                    bounds: (DVec3::splat(f64::NEG_INFINITY), DVec3::splat(f64::INFINITY)),
                    live: true,
                });
            }
            InitialShape::PlacedMesh { mesh, origin, material } => {
                self.pieces.push(Piece {
                    solid: Solid::Mesh(mesh.clone(), *origin),
                    edit: addition(*material),
                    sphere: (DVec3::ZERO, f64::INFINITY),
                    bounds: (DVec3::splat(f64::NEG_INFINITY), DVec3::splat(f64::INFINITY)),
                    live: true,
                });
            }
            InitialShape::Empty
            | InitialShape::FromHeightmap { .. }
            | InitialShape::FromWorkpieceFile { .. } => {}
        }
    }

    fn push_box(&mut self, bounds: Aabb, edit: Edit) {
        self.push(ConvexStamp::axis_box(bounds), edit);
    }

    fn push_body(&mut self, body: &PreparedBody, edit: Edit) {
        body.convex_components(|solid| self.push(solid, edit));
    }

    fn push(&mut self, solid: ConvexStamp, edit: Edit) {
        // Any earlier edit of this identical region is made redundant by a cut. The cut
        // itself must stay: it may also remove parts of intervening or underlying pieces.
        let bucket = self.same.entry(solid.identity_key()).or_default();
        if matches!(edit, Edit::Cut) {
            let pieces = &mut self.pieces;
            bucket.retain(|&index| {
                let same = matches!(pieces[index].solid, Solid::Convex(previous) if previous == solid);
                if same {
                    pieces[index].live = false;
                }
                !same
            });
        }
        bucket.push(self.pieces.len());
        self.pieces.push(Piece {
            solid: Solid::Convex(solid),
            edit,
            sphere: solid.bounding_sphere(),
            bounds: solid.world_bounds(),
            live: true,
        });
    }

    pub fn cell_budget(&self, maximum: usize) -> usize {
        maximum.min(524_288 / self.pieces.len().max(1))
    }

    /// A convex cut containing both endpoint balls also contains their swept capsule.
    pub fn clear_prefix(
        &self,
        path: BallPath,
        end: f64,
        slack: f64,
        accepts: &impl Fn(MaterialId) -> bool,
    ) -> bool {
        let tip = path.point(end);
        let prefix = BallPath { length: end, ..path };
        for piece in self.pieces.iter().rev() {
            if let Edit::Add(id, _) = piece.edit {
                if accepts(id) && piece.solid.first(prefix).is_some() {
                    return false;
                }
            } else if let Solid::Convex(solid) = piece.solid {
                if solid.project(path.start).0 < -path.radius - slack
                    && solid.project(tip).0 < -path.radius - slack
                {
                    return true;
                }
            }
        }
        true
    }

    /// Candidate contact points: the nearest boundary point of every piece, and for a box the point of
    /// each of its six faces nearest to `point`. The face points matter when thin cuts share a floor:
    /// the nearest boundary of each cut is then one of its walls, never the shared floor.
    pub fn boundary_points(&self, point: DVec3, visit: impl FnMut(DVec3)) {
        self.boundary_points_within(point, f64::INFINITY, visit);
    }

    /// As `boundary_points`, but only for pieces that may come within `reach` of `point`; a candidate of
    /// any other piece is farther than `reach` from `point`.
    pub fn boundary_points_within(&self, point: DVec3, reach: f64, mut visit: impl FnMut(DVec3)) {
        visit(self.lattice.project(point).1);
        for piece in self.pieces.iter().filter(|piece| piece.near(point, reach)) {
            visit(piece.solid.project(point).1);
            if let Solid::Convex(ConvexStamp::Box { centre, inverse, half }) = &piece.solid {
                let local = *inverse * (point - *centre);
                for side in 0..3 {
                    for sign in [-1.0, 1.0] {
                        let mut face = local.clamp(-*half, *half);
                        face[side] = half[side].copysign(sign);
                        visit(*centre + inverse.conjugate() * face);
                    }
                }
            }
        }
    }

    pub fn entries(&self, path: BallPath, accepts: &impl Fn(MaterialId) -> bool) -> Vec<(f64, DVec3)> {
        self.pieces
            .iter()
            .filter_map(|piece| {
                if !matches!(piece.edit, Edit::Add(id, _) if accepts(id)) {
                    return None;
                }
                let at = piece.solid.first(path)?;
                let centre = path.point(at);
                let (distance, nearest) = piece.solid.project(centre);
                Some((at, if distance < 0.0 { centre } else { nearest }))
            })
            .collect()
    }

    /// Seek intersections of locally active surfaces. These points can witness a grazing
    /// contact at a cut rim, but are never used to conclude a cell is empty.
    pub fn seam_points(
        &self,
        point: DVec3,
        centre: DVec3,
        diagonal: f64,
        slack: f64,
        mut visit: impl FnMut(DVec3),
    ) {
        let lattice = Solid::Convex(self.lattice);
        let mut boundaries = Vec::new();
        for solid in self.pieces.iter().map(|piece| &piece.solid).chain(std::iter::once(&lattice)) {
            match solid {
                Solid::Convex(_) => {
                    let gap = solid.project(centre).0.abs();
                    if gap <= diagonal {
                        boundaries.push((gap, Boundary::Solid(solid)));
                    }
                }
                Solid::Mesh(mesh, offset) => {
                    let Some(index) = mesh.collision_mesh() else { continue };
                    // Keep facet identity during the projection. A closest-mesh query
                    // can jump between adjacent triangles and miss their intersection.
                    index.facets_near(centre - *offset, diagonal, |triangle, distance_squared| {
                        boundaries.push((
                            distance_squared.sqrt(),
                            Boundary::Facet(triangle.map(|vertex| vertex + *offset)),
                        ));
                    });
                }
            }
        }
        boundaries.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Coplanar facets from a dense triangulation share the same constraint.
        // Give other surfaces a chance to contribute even where one face has many triangles.
        let mut features = Vec::new();
        for (_, boundary) in boundaries {
            let plane = boundary.plane(centre);
            if matches!(boundary, Boundary::Facet(_)) {
                visit(boundary.project(point).1);
                if let Some((normal, height)) = plane {
                    if features.iter().any(|&(_, other): &(Boundary<'_>, Option<(DVec3, f64)>)| {
                        other.is_some_and(|(axis, level)| {
                            let sign = axis.dot(normal).signum();
                            (normal - sign * axis).length_squared() <= 1e-24
                                && (height - sign * level).abs() <= slack
                        })
                    }) {
                        continue;
                    }
                }
            }
            features.push((boundary, plane));
            if features.len() == 10 {
                break;
            }
        }
        let mut reconcile = |surfaces: &[(Boundary<'_>, Option<(DVec3, f64)>)]| {
            let planes: Option<Vec<_>> = surfaces.iter().map(|&(_, plane)| plane).collect();
            if let Some(planes) = planes {
                if let Some(candidate) = plane_intersection(point, &planes) {
                    if candidate.distance(centre) <= diagonal * 2.0 {
                        // These are candidates; the complete edit history certifies material.
                        visit(candidate);
                    }
                }
            }
            let mut candidate = point;
            for _ in 0..32 {
                for &(surface, _) in surfaces {
                    candidate = surface.project(candidate).1;
                }
                if surfaces.iter().all(|&(surface, _)| surface.project(candidate).0.abs() <= slack)
                    && candidate.distance(centre) <= diagonal * 2.0
                {
                    visit(candidate);
                    return;
                }
            }
        };
        for (index, &a) in features.iter().enumerate() {
            for (second, &b) in features.iter().enumerate().skip(index + 1) {
                reconcile(&[a, b]);
                for &c in &features[second + 1..] {
                    reconcile(&[a, b, c]);
                }
            }
        }
    }

    /// Check interior material, or a boundary with accepted material immediately adjacent.
    pub fn witness_material(
        &self,
        point: DVec3,
        slack: f64,
        toward_material: DVec3,
        accepts: &impl Fn(MaterialId) -> bool,
    ) -> Option<MaterialId> {
        // Every probe below lies within `step * sqrt(3)` of `point` (`toward_material` has length at most 1),
        // so a piece near one of them within `slack` is near `point` within `slack` plus that distance.
        let step = slack * 4.0;
        if !self.may_accept(point, slack, accepts) {
            return None;
        }
        let accepts = |id: &MaterialId| accepts(*id);
        self.interior(point, slack).filter(accepts).or_else(|| {
            // The probes that follow are many and nearly at the same place: scan the pieces once.
            let reach = slack + step * 1.75 + 1e-8;
            let subset = self.candidates(point, reach);
            std::iter::once(toward_material)
                .chain((-1..=1).flat_map(|x| {
                    (-1..=1).flat_map(move |y| {
                        (-1..=1).map(move |z| DVec3::new(f64::from(x), f64::from(y), f64::from(z)))
                    })
                }))
                .find_map(|direction| {
                    self.interior_in(Some(&subset), point + step * direction, slack).filter(accepts)
                })
        })
    }

    /// Classify all points of a ball with a conservative signed-distance interval around its centre.
    pub fn may_accept(
        &self,
        point: DVec3,
        half_diagonal: f64,
        accepts: &impl Fn(MaterialId) -> bool,
    ) -> bool {
        self.may_accept_in(None, point, half_diagonal, accepts)
    }

    fn may_accept_in(
        &self,
        subset: Option<&[u32]>,
        point: DVec3,
        half_diagonal: f64,
        accepts: &impl Fn(MaterialId) -> bool,
    ) -> bool {
        if self.lattice.project(point).0 > half_diagonal {
            return false;
        }
        let mut possible = AIR;
        for (piece, distance) in self.deciding_tail(subset, point, half_diagonal, half_diagonal) {
            if distance > half_diagonal {
                continue;
            }
            let in_shape = match piece.edit {
                Edit::Cut => AIR,
                Edit::Add(id, policy) => {
                    let fill = if accepts(id) { ACCEPTED } else { REJECTED };
                    match policy {
                        AddPolicy::Overwrite => fill,
                        AddPolicy::KeepExisting => {
                            (possible & !AIR) | if possible & AIR != 0 { fill } else { 0 }
                        }
                    }
                }
            };
            possible = if distance < -half_diagonal { in_shape } else { possible | in_shape };
        }
        possible & ACCEPTED != 0
    }

    /// Returns a material only if the point lies strictly on the material side of every relevant boundary.
    /// Surface candidates are instead affirmed by approaching them from a verified interior point.
    pub fn interior(&self, point: DVec3, slack: f64) -> Option<MaterialId> {
        self.interior_in(None, point, slack)
    }

    fn interior_in(&self, subset: Option<&[u32]>, point: DVec3, slack: f64) -> Option<MaterialId> {
        if self.lattice.project(point).0 >= -slack {
            return None;
        }
        let mut material = None;
        let mut undecided = false;
        for (piece, distance) in self.deciding_tail(subset, point, slack, f64::INFINITY) {
            match piece.edit {
                Edit::Cut if distance < -slack => (material, undecided) = (None, false),
                Edit::Cut if distance <= slack && material.is_some() => undecided = true,
                Edit::Add(id, policy) if distance < -slack => {
                    if policy == AddPolicy::Overwrite || (material.is_none() && !undecided) {
                        (material, undecided) = (Some(id), false);
                    } else if material == Some(id) {
                        undecided = false;
                    }
                }
                Edit::Add(id, policy) if distance <= slack && material != Some(id) => {
                    undecided |= policy == AddPolicy::Overwrite || material.is_none();
                }
                _ => {}
            }
        }
        if undecided {
            None
        } else {
            material
        }
    }
}

/// Project onto the intersection of two planes, or solve the intersection of three.
fn plane_intersection(point: DVec3, planes: &[(DVec3, f64)]) -> Option<DVec3> {
    let &[(a, offset_a), (b, offset_b), ref rest @ ..] = planes else { return None };
    let cross = a.cross(b);
    let length_squared = cross.length_squared();
    if length_squared <= 1e-24 {
        return None;
    }
    let r_a = offset_a - a.dot(point);
    let r_b = offset_b - b.dot(point);
    let shift = (b.cross(cross) * r_a + cross.cross(a) * r_b) / length_squared;
    let mut candidate = point + shift;
    if let Some(&(c, offset_c)) = rest.first() {
        let denominator = cross.dot(c);
        if denominator.abs() <= 1e-12 {
            return None;
        }
        candidate += cross * ((offset_c - c.dot(candidate)) / denominator);
    }
    Some(candidate)
}
