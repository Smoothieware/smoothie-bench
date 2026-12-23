//! Workpiece contracts shared by the API, the simulator and the UI (spec 06 section 6.14, spec 04).
//! `WorkpieceCreate` is JSON only (internally tagged shape, spec 06 6.2) and crosses the control socket as JSON
//! text; `WorkpieceSummary` and `WorkpieceChangeEntry` are postcard-safe (they travel in snapshots and journal
//! batches).
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Default full pitch of a new workpiece, mm (spec 00, settings `workpiece.default_pitch_mm`).
pub const DEFAULT_PITCH_MM: f64 = 0.1;
/// Smallest accepted full pitch, mm (spec 06 6.14.1).
pub const MIN_PITCH_MM: f64 = 0.01;
/// Largest accepted full pitch, mm.
pub const MAX_PITCH_MM: f64 = 1.0;

/// Shape of new stock (`shape` of `POST /sessions/{id}/workpieces`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StockShape {
    /// A box from the origin to `size_mm`.
    Box {
        /// Size along X, Y, Z, mm.
        size_mm: [f64; 3],
    },
    /// A cylinder standing on the origin plane, its axis through the middle of its bounding box.
    Cylinder {
        /// Diameter, mm.
        diameter_mm: f64,
        /// Length along the axis, mm.
        length_mm: f64,
        /// `x`, `y` or `z`.
        axis: String,
    },
    /// A closed STL or OBJ mesh, uploaded as the `file` part of a multipart request (spec 06 6.14.8). The server
    /// fills both fields.
    ImportMesh {
        /// Server-side copy of the uploaded file.
        #[serde(default)]
        file: String,
        /// Size of the mesh's bounding box, mm.
        #[serde(default)]
        size_mm: [f64; 3],
    },
    /// A saved `.sbwp` workpiece, uploaded like a mesh (spec 06 6.14.8). Pitch and materials come from the
    /// file; the server fills both fields.
    FromSbwp {
        /// Server-side copy of the uploaded file.
        #[serde(default)]
        file: String,
        /// Size of the saved lattice, mm.
        #[serde(default)]
        size_mm: [f64; 3],
    },
    /// A tube standing on the origin plane along its axis.
    Tube {
        /// Outer diameter, mm.
        outer_diameter_mm: f64,
        /// Inner diameter, mm (smaller than the outer one).
        inner_diameter_mm: f64,
        /// Length along the axis, mm.
        length_mm: f64,
        /// `x`, `y` or `z`.
        axis: String,
    },
    /// A simple polygon in the XY plane extruded along Z; its bounding box is moved to the origin.
    Extrusion {
        /// Outline points X, Y, mm, in either winding.
        points_mm: Vec<[f64; 2]>,
        /// Height along Z, mm.
        height_mm: f64,
    },
    /// No material (a build plate).
    Empty {
        /// Size of the empty lattice along X, Y, Z, mm.
        size_mm: [f64; 3],
    },
}

/// The box around a size of `size` turned by `degrees` about X, then Y, then Z.
fn turned_box(size: [f64; 3], degrees: [f64; 3]) -> [f64; 3] {
    let mut columns = [[size[0], 0.0, 0.0], [0.0, size[1], 0.0], [0.0, 0.0, size[2]]];
    for (axis, degrees) in degrees.into_iter().enumerate() {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        for column in &mut columns {
            let (a, b) = (column[u], column[v]);
            column[u] = cos * a - sin * b;
            column[v] = sin * a + cos * b;
        }
    }
    // Rounded to a nanometre, so a quarter turn leaves no residue.
    [0, 1, 2].map(|k| (columns.iter().map(|c| c[k].abs()).sum::<f64>() * 1e6).round() / 1e6)
}

impl StockShape {
    /// Size of the unturned shape's bounding box, mm.
    #[must_use]
    pub fn size_mm(&self) -> [f64; 3] {
        let round = |axis: &str, diameter: f64, length: f64| match axis {
            "x" => [length, diameter, diameter],
            "y" => [diameter, length, diameter],
            _ => [diameter, diameter, length],
        };
        match self {
            Self::Box { size_mm }
            | Self::Empty { size_mm }
            | Self::ImportMesh { size_mm, .. }
            | Self::FromSbwp { size_mm, .. } => *size_mm,
            Self::Cylinder { diameter_mm, length_mm, axis } => round(axis, *diameter_mm, *length_mm),
            Self::Tube { outer_diameter_mm, length_mm, axis, .. } => {
                round(axis, *outer_diameter_mm, *length_mm)
            }
            Self::Extrusion { points_mm, height_mm } => {
                let span = |k: usize| {
                    let values = points_mm.iter().map(|p| p[k]);
                    values.clone().fold(f64::MIN, f64::max) - values.fold(f64::MAX, f64::min)
                };
                [span(0), span(1), *height_mm]
            }
        }
    }
}

