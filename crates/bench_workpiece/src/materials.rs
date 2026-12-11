//! Materials and tags (spec 04 4.9, plan 04 WP-10). The built-in library is embedded from
//! `assets/materials.toml`; ids are positions in the table (0 is air).
use crate::error::WorkpieceError;
use crate::laser_response::LaserResponse;
pub use crate::material_file::{user_materials_path, MaterialEntry, MaterialFile};
use crate::types::{MaterialId, TagId};
use serde::{Deserialize, Serialize};
use std::path::Path;
use ts_rs::TS;

/// Broad material class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum MaterialCategory {
    /// Metals (conductive by default).
    Metal,
    /// Plastics.
    Plastic,
    /// Wood and wood products.
    Wood,
    /// Foams.
    Foam,
    /// Machining wax.
    Wax,
    /// Composites.
    Composite,
    /// Paper and cardboard.
    Paper,
    /// Anything else.
    Other,
}

/// Advisory machining data used by the milling checks (spec 05).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct Machinability {
    /// Chip load above which `MILL_CHIP_LOAD_HIGH` is raised, mm per tooth.
    pub max_chip_load_mm_per_tooth: f64,
    /// Recommended surface speed range, m/min.
    pub recommended_surface_speed_m_min: (f64, f64),
}

/// FDM data of a printable material (spec 04 4.9, spec 05 5.5.3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct PrintProperties {
    /// Below this the filament does not melt (`FDM_COLD_EXTRUSION`), °C.
    pub min_extrude_temp_c: f64,
    /// Recommended nozzle range, °C (below its low end: `FDM_TEMP_LOW`).
    pub recommended_temp_c: (f64, f64),
    /// Bed adhesion minimum (`FDM_BED_TEMP_LOW`), °C.
    pub bed_temp_min_c: f64,
}

/// One material.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct Material {
    /// Id (position in the table).
    pub id: MaterialId,
    /// Name, for example `aluminum_6061`.
    pub name: String,
    /// Class.
    pub category: MaterialCategory,
    /// A conductive probe triggers on it.
    pub conductive: bool,
    /// Density, g/cm^3.
    pub density_g_cm3: f64,
    /// Display colour.
    pub color_srgb: [u8; 3],
    /// Milling data, if known.
    pub machinability: Option<Machinability>,
    /// FDM data, for printable materials.
    pub print: Option<PrintProperties>,
    /// Its own laser response; the category's applies without one.
    pub laser: Option<LaserResponse>,
}

/// One entry of `GET /materials` (spec 06 6.13).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct MaterialView {
    /// Id: the name.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Class.
    pub category: MaterialCategory,
    /// Display colour.
    pub color_srgb: [u8; 3],
    /// Density, g/cm^3.
    pub density_g_cm3: f64,
    /// A conductive probe triggers on it.
    pub is_conductive: bool,
    /// Milling data, if known.
    pub machinability: Option<Machinability>,
    /// FDM data, for printable materials.
    pub print: Option<PrintProperties>,
    /// Its own laser response.
    pub laser: Option<LaserResponse>,
    /// The `MaterialId` byte used inside tiles.
    pub material_index: u8,
    /// Shipped with the bench (read-only).
    pub is_builtin: bool,
}

impl From<&Material> for MaterialView {
    fn from(m: &Material) -> Self {
        Self {
            id: m.name.clone(),
            name: m.name.clone(),
            category: m.category,
            color_srgb: m.color_srgb,
            density_g_cm3: m.density_g_cm3,
            is_conductive: m.conductive,
            machinability: m.machinability.clone(),
            print: m.print.clone(),
            laser: m.laser,
            material_index: m.id.0,
            is_builtin: false,
        }
    }
}

/// The materials of a workpiece; entry 0 is air.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct MaterialTable {
    /// Entries by id.
    pub entries: Vec<Material>,
}

impl MaterialTable {
    /// The built-in library.
    #[must_use]
    pub fn builtin() -> Self {
        Self::from_toml(include_str!("../assets/materials.toml"))
            .expect("the embedded material library parses")
    }

    /// Parses a library file (same format as the embedded one).
    pub fn from_toml(text: &str) -> Result<Self, WorkpieceError> {
        let file: MaterialFile =
            toml::from_str(text).map_err(|e| WorkpieceError::FileCorrupt(e.to_string()))?;
        let air = Material {
            id: MaterialId(0),
            name: "air".into(),
            category: MaterialCategory::Other,
            conductive: false,
            density_g_cm3: 0.0,
            color_srgb: [0, 0, 0],
            machinability: None,
            print: None,
            laser: None,
        };
        let mut table = Self { entries: vec![air] };
        table.append(file.material)?;
        Ok(table)
    }

