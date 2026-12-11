//! Rebuild a part on another lattice by transforming resolution-independent geometry.
use super::{ray_edit::cylinder_body, TriDexelWorkpiece};
use crate::error::WorkpieceError;
use crate::journal::ChangeSource;
use crate::mesh::{MeshData, StockMesh};
use crate::ops::{AddParams, EditOp, InitialShape, StampSweep, SweepPath, WorkpieceConfig};
use crate::ray_ops::AddPolicy;
use crate::stamp::StampBody;
use crate::sweep::Pose;
use crate::types::{Aabb, Axis, MaterialId, TagId};
use bench_types::SimTime;
use glam::{DAffine3, DMat3, DQuat, DVec3};

/// Result of moving a workpiece onto a different lattice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResampleReport {
    /// Additional geometric error introduced before sampling the new lattice, in mm.
    pub max_deviation_estimate_mm: f64,
    /// Checksum of the resulting workpiece.
    pub new_checksum: u64,
    /// Estimated material volume on the old lattice in mm³.
    pub old_volume_mm3: f64,
    /// Estimated material volume on the new lattice in mm³.
    pub new_volume_mm3: f64,
}

impl TriDexelWorkpiece {
    /// Rebuilds the current part in a new frame or at a new pitch without changing the source.
    /// The affine transform maps source-frame positions to target-frame positions and must be rigid.
    pub fn resample_into(
        &self,
        mut target: WorkpieceConfig,
        transform: DAffine3,
    ) -> Result<(Self, ResampleReport), WorkpieceError> {
        let transform = checked_transform(transform)?;
        let last = (self.ops.len() as u64).saturating_sub(1);
        let reset = self.ops.last_reset_at_or_before(last);
        if !self.has_oracle_history || self.ops.truncated_before().is_some_and(|start| start > reset) {
            let (part, error_bound) =
                self.resample_tiles(target, transform, is_permutation(transform.matrix3))?;
            return Ok(self.resample_result(part, error_bound));
        }
        let Some(EditOp::Reset { shape }) = self.ops.op(reset).as_deref().cloned() else {
            return Err(WorkpieceError::LogTruncated("refixturing reset is unavailable".into()));
        };
        target.initial = self.transform_stock(shape, transform)?;
        let mut result = Self::create(target, self.journal.epoch().saturating_add(1))?;
        result.tags = self.tags.clone();
        for index in reset + 1..=last {
            let logged = self.ops.get(index).ok_or_else(|| {
                WorkpieceError::LogTruncated(format!("refixturing cannot read edit {index}"))
            })?;
            replay_edit(&mut result, &logged.op, SimTime(logged.sim_time_us), transform)?;
        }
        Ok(self.resample_result(result, 0.0))
    }

    fn resample_result(&self, result: Self, max_deviation_estimate_mm: f64) -> (Self, ResampleReport) {
        let report = ResampleReport {
            max_deviation_estimate_mm,
            new_checksum: result.checksum(),
            old_volume_mm3: self.volume().total_mm3,
            new_volume_mm3: result.volume().total_mm3,
        };
        (result, report)
    }