/// Body of `POST /sessions/{id}/workpieces` (spec 06 6.14.1; M3 supports `box`, `cylinder` and `empty`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct WorkpieceCreate {
    /// Workpiece id (`wp_main` when omitted).
    #[serde(default = "default_workpiece_id")]
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Stock shape.
    pub shape: StockShape,
    /// Position of the stock's minimum corner in the part frame (the workpiece mount), mm.
    #[serde(default)]
    pub origin_in_machine_mm: [f64; 3],
    /// Material id from the material table (`aluminium_6061` when omitted).
    #[serde(default = "default_material")]
    pub material: String,
    /// Full pitch, mm (0.01 to 1.0; default 0.1).
    #[serde(default = "default_pitch")]
    pub pitch_mm: f64,
    /// `inherit`, `optimized` or `full` (M3 runs every mode as `full`).
    #[serde(default = "default_mode")]
    pub resolution_mode: String,
    /// Turn of the stock about X, then Y, then Z, degrees; its bounding box then starts at the origin again.
    #[serde(default)]
    pub rotation_deg: [f64; 3],
}

/// Body of `PATCH /sessions/{id}/workpieces/{wid}` (spec 06 6.14); absent fields stay as they are.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct WorkpiecePatch {
    /// New display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub name: Option<String>,
    /// New position of the stock's minimum corner in the part frame, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub origin_in_machine_mm: Option<[f64; 3]>,
    /// New turn of the stock about X, then Y, then Z, degrees; only for unedited stock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub orientation_deg: Option<[f64; 3]>,
    /// Whether anything holds the stock down. `false` makes the first cut raise `WKS_PART_NOT_HELD`;
    /// a patch with only this field is accepted in any session state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub is_held: Option<bool>,
    /// Fittings sharing the chuck or bed with this bar, by workshop catalogue id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub lathe_fittings: Option<Vec<String>>,
}

fn default_workpiece_id() -> String {
    "wp_main".into()
}

fn default_material() -> String {
    "aluminium_6061".into()
}

fn default_pitch() -> f64 {
    DEFAULT_PITCH_MM
}

fn default_mode() -> String {
    "inherit".into()
}

impl WorkpieceCreate {
    /// Size of the stock's bounding box, mm. For turned stock this is the box around the turned box of the
    /// unturned shape, which round shapes may not quite fill.
    #[must_use]
    pub fn size_mm(&self) -> [f64; 3] {
        let size = self.shape.size_mm();
        if self.is_turned() {
            turned_box(size, self.rotation_deg)
        } else {
            size
        }
    }

    /// Whether a rotation is asked for.
    #[must_use]
    pub fn is_turned(&self) -> bool {
        self.rotation_deg.iter().any(|d| d.abs() > 0.0)
    }

    /// Checks sizes and pitch; returns the reason of the first problem.
    ///
    /// # Errors
    /// A human-readable reason.
    pub fn check(&self) -> Result<(), String> {
        if self.id.is_empty() || !self.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return Err(format!("workpiece id {:?} must be letters, digits, '_' or '-'", self.id));
        }
        if !(MIN_PITCH_MM..=MAX_PITCH_MM).contains(&self.pitch_mm) {
            return Err(format!("pitch {} mm is outside {MIN_PITCH_MM} to {MAX_PITCH_MM}", self.pitch_mm));
        }
        if self.size_mm().iter().any(|s| !s.is_finite() || *s <= 0.0) {
            return Err("every stock dimension must be positive".into());
        }
        if let StockShape::Tube { outer_diameter_mm, inner_diameter_mm, .. } = &self.shape {
            if !(*inner_diameter_mm > 0.0 && inner_diameter_mm < outer_diameter_mm) {
                return Err("the inner diameter must be positive and smaller than the outer one".into());
            }
        }
        if self.rotation_deg.iter().any(|d| !d.is_finite()) {
            return Err("the rotation must be finite".into());
        }
        if self.is_turned() && matches!(self.shape, StockShape::Empty { .. } | StockShape::FromSbwp { .. }) {
            return Err("only stock with material of its own shape can be turned".into());
        }
        if let StockShape::Cylinder { axis, .. } | StockShape::Tube { axis, .. } = &self.shape {
            if !matches!(axis.as_str(), "x" | "y" | "z") {
                return Err(format!("cylinder axis {axis:?} must be x, y or z"));
            }
        }
        if self.origin_in_machine_mm.iter().any(|v| !v.is_finite()) {
            return Err("origin must be finite".into());
        }
        Ok(())
    }
}

