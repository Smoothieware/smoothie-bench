//! Initial stock validation before tile construction.
use crate::error::WorkpieceError;
use crate::ops::{InitialShape, WorkpieceConfig};

/// Refuses initial shapes M3 cannot build and unknown materials.
pub(super) fn check_shape(cfg: &WorkpieceConfig, shape: &InitialShape) -> Result<(), WorkpieceError> {
    match shape {
        InitialShape::Empty => Ok(()),
        InitialShape::Block { material }
        | InitialShape::BlockWithOffset { material, .. }
        | InitialShape::Cylinder { material, .. }
        | InitialShape::Mesh { material, .. } => cfg.materials.check(*material),
        InitialShape::PlacedMesh { origin, material, .. } => {
            if !origin.is_finite() {
                return Err(WorkpieceError::BoundsTooLarge("placed mesh origin is not finite".into()));
            }
            cfg.materials.check(*material)
        }
        InitialShape::OrientedBody { body, pose, material } => {
            if !pose.position.is_finite() || !pose.axis.is_normalized() || !pose.roll.is_finite() {
                return Err(WorkpieceError::BoundsTooLarge("invalid oriented stock pose".into()));
            }
            body.validate()?;
            cfg.materials.check(*material)
        }
        InitialShape::FromHeightmap { .. } => Err(WorkpieceError::Unimplemented {
            code: "WP_HEIGHTMAP_UNIMPLEMENTED",
            message: "heightmap stock is not implemented yet".into(),
        }),
        InitialShape::FromWorkpieceFile { .. } => Err(WorkpieceError::Unimplemented {
            code: "WP_IMPORT_UNAVAILABLE",
            message: "a saved workpiece can be loaded at creation only".into(),
        }),
    }
}