    fn transform_stock(
        &self,
        shape: InitialShape,
        transform: DAffine3,
    ) -> Result<InitialShape, WorkpieceError> {
        match shape {
            InitialShape::Empty => Ok(InitialShape::Empty),
            InitialShape::Block { material } => Ok(transformed_block(
                self.dims.origin,
                self.dims.origin + self.dims.extent,
                material,
                transform,
            )),
            InitialShape::BlockWithOffset { min, max, material } => {
                Ok(transformed_block(min, max, material, transform))
            }
            InitialShape::Cylinder { axis, center, radius, length, material } => {
                if is_permutation(transform.matrix3) {
                    let direction = transform.transform_vector3(axis.unit()).abs();
                    let axis = Axis::ALL.into_iter().find(|axis| axis.coord(direction) > 0.5).unwrap_or(axis);
                    return Ok(InitialShape::Cylinder {
                        axis,
                        center: transform.transform_point3(center),
                        radius,
                        length,
                        material,
                    });
                }
                let (body, pose) = cylinder_body(axis, center, radius, length);
                Ok(InitialShape::OrientedBody {
                    body,
                    pose: transform_pose(pose, transform, false),
                    material,
                })
            }
            InitialShape::OrientedBody { body, pose, material } => {
                let oriented_box = matches!(body, StampBody::OrientedBox { .. });
                Ok(InitialShape::OrientedBody {
                    body,
                    pose: transform_pose(pose, transform, oriented_box),
                    material,
                })
            }
            InitialShape::Mesh { mesh, material } => {
                transform_mesh(&mesh, self.dims.origin, material, transform)
            }
            InitialShape::PlacedMesh { mesh, origin, material } => {
                transform_mesh(&mesh, origin, material, transform)
            }
            InitialShape::FromHeightmap { .. } | InitialShape::FromWorkpieceFile { .. } => {
                Err(WorkpieceError::LogTruncated("refixturing needs the resolved stock geometry".into()))
            }
        }
    }
}

fn checked_transform(mut transform: DAffine3) -> Result<DAffine3, WorkpieceError> {
    let rotation = transform.matrix3;
    let error = rotation.transpose() * rotation - DMat3::IDENTITY;
    if !transform.is_finite()
        || error.to_cols_array().iter().any(|c| c.abs() > 1e-10)
        || (rotation.determinant() - 1.0).abs() > 1e-10
    {
        return Err(WorkpieceError::BoundsTooLarge("refixturing transform must be rigid".into()));
    }
    let rounded = DMat3::from_cols(rotation.x_axis.round(), rotation.y_axis.round(), rotation.z_axis.round());
    if (rotation - rounded).to_cols_array().iter().all(|c| c.abs() < 1e-12) {
        transform.matrix3 = rounded;
    }
    Ok(transform)
}

fn is_permutation(matrix: DMat3) -> bool {
    matrix.to_cols_array().iter().all(|c| (c - c.round()).abs() < f64::EPSILON)
}

fn transformed_box(min: DVec3, max: DVec3, transform: DAffine3) -> (DVec3, DVec3) {
    let a = transform.transform_point3(min);
    let b = transform.transform_point3(max);
    (a.min(b), a.max(b))
}

fn oriented_box(min: DVec3, max: DVec3, transform: DAffine3) -> (StampBody, Pose) {
    let body = StampBody::OrientedBox { half_extents: (max - min) * 0.5 };
    let pose = transform_pose(Pose::new((min + max) * 0.5, DVec3::Z), transform, true);
    (body, pose)
}

fn transformed_block(min: DVec3, max: DVec3, material: MaterialId, transform: DAffine3) -> InitialShape {
    if is_permutation(transform.matrix3) {
        let (min, max) = transformed_box(min, max, transform);
        return InitialShape::BlockWithOffset { min, max, material };
    }
    let (body, pose) = oriented_box(min, max, transform);
    InitialShape::OrientedBody { body, pose, material }
}

fn transform_mesh(
    mesh: &StockMesh,
    origin: DVec3,
    material: MaterialId,
    transform: DAffine3,
) -> Result<InitialShape, WorkpieceError> {
    let mut min = DVec3::splat(f64::INFINITY);
    let vertices = mesh
        .data()
        .vertices
        .iter()
        .map(|&point| {
            let vertex = transform.transform_point3(DVec3::from_array(point) + origin);
            min = min.min(vertex);
            vertex.to_array()
        })
        .collect();
    let mesh = StockMesh::new(MeshData { vertices, triangles: mesh.data().triangles.clone() })
        .map_err(|e| WorkpieceError::FileCorrupt(e.to_string()))?;
    Ok(InitialShape::PlacedMesh { mesh, origin: min, material })
}

