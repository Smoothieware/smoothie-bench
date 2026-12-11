//! Material under the tool and tool wear (spec 05 5.4.3 and 5.12, plan 05 PR-06 and PR-18).
use crate::process::WorkpieceQuery;
use crate::tools::ToolDefinition;
use bench_workpiece::materials::{Material, MaterialTable};
use bench_workpiece::types::MaterialId;
use glam::DVec3;

/// Density the wear factor is relative to (aluminium), g/cm^3.
const WEAR_REFERENCE_DENSITY: f64 = 2.7;

/// The materials under the tool before a segment cuts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CutMaterials {
    /// Material just under the tip.
    pub tip: Option<u8>,
    /// Material at the top of the engaged depth.
    pub top: Option<u8>,
}

/// Samples the materials under a tool whose tip is at `tip`.
pub fn sample(workpiece: &dyn WorkpieceQuery, tool: &ToolDefinition, tip: DVec3) -> CutMaterials {
    // One material needs no ray query (each costs an exact confirmation in a coarse cell).
    if let Some(only) = workpiece.sole_material() {
        return CutMaterials { tip: Some(only), top: Some(only) };
    }
    let probe = 0.5 * workpiece.pitch_mm();
    let at = |z: f64| workpiece.material_at(DVec3::new(tip.x, tip.y, z)).filter(|m| *m != 0);
    let reach = tool.flute_length_mm.max(tool.diameter_mm);
    let top =
        workpiece.surface_below(tip.x, tip.y, tip.z + reach).and_then(|z| at(z.min(tip.z + reach) - probe));
    CutMaterials { tip: at(tip.z - probe).or_else(|| at(tip.z + probe)), top }
}

impl CutMaterials {
    /// Whether two different materials are engaged.
    #[must_use]
    pub fn mixed(&self) -> bool {
        matches!((self.tip, self.top), (Some(a), Some(b)) if a != b)
    }

    /// The lowest advisory chip load of the engaged materials (the harder one's), mm per tooth.
    #[must_use]
    pub fn max_chip_load(&self, table: &MaterialTable) -> Option<f64> {
        [self.tip, self.top]
            .into_iter()
            .flatten()
            .filter_map(|id| table.get(MaterialId(id)))
            .filter_map(|m| m.machinability.as_ref().map(|x| x.max_chip_load_mm_per_tooth))
            .reduce(f64::min)
    }

    /// How fast this cut wears a tool relative to aluminium (denser is harder).
    #[must_use]
    pub fn wear_factor(&self, table: &MaterialTable) -> f64 {
        self.tip
            .or(self.top)
            .and_then(|id| table.get(MaterialId(id)))
            .map_or(1.0, |m: &Material| m.density_g_cm3 / WEAR_REFERENCE_DENSITY)
    }
}
