//! How a material answers a laser beam (spec 05 5.6.2).
use crate::materials::{Material, MaterialCategory};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// How a material answers the beam.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
#[serde(deny_unknown_fields)]
pub struct LaserResponse {
    /// Share of the energy absorbed.
    pub absorptance: f64,
    /// Absorbed dose at which the surface starts to change colour, J/mm².
    pub mark_threshold_j_mm2: f64,
    /// Absorbed dose at which removal begins, J/mm².
    pub cut_threshold_j_mm2: f64,
    /// Energy to remove one cubic millimetre, J/mm³.
    pub specific_energy_j_mm3: f64,
    /// Width of a through cut as a multiple of the spot diameter (advisory: it does not change the cut).
    #[serde(default = "unit_kerf")]
    pub kerf_factor: f64,
    /// sRGB colour a fully marked surface reaches (spec 05 5.6.2).
    #[serde(default = "default_char_color")]
    pub char_color_srgb: [u8; 3],
}

fn default_char_color() -> [u8; 3] {
    [48, 32, 24]
}

fn unit_kerf() -> f64 {
    1.0
}

impl LaserResponse {
    /// The built-in synthetic response of a material category; `None` is a material the beam never removes.
    #[must_use]
    pub fn of(category: MaterialCategory) -> Option<Self> {
        let (absorptance, mark_threshold_j_mm2, cut_threshold_j_mm2, specific_energy_j_mm3, char_color_srgb) =
            match category {
                MaterialCategory::Metal => return None,
                MaterialCategory::Paper | MaterialCategory::Foam => (0.8, 0.05, 0.2, 1.0, [70, 55, 40]),
                MaterialCategory::Plastic | MaterialCategory::Wax => (0.7, 0.15, 0.5, 4.0, [215, 215, 210]),
                MaterialCategory::Wood | MaterialCategory::Composite | MaterialCategory::Other => {
                    (0.8, 0.3, 1.0, 6.0, [48, 32, 24])
                }
            };
        Some(Self {
            absorptance,
            mark_threshold_j_mm2,
            cut_threshold_j_mm2,
            specific_energy_j_mm3,
            kerf_factor: unit_kerf(),
            char_color_srgb,
        })
    }

    /// The response of a library material: its own when it has one, else the category's.
    #[must_use]
    pub fn of_material(material: &Material) -> Option<Self> {
        material.laser.or_else(|| Self::of(material.category))
    }

    /// Whether every value can be computed with.
    #[must_use]
    pub fn is_usable(&self) -> bool {
        let positive = |v: f64| v.is_finite() && v > 0.0;
        positive(self.absorptance)
            && self.absorptance <= 1.0
            && positive(self.mark_threshold_j_mm2)
            && positive(self.cut_threshold_j_mm2)
            && self.mark_threshold_j_mm2 < self.cut_threshold_j_mm2
            && positive(self.specific_energy_j_mm3)
            && positive(self.kerf_factor)
    }

    /// The expected width of a through cut with a spot of `spot_diameter_mm`, mm.
    #[must_use]
    pub fn kerf_width_mm(&self, spot_diameter_mm: f64) -> f64 {
        spot_diameter_mm * self.kerf_factor
    }

    /// How far an accumulated incident dose has darkened the surface: 0 below the marking threshold, rising
    /// linearly to 1 where removal begins (spec 05 5.6.2).
    #[must_use]
    pub fn mark_fraction(&self, dose_j_mm2: f64) -> f64 {
        let span = self.cut_threshold_j_mm2 - self.mark_threshold_j_mm2;
        ((dose_j_mm2 * self.absorptance - self.mark_threshold_j_mm2) / span).clamp(0.0, 1.0)
    }

    /// Depth removed by an accumulated incident dose, mm.
    #[must_use]
    pub fn depth_mm(&self, dose_j_mm2: f64) -> f64 {
        ((dose_j_mm2 * self.absorptance - self.cut_threshold_j_mm2) / self.specific_energy_j_mm3).max(0.0)
    }
}