fn transform_pose(pose: Pose, transform: DAffine3, oriented_box: bool) -> Pose {
    let axis = transform.transform_vector3(pose.axis).normalize();
    let mut roll = pose.roll;
    if oriented_box {
        let original_frame = DQuat::from_rotation_arc(DVec3::Z, pose.axis) * DQuat::from_rotation_z(roll);
        let x = transform.transform_vector3(original_frame * DVec3::X);
        let frame = DQuat::from_rotation_arc(DVec3::Z, axis).conjugate();
        let local = frame * x;
        roll = local.y.atan2(local.x);
    }
    Pose { position: transform.transform_point3(pose.position), axis, roll }
}

fn transform_sweep(sweep: &StampSweep, transform: DAffine3) -> StampSweep {
    let is_box = matches!(sweep.body, StampBody::OrientedBox { .. });
    let mut result = sweep.clone();
    result.path.start = transform_pose(sweep.path.start, transform, is_box);
    result.path.end = transform_pose(sweep.path.end, transform, is_box);
    if is_box {
        // Keep the end roll on the branch nearest the original amount of roll travel.
        let travel = sweep.path.end.roll - sweep.path.start.roll;
        let delta = result.path.end.roll - result.path.start.roll - travel;
        result.path.end.roll -= (delta / std::f64::consts::TAU).round() * std::f64::consts::TAU;
    }
    result
}

fn replay_edit(
    wp: &mut TriDexelWorkpiece,
    op: &EditOp,
    time: SimTime,
    transform: DAffine3,
) -> Result<(), WorkpieceError> {
    let source = ChangeSource::Planner;
    let edit = match op {
        EditOp::Subtract { sweep } => EditOp::Subtract { sweep: transform_sweep(sweep, transform) },
        EditOp::Add { sweep, params } => {
            EditOp::Add { sweep: transform_sweep(sweep, transform), params: *params }
        }
        EditOp::SubtractBox { min, max } => transformed_box_edit(*min, *max, None, transform),
        EditOp::AddBox { min, max, material, tag } => {
            transformed_box_edit(*min, *max, Some((*material, *tag)), transform)
        }
        EditOp::SubtractBoxes { boxes } if is_permutation(transform.matrix3) => {
            let boxes = boxes
                .iter()
                .map(|bbox| {
                    let (min, max) = transformed_box(bbox.min, bbox.max, transform);
                    Aabb { min, max }
                })
                .collect();
            EditOp::SubtractBoxes { boxes }
        }
        EditOp::SubtractBoxes { boxes } => {
            for bbox in boxes {
                let edit = transformed_box_edit(bbox.min, bbox.max, None, transform);
                wp.apply(&edit, time, &source)?;
            }
            return Ok(());
        }
        _ => {
            return Err(WorkpieceError::LogTruncated(
                "refixturing cannot transform an unresolved edit".into(),
            ))
        }
    };
    wp.apply(&edit, time, &source)?;
    Ok(())
}

fn transformed_box_edit(
    min: DVec3,
    max: DVec3,
    add: Option<(MaterialId, TagId)>,
    transform: DAffine3,
) -> EditOp {
    if is_permutation(transform.matrix3) {
        let (min, max) = transformed_box(min, max, transform);
        return add.map_or(EditOp::SubtractBox { min, max }, |(material, tag)| EditOp::AddBox {
            min,
            max,
            material,
            tag,
        });
    }
    let (body, pose) = oriented_box(min, max, transform);
    let sweep = StampSweep {
        body,
        path: SweepPath { start: pose, end: pose, max_substep_mm: 1.0 },
        tag: add.map_or(TagId(0), |(_, tag)| tag),
    };
    match add {
        Some((material, _)) => {
            EditOp::Add { sweep, params: AddParams { material, policy: AddPolicy::Overwrite, flags: 0 } }
        }
        None => EditOp::Subtract { sweep },
    }
}