    /// Appends `added` at the next ids. A deleted entry keeps its id and loses its name, so no id ever moves.
    pub fn append(&mut self, added: Vec<MaterialEntry>) -> Result<(), WorkpieceError> {
        if self.entries.len() + added.len() > 255 {
            return Err(WorkpieceError::FileCorrupt("more than 254 materials".into()));
        }
        for entry in added {
            if !entry.deleted && self.by_name(&entry.name).is_some() {
                return Err(WorkpieceError::FileCorrupt(format!("material {} is defined twice", entry.name)));
            }
            let machinability = entry.max_chip_load_mm_per_tooth.map(|chip| Machinability {
                max_chip_load_mm_per_tooth: chip,
                recommended_surface_speed_m_min: entry.surface_speed_m_min.unwrap_or((0.0, f64::INFINITY)),
            });
            let print = entry.min_extrude_temp_c.map(|min| PrintProperties {
                min_extrude_temp_c: min,
                recommended_temp_c: entry.recommended_temp_c.unwrap_or((min, min)),
                bed_temp_min_c: entry.bed_temp_min_c.unwrap_or(0.0),
            });
            self.entries.push(Material {
                id: MaterialId(self.entries.len() as u8),
                conductive: entry.conductive.unwrap_or(entry.category == MaterialCategory::Metal),
                name: if entry.deleted { String::new() } else { entry.name },
                category: entry.category,
                density_g_cm3: entry.density_g_cm3,
                color_srgb: entry.color_srgb,
                machinability,
                print,
                laser: entry.laser,
            });
        }
        Ok(())
    }

    /// The built-in library followed by the user's materials of `data_dir` (none without a file).
    pub fn with_user(data_dir: &Path) -> Result<Self, WorkpieceError> {
        let mut table = Self::builtin();
        table.append(MaterialFile::read(data_dir)?.material)?;
        Ok(table)
    }

    /// Material by id.
    #[must_use]
    pub fn get(&self, id: MaterialId) -> Option<&Material> {
        self.entries.get(usize::from(id.0)).filter(|_| id.0 != 0)
    }

    /// Material by name.
    #[must_use]
    pub fn by_name(&self, name: &str) -> Option<&Material> {
        self.entries.iter().skip(1).find(|m| !m.name.is_empty() && m.name == name)
    }

    /// Fails with `WP_MATERIAL_UNKNOWN` unless `id` is a real material.
    pub fn check(&self, id: MaterialId) -> Result<(), WorkpieceError> {
        self.get(id).map(|_| ()).ok_or(WorkpieceError::MaterialUnknown(id.0))
    }
}

/// What created a surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(rename_all = "snake_case")]
pub enum TagKind {
    /// The original stock.
    Stock,
    /// A milling cut.
    Milled,
    /// Deposited by printing.
    Printed,
    /// Laser processing.
    Lasered,
    /// Probe contact (never edits, listed for completeness).
    Probed,
    /// Anything else.
    Other,
}

/// One tag.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct Tag {
    /// Id.
    pub id: TagId,
    /// Kind.
    pub kind: TagKind,
    /// Tool number, if any.
    pub tool_id: Option<u32>,
    /// Owning process id string, for example `mill`.
    pub process_id: String,
    /// Display label.
    pub label: String,
}

/// Tags of a workpiece; tag 0 is the stock, tag 255 is "other" once the table is full.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct TagTable {
    /// Entries by id.
    pub entries: Vec<Tag>,
}

impl Default for TagTable {
    fn default() -> Self {
        let stock = Tag {
            id: TagId(0),
            kind: TagKind::Stock,
            tool_id: None,
            process_id: "stock".into(),
            label: "stock".into(),
        };
        Self { entries: vec![stock] }
    }
}

impl TagTable {
    /// The tag of a (process, tool) pair, allocating it on first use. When the table is full the pair gets
    /// tag 255 ("other") and the second value is `Some(WP_TAG_LIMIT)` so the caller can warn once.
    pub fn allocate(
        &mut self,
        kind: TagKind,
        tool_id: Option<u32>,
        process_id: &str,
    ) -> (TagId, Option<WorkpieceError>) {
        if let Some(tag) =
            self.entries.iter().find(|t| t.kind == kind && t.tool_id == tool_id && t.process_id == process_id)
        {
            return (tag.id, None);
        }
        if self.entries.len() >= 255 {
            if self.entries.len() == 255 {
                let other = Tag {
                    id: TagId(255),
                    kind: TagKind::Other,
                    tool_id: None,
                    process_id: "other".into(),
                    label: "other".into(),
                };
                self.entries.push(other);
            }
            return (TagId(255), Some(WorkpieceError::TagLimit));
        }
        let id = TagId(self.entries.len() as u8);
        let label = match tool_id {
            Some(tool) => format!("{process_id} T{tool}"),
            None => process_id.to_owned(),
        };
        self.entries.push(Tag { id, kind, tool_id, process_id: process_id.to_owned(), label });
        (id, None)
    }
}
