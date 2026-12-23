//! The engine configuration of a workpiece create request (spec 06 workpiece routes): part frame with the
//! stock's minimum corner at the origin, the session's resolution defaults, the material by name.
use bench_types::resolution::{ResolutionMode, ResolutionPolicy};
use bench_types::snapshot::CommandError;
use bench_types::time::SimTime;
use bench_types::workpiece::{StockShape, WorkpieceCreate};
use bench_workpiece::export::decode_sbwp;
use bench_workpiece::materials::MaterialTable;
use bench_workpiece::mesh::{MeshError, StockMesh};
use bench_workpiece::mesh_shapes::{circle, extrusion, prism, rotated, tube};
use bench_workpiece::ops::{InitialShape, WorkpieceConfig};
use bench_workpiece::types::{Axis, MaterialId};
use bench_workpiece::{TriDexelWorkpiece, WorkpieceError};
use glam::DVec3;

fn invalid(message: impl Into<String>) -> CommandError {
    CommandError::new("command.invalid_argument", message)
}

/// Material id of `name` (the spec's British `aluminium_*` spelling is accepted for the table's `aluminum_*`).
fn material_of(config: &WorkpieceConfig, name: &str) -> Option<MaterialId> {
    let table = &config.materials;
    table.by_name(name).or_else(|| table.by_name(&name.replace("aluminium", "aluminum"))).map(|m| m.id)
}

/// The engine configuration of a create request (part frame: the stock's minimum corner is the origin).
///
/// # Errors
/// `command.invalid_argument` with the reason.
pub fn engine_config(request: &WorkpieceCreate) -> Result<WorkpieceConfig, CommandError> {
    engine_config_with(request, &ResolutionPolicy::default(), &MaterialTable::builtin())
}

fn axis_index(axis: &str) -> usize {
    match axis {
        "x" => 0,
        "y" => 1,
        _ => 2,
    }
}

/// The mesh of stock the lattice cannot take as a shape: an uploaded mesh, a tube, an extrusion, or any turned
/// stock. `None` for the shapes the engine builds itself.
fn stock_mesh(request: &WorkpieceCreate) -> Result<Option<StockMesh>, CommandError> {
    let refused = |e: MeshError| invalid(e.to_string());
    let turned = request.is_turned();
    let mesh = match &request.shape {
        StockShape::ImportMesh { file, .. } => {
            let bytes =
                std::fs::read(file).map_err(|e| invalid(format!("cannot read the stock mesh: {e}")))?;
            StockMesh::parse(&bytes)
        }
        StockShape::Tube { outer_diameter_mm, inner_diameter_mm, length_mm, axis } => {
            tube(outer_diameter_mm / 2.0, inner_diameter_mm / 2.0, *length_mm, axis_index(axis))
        }
        StockShape::Extrusion { points_mm, height_mm } => extrusion(points_mm, *height_mm),
        StockShape::Box { size_mm: [x, y, z] } if turned => {
            extrusion(&[[0.0, 0.0], [*x, 0.0], [*x, *y], [0.0, *y]], *z)
        }
        StockShape::Cylinder { diameter_mm, length_mm, axis } if turned => {
            prism(&circle(diameter_mm / 2.0), *length_mm, axis_index(axis))
        }
        _ => return Ok(None),
    }
    .map_err(refused)?;
    if turned {
        rotated(&mesh, request.rotation_deg).map(Some).map_err(refused)
    } else {
        Ok(Some(mesh))
    }
}

/// The effective mode of a create request: its override, or the session default for `inherit`.
///
/// # Errors
/// `command.invalid_argument` for an unknown mode name.
pub fn effective_mode(
    request: &WorkpieceCreate,
    defaults: &ResolutionPolicy,
) -> Result<ResolutionMode, CommandError> {
    match request.resolution_mode.as_str() {
        "inherit" | "" => Ok(defaults.mode),
        "optimized" => Ok(ResolutionMode::Optimized),
        "full" => Ok(ResolutionMode::Full),
        other => Err(invalid(format!("resolution_mode {other:?} must be inherit, optimized or full"))),
    }
}

/// As [`engine_config`], with the session's resolution defaults (mode, background level, `k_max`) and
/// materials.
///
/// # Errors
/// `command.invalid_argument` with the reason.
pub fn engine_config_with(
    request: &WorkpieceCreate,
    defaults: &ResolutionPolicy,
    materials: &MaterialTable,
) -> Result<WorkpieceConfig, CommandError> {
    request.check().map_err(invalid)?;
    let mesh = stock_mesh(request)?;
    // A mesh is the authority on its size.
    let size = DVec3::from_array(mesh.as_ref().map_or_else(|| request.size_mm(), StockMesh::size_mm));
    let mut config =
        WorkpieceConfig::new(&request.id, DVec3::ZERO, size, request.pitch_mm, InitialShape::Empty);
    config.materials = materials.clone();
    config.resolution_mode = effective_mode(request, defaults)?;
    config.background_level = defaults.background_level;
    config.k_max = defaults.k_max;
    let material = material_of(&config, &request.material)
        .ok_or_else(|| invalid(format!("unknown material {:?}", request.material)))?;
    config.initial = match (mesh, &request.shape) {
        (Some(mesh), _) => InitialShape::Mesh { mesh, material },
        (None, StockShape::Box { .. }) => InitialShape::Block { material },
        (None, StockShape::Empty { .. }) => InitialShape::Empty,
        (None, StockShape::Cylinder { diameter_mm, length_mm, axis }) => InitialShape::Cylinder {
            axis: match axis_index(axis) {
                0 => Axis::X,
                1 => Axis::Y,
                _ => Axis::Z,
            },
            center: size / 2.0,
            radius: diameter_mm / 2.0,
            length: *length_mm,
            material,
        },
        (None, StockShape::FromSbwp { .. }) => {
            return Err(invalid("a saved workpiece is opened from its file, not configured"));
        }
        (None, _) => return Err(invalid("the stock mesh was not built")),
    };
    Ok(config)
}

/// The workpiece of a create request and its effective resolution mode: built from the shape, or restored from
/// the saved file of `from_sbwp` stock.
///
/// # Errors
/// `command.invalid_argument` for a bad request, `workpiece.create_failed` when the engine refuses it.
pub fn open_workpiece(
    request: &WorkpieceCreate,
    defaults: &ResolutionPolicy,
    materials: &MaterialTable,
    epoch: u32,
) -> Result<(TriDexelWorkpiece, ResolutionMode), CommandError> {
    let failed = |e: WorkpieceError| CommandError::new("workpiece.create_failed", e.to_string());
    let StockShape::FromSbwp { file, .. } = &request.shape else {
        let config = engine_config_with(request, defaults, materials)?;
        let mode = config.resolution_mode;
        return Ok((TriDexelWorkpiece::create(config, epoch).map_err(failed)?, mode));
    };
    request.check().map_err(invalid)?;
    let bytes = std::fs::read(file).map_err(|e| invalid(format!("cannot read the saved workpiece: {e}")))?;
    let mut wp = decode_sbwp(&bytes, epoch).map_err(failed)?;
    wp.mark_imported();
    let mode = effective_mode(request, defaults)?;
    wp.set_mode(mode, SimTime(0)).map_err(failed)?;
    Ok((wp, mode))
}