/// A workpiece as listed by the API and carried in snapshots (spec 06 6.14.1 description).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct WorkpieceSummary {
    /// Id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Full pitch, mm.
    pub full_pitch_mm: f64,
    /// Effective resolution mode (`full` in M3).
    pub mode: String,
    /// Bounds minimum in the part frame, mm.
    pub bounds_min_mm: [f64; 3],
    /// Bounds maximum in the part frame, mm.
    pub bounds_max_mm: [f64; 3],
    /// Position of the stock's minimum corner in the part frame (`origin_in_machine_mm` of the create request), mm.
    pub origin_in_machine_mm: [f64; 3],
    /// Cell edge, mm (`256 * pitch`).
    pub cell_edge_mm: f64,
    /// Nominal tile edge in rays.
    pub tile_edge_nominal: u32,
    /// Stored tiles.
    #[ts(type = "number")]
    pub tile_count_allocated: u64,
    /// Bytes held by tiles.
    #[ts(type = "number")]
    pub memory_bytes: u64,
    /// Material ids present.
    pub materials_present: Vec<String>,
    /// Epoch (changes on reset, import or a new simulator generation without recovery).
    pub epoch: u32,
    /// Latest version.
    #[ts(type = "number")]
    pub version: u64,
    /// Current material volume, mm^3.
    pub volume_mm3: f64,
    /// Removed so far, mm^3.
    pub removed_mm3: f64,
    /// Added so far (deposition), mm^3; `None` from a simulator or recording that predates the counter.
    #[serde(default)]
    pub added_mm3: Option<f64>,
    /// Confirmed milling-only removal since attachment, in mm³.
    #[serde(default)]
    pub milling_removed_mm3: Option<f64>,
    /// Part-local cutter tip for the most recent confirmed removal, if the edit located it.
    #[serde(default)]
    pub milling_tip_part_mm: Option<[f64; 3]>,
    /// Order-independent content checksum (`TriDexelWorkpiece::checksum`), as 16 hex digits.
    pub checksum: String,
    /// Always `part`.
    pub frame: String,
    /// Notes (for example "optimized runs as full in this version").
    pub notes: Vec<String>,
}

/// One entry of a workpiece journal (spec 06 6.15).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct WorkpieceChangeEntry {
    /// Version after the change.
    #[ts(type = "number")]
    pub version: u64,
    /// `edit`, `reset`, `import`.
    pub kind: String,
    /// Tiles that changed, `{axis}/{level}/{u}/{v}/{w}`.
    pub tiles: Vec<String>,
    /// `milling`, `user`, ...
    pub source: String,
    /// Simulated time, µs.
    #[ts(type = "number")]
    pub sim_time_us: u64,
}

/// `GET .../journal` response and the `workpiece_changes` WebSocket payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct WorkpieceJournal {
    /// Workpiece id.
    pub workpiece_id: String,
    /// Epoch.
    pub epoch: u32,
    /// The `since` asked for.
    #[ts(type = "number")]
    pub since: u64,
    /// Latest version.
    #[ts(type = "number")]
    pub version: u64,
    /// False when `since` is older than the retained window (`reason` says why).
    pub is_complete: bool,
    /// `journal_truncated` or `epoch_changed` when incomplete.
    pub reason: Option<String>,
    /// Changes after `since`.
    pub changes: Vec<WorkpieceChangeEntry>,
}

/// One allocated tile of `GET .../tiles`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct TileListItem {
    /// Tile id string.
    pub tile: String,
    /// Tile version.
    #[ts(type = "number")]
    pub version: u64,
    /// Record length, bytes.
    pub bytes: u32,
}

/// `GET .../tiles` response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct TileList {
    /// Epoch.
    pub epoch: u32,
    /// Latest version.
    #[ts(type = "number")]
    pub version: u64,
    /// Tiles (sorted by id).
    pub items: Vec<TileListItem>,
}

/// `POST /workpieces/estimate` response: what a stock would cost in memory before it is created.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct WorkpieceEstimate {
    /// Lattice cells (256 level-0 rays per edge).
    #[ts(type = "number")]
    pub cells: u64,
    /// Rays over the three axes.
    #[ts(type = "number")]
    pub rays_total: u64,
    /// Bytes at full resolution everywhere.
    #[ts(type = "number")]
    pub full_resolution_bytes: u64,
    /// Bytes expected in optimized mode (equal to full until adaptive levels exist).
    #[ts(type = "number")]
    pub optimized_estimate_bytes: u64,
    /// Whether full resolution fits the memory budget (half of the available memory).
    pub fits_budget_full: bool,
    /// Warning codes (`RES_FULL_TOO_BIG`).
    pub warnings: Vec<String>,
    /// The requested pitch, or the first doubling of it that fits (at most 10 mm), mm.
    pub suggested_pitch_mm: f64,
}
