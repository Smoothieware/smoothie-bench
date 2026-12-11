//! Analytic primitives for stock histories that can be represented as disjoint boxes or a cylinder.
use super::geometry::Primitive;
use super::target::Target;
use bench_types::Isometry3;
use bench_workpiece::ops::{EditOp, InitialShape};
use bench_workpiece::triangle_mesh::TriangleMesh;
use bench_workpiece::types::{Aabb, MaterialId};
use bench_workpiece::TriDexelWorkpiece;
use glam::{DQuat, DVec3};

#[derive(Clone, Copy)]
struct SolidBox {
    bounds: Aabb,
    material: MaterialId,
}

const MAX_PIECES: usize = 4096;

/// Acceleration for the initial mesh, regenerated only when stock geometry changes.
#[derive(Default)]
pub(in crate::run) struct StockProbeMesh {
    revision: Option<(u32, usize)>,
    mesh: Option<(TriangleMesh, DVec3, MaterialId)>,
}

impl StockProbeMesh {
    pub(super) fn refresh(&mut self, revision: (u32, usize), stock: Option<&TriDexelWorkpiece>) {
        if self.revision == Some(revision) {
            return;
        }
        self.revision = Some(revision);
        self.mesh = stock.filter(|stock| stock.has_oracle_history()).and_then(|stock| {
            let dims = stock.dims();
            let log = stock.op_log();
            let latest = (log.len() as u64).checked_sub(1)?;
            if latest != log.last_reset_at_or_before(latest) {
                return None;
            }
            let op = log.op(latest)?;
            let (mesh, origin, material) = match op.as_ref() {
                EditOp::Reset { shape: InitialShape::Mesh { mesh, material } } => {
                    (mesh, dims.origin, *material)
                }
                EditOp::Reset { shape: InitialShape::PlacedMesh { mesh, origin, material } } => {
                    (mesh, *origin, *material)
                }
                _ => return None,
            };
            let max = origin + DVec3::from_array(mesh.size_mm());
            if origin.cmplt(dims.origin).any() || max.cmpgt(dims.origin + dims.extent).any() {
                return None;
            }
            Some((TriangleMesh::new(mesh.data())?, origin, material))
        });
    }

    pub(super) fn target(&self, stock_origin: DVec3) -> Option<(Target<'_>, MaterialId)> {
        let (mesh, offset, material) = self.mesh.as_ref()?;
        let pose = Isometry3 { translation: stock_origin + *offset, rotation: DQuat::IDENTITY };
        Some((Target::mesh(mesh, pose), *material))
    }
}

/// Returns disjoint analytic solids for the part of a stock history relevant to the sweep.
/// Shapes outside this representation use the ray oracle.
pub(super) fn for_sweep(
    stock: &TriDexelWorkpiece,
    origin: DVec3,
    start: DVec3,
    end: DVec3,
    radius: f64,
) -> Option<Vec<(Target<'static>, MaterialId)>> {
    if !stock.has_oracle_history() {
        return None;
    }
    let padding = DVec3::splat(radius);
    let window = Aabb { min: start.min(end) - origin - padding, max: start.max(end) - origin + padding };
    let dims = stock.dims();
    let lattice = Aabb { min: dims.origin, max: dims.origin + dims.extent };
    let log = stock.op_log();
    let last = (log.len() as u64).checked_sub(1)?;
    let reset = log.last_reset_at_or_before(last);
    let initial = log.op(reset)?;
    let EditOp::Reset { shape } = initial.as_ref() else { return None };
    let mut boxes = Vec::new();
    match shape {
        InitialShape::Empty => {}
        InitialShape::Block { material } => boxes.push(SolidBox { bounds: lattice, material: *material }),
        InitialShape::BlockWithOffset { min, max, material } => {
            if let Some(bounds) = intersection(Aabb { min: *min, max: *max }, lattice) {
                boxes.push(SolidBox { bounds, material: *material });
            }
        }
        InitialShape::Cylinder { axis, center, radius, length, material } if reset == last => {
            let mut half = DVec3::splat(*radius);
            half[axis.component()] = *length * 0.5;
            if (*center - half).cmplt(lattice.min).any() || (*center + half).cmpgt(lattice.max).any() {
                return None;
            }
            let pose = Isometry3 {
                translation: *center + origin,
                rotation: DQuat::from_rotation_arc(DVec3::Z, axis.unit()),
            };
            let primitive = Primitive::Cylinder { radius: *radius, half_height: *length * 0.5 };
            return Some(vec![(Target::primitive(primitive, pose), *material)]);
        }
        _ => return None,
    }
    for index in reset + 1..=last {
        match log.op(index)?.as_ref() {
            EditOp::SubtractBox { min, max } => cut(&mut boxes, Aabb { min: *min, max: *max }, window)?,
            EditOp::SubtractBoxes { boxes: cuts } => {
                for &bounds in cuts {
                    cut(&mut boxes, bounds, window)?;
                }
            }
            EditOp::AddBox { min, max, material, .. } => {
                if let Some(bounds) = intersection(Aabb { min: *min, max: *max }, lattice) {
                    cut(&mut boxes, bounds, window)?;
                    if overlaps(bounds, window) {
                        boxes.push(SolidBox { bounds, material: *material });
                        if boxes.len() > MAX_PIECES {
                            return None;
                        }
                    }
                }
            }
            _ => return None,
        }
    }
    Some(
        boxes
            .into_iter()
            .filter(|part| overlaps(part.bounds, window))
            .map(|part| {
                let Aabb { min, max } = part.bounds;
                let pose = Isometry3 { translation: (min + max) * 0.5 + origin, rotation: DQuat::IDENTITY };
                (Target::primitive(Primitive::Box((max - min) * 0.5), pose), part.material)
            })
            .collect(),
    )
}

fn overlaps(a: Aabb, b: Aabb) -> bool {
    a.min.cmple(b.max).all() && b.min.cmple(a.max).all()
}

fn intersection(a: Aabb, b: Aabb) -> Option<Aabb> {
    let bounds = Aabb { min: a.min.max(b.min), max: a.max.min(b.max) };
    bounds.min.cmplt(bounds.max).all().then_some(bounds)
}

fn cut(parts: &mut Vec<SolidBox>, cut: Aabb, window: Aabb) -> Option<()> {
    if !overlaps(cut, window) {
        return Some(());
    }
    for part in std::mem::take(parts) {
        let Some(overlap) = intersection(part.bounds, cut) else {
            parts.push(part);
            if parts.len() > MAX_PIECES {
                return None;
            }
            continue;
        };
        let mut remainder = part.bounds;
        // Each split keeps the two outer slabs and reduces the middle to the intersection.
        for axis in 0..3 {
            let mut low = remainder;
            low.max[axis] = overlap.min[axis];
            let mut high = remainder;
            high.min[axis] = overlap.max[axis];
            for bounds in [low, high] {
                if bounds.min.cmplt(bounds.max).all() && overlaps(bounds, window) {
                    parts.push(SolidBox { bounds, ..part });
                }
            }
            remainder.min[axis] = overlap.min[axis];
            remainder.max[axis] = overlap.max[axis];
        }
        if parts.len() > MAX_PIECES {
            return None;
        }
    }
    Some(())
}
