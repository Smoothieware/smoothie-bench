//! The outline of a machine as the workshop needs it (plan 20 section 20.4): width, depth and height.
use crate::definition::{AxisKind, MachineDefinition};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Frame, motors and table edge around the travel, in millimetres. An estimate: definitions carry no outline.
pub const FRAME_MARGIN_MM: f64 = 150.0;

/// Estimated outer size of a machine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct MachineFootprint {
    /// Width, depth and height in millimetres.
    pub size_mm: [f64; 3],
}

/// Size estimated from the linear travel of the X, Y and Z axes plus a frame margin.
#[must_use]
pub fn footprint(definition: &MachineDefinition) -> MachineFootprint {
    let travel = |letter: char| {
        definition
            .axes
            .iter()
            .filter(|axis| axis.kind == AxisKind::Linear && axis.axis_id.0.eq_ignore_ascii_case(&letter))
            .map(|axis| (axis.max - axis.min).abs())
            .fold(0.0, f64::max)
    };
    MachineFootprint { size_mm: ['x', 'y', 'z'].map(|letter| travel(letter) + FRAME_MARGIN_MM) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_three_axis_mill_is_its_travel_plus_the_frame() {
        let definition =
            crate::machine_template("mill_3axis_300").expect("template").definition().expect("valid");
        let size = footprint(&definition).size_mm;
        assert!((size[0] - 450.0).abs() < 1e-9 && (size[1] - 450.0).abs() < 1e-9, "{size:?}");
    }
}
