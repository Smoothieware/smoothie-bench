//! The material library file: the embedded `assets/materials.toml` and the user's
//! `<data_dir>/materials/materials.toml` share this format.
use crate::error::WorkpieceError;
use crate::materials::MaterialCategory;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use ts_rs::TS;

/// Where the user's materials are stored.
#[must_use]
pub fn user_materials_path(data_dir: &Path) -> PathBuf {
    data_dir.join("materials").join("materials.toml")
}

/// One material as written in a library file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct MaterialEntry {
    /// Name, also its API id.
    pub name: String,
    /// Class.
    pub category: MaterialCategory,
    /// Density, g/cm^3.
    pub density_g_cm3: f64,
    /// Display colour.
    pub color_srgb: [u8; 3],
    /// A conductive probe triggers on it (default: metals).
    #[serde(default)]
    pub conductive: Option<bool>,
    /// Chip load limit, mm per tooth.
    #[serde(default)]
    pub max_chip_load_mm_per_tooth: Option<f64>,
    /// Recommended surface speed range, m/min.
    #[serde(default)]
    pub surface_speed_m_min: Option<(f64, f64)>,
    /// Cold extrusion limit, degrees C (a printable material).
    #[serde(default)]
    pub min_extrude_temp_c: Option<f64>,
    /// Recommended nozzle range, degrees C.
    #[serde(default)]
    pub recommended_temp_c: Option<(f64, f64)>,
    /// Bed adhesion minimum, degrees C.
    #[serde(default)]
    pub bed_temp_min_c: Option<f64>,
    /// Its own laser response (default: by category).
    #[serde(default)]
    pub laser: Option<crate::LaserResponse>,
    /// Deleted by the user; the entry keeps its id.
    #[serde(default)]
    pub deleted: bool,
}

impl MaterialEntry {
    /// What makes the material unusable.
    ///
    /// # Errors
    /// The field (as a JSON pointer) and why.
    pub fn check(&self) -> Result<(), (&'static str, &'static str)> {
        let positive = |v: f64| v.is_finite() && v > 0.0;
        let range = |v: Option<(f64, f64)>| v.is_none_or(|(low, high)| positive(low) && low <= high);
        let name_ok = self.name.len() <= 48
            && self.name.starts_with(|c: char| c.is_ascii_lowercase())
            && self.name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        let rules = [
            ("/name", name_ok, "must be lowercase letters, digits and _, starting with a letter"),
            ("/density_g_cm3", positive(self.density_g_cm3), "must be positive"),
            (
                "/max_chip_load_mm_per_tooth",
                self.max_chip_load_mm_per_tooth.is_none_or(positive),
                "must be positive",
            ),
            ("/surface_speed_m_min", range(self.surface_speed_m_min), "must be an ascending positive pair"),
            ("/min_extrude_temp_c", self.min_extrude_temp_c.is_none_or(positive), "must be positive"),
            ("/recommended_temp_c", range(self.recommended_temp_c), "must be an ascending positive pair"),
            (
                "/bed_temp_min_c",
                self.bed_temp_min_c.is_none_or(|t| t.is_finite() && t >= 0.0),
                "must not be negative",
            ),
            (
                "/laser",
                self.laser.is_none_or(|response| response.is_usable()),
                "needs positive values, absorptance up to 1 and marking below cutting",
            ),
        ];
        rules.iter().find(|(_, ok, _)| !ok).map_or(Ok(()), |(field, _, why)| Err((field, why)))
    }
}

/// The file format of a material library.
#[derive(Debug, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct MaterialFile {
    /// Materials; ids follow their order.
    #[serde(default)]
    pub material: Vec<MaterialEntry>,
}

impl MaterialFile {
    /// The user's file of `data_dir`; empty when there is none.
    ///
    /// # Errors
    /// The file's read or parse error.
    pub fn read(data_dir: &Path) -> Result<Self, WorkpieceError> {
        let path = user_materials_path(data_dir);
        let corrupt = |e: String| WorkpieceError::FileCorrupt(format!("{}: {e}", path.display()));
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).map_err(|e| corrupt(e.to_string())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(corrupt(e.to_string())),
        }
    }
}
