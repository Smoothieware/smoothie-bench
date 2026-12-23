//! The workpiece shape of a tool: the mapping from a library tool (`bench_config::tool_library`) to the solid
//! of revolution the workpiece stamps.
use bench_config::definition::tools::ToolKind;
use bench_workpiece::tool_profile::ToolProfile;

pub use bench_config::tool_library::{SpinDirection, ToolDefinition, ToolLibrary, BUILTIN_TOOLS};

/// The stamp profile of a tool.
pub trait ToolShape {
    /// The stamp profile, arcs split for `chord_error_mm`. `None` for tools that do not cut.
    #[must_use]
    fn profile(&self, chord_error_mm: f64) -> Option<ToolProfile>;
}

impl ToolShape for ToolDefinition {
    fn profile(&self, chord_error_mm: f64) -> Option<ToolProfile> {
        let d = self.diameter_mm;
        let shank = self.shank_diameter_mm.unwrap_or(d);
        let cut = self.flute_length_mm.max(0.0);
        let total = self.length_mm.max(cut);
        Some(match self.kind {
            ToolKind::Turning | ToolKind::Endmill | ToolKind::FaceMill => ToolProfile::flat(d, cut, shank, total),
            ToolKind::BallEndmill => ToolProfile::ball(d, cut, shank, total, chord_error_mm),
            ToolKind::BullnoseEndmill => {
                ToolProfile::bull_nose(d, self.corner_radius_mm, cut, shank, total, chord_error_mm)
            }
            ToolKind::VBit | ToolKind::Engraver => {
                ToolProfile::cone(self.tip_angle_deg.unwrap_or(60.0), d, self.tip_flat_mm, total)
            }
            ToolKind::Drill => ToolProfile::drill(d, self.tip_angle_deg.unwrap_or(118.0), cut, total),
            _ => return None,
        })
    }
}
