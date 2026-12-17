//! How far from its axis a linear delta reaches at each height (plan 08 S8.5, shown by the machine builder). Bench
//! geometry only: the arms must reach and no carriage may pass the height it has when homed at the top of Z.
use crate::definition::{AxisKind, JointValueSource, KinematicsDefinition, MachineDefinition};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Heights sampled between the Z limits.
const HEIGHTS: u32 = 24;
/// Directions checked around the axis.
const DIRECTIONS: u32 = 120;
/// The firmware's fixed tower angles, degrees.
const TOWER_ANGLES_DEG: [f64; 3] = [210.0, 330.0, 90.0];

/// The reachable radius at one height.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct WorkspaceSample {
    /// Height, mm.
    pub z_mm: f64,
    /// Largest radius reachable in every direction, mm; never above the print radius.
    pub radius_mm: f64,
}

/// Reachable radius over the height of a machine; empty when it is not a linear delta with a linear Z axis.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../shared-types/generated/")]
pub struct WorkspaceProfile {
    /// From the lowest Z to the highest.
    pub samples: Vec<WorkspaceSample>,
}

/// The profile of `definition`.
#[must_use]
pub fn workspace_radius_at_z(definition: &MachineDefinition) -> WorkspaceProfile {
    let KinematicsDefinition::Delta(delta) = &definition.kinematics else {
        return WorkspaceProfile::default();
    };
    let Some(z_axis) =
        definition.axes.iter().find(|axis| axis.axis_id.0 == 'z' && axis.kind == AxisKind::Linear)
    else {
        return WorkspaceProfile::default();
    };
    let towers: [(f64, f64); 3] = std::array::from_fn(|i| {
        let angle = (TOWER_ANGLES_DEG[i] + delta.tower_angle_trim_deg[i]).to_radians();
        let radius = delta.tower_radius + delta.tower_radius_trim[i];
        (radius * angle.cos(), radius * angle.sin())
    });
    let rise = |x: f64, y: f64, tower: (f64, f64)| {
        let radicand = delta.arm_length.powi(2) - (x - tower.0).powi(2) - (y - tower.1).powi(2);
        (radicand >= 0.0).then(|| radicand.sqrt())
    };
    // The carriage height of each tower with the effector homed on the axis at the top of Z.
    let top: [Option<f64>; 3] = towers.map(|tower| rise(0.0, 0.0, tower).map(|r| z_axis.max + r));
    let mut bottom = [f64::NEG_INFINITY; 3];
    for joint in &definition.tree.joints {
        if let JointValueSource::DeltaCarriage { tower } = joint.value_source {
            if let Some(((low, _), floor)) = joint.limits.zip(bottom.get_mut(usize::from(tower))) {
                *floor = low;
            }
        }
    }
    // Direction cosines and sines, computed once instead of on every bisection step.
    let directions: Vec<(f64, f64)> = (0..DIRECTIONS)
        .map(|step| {
            let angle = f64::from(step) / f64::from(DIRECTIONS) * std::f64::consts::TAU;
            (angle.cos(), angle.sin())
        })
        .collect();
    let reaches = |radius: f64, z: f64| {
        directions.iter().all(|&(cos, sin)| {
            let (x, y) = (radius * cos, radius * sin);
            towers.iter().zip(top).zip(bottom).all(|((tower, top), bottom)| {
                rise(x, y, *tower)
                    .zip(top)
                    .is_some_and(|(r, top)| (bottom - 1e-9..=top + 1e-9).contains(&(z + r)))
            })
        })
    };
    let samples = (0..=HEIGHTS)
        .map(|index| {
            let z = z_axis.min + (z_axis.max - z_axis.min) * f64::from(index) / f64::from(HEIGHTS);
            let (mut low, mut high) = (0.0, delta.print_radius.max(0.0));
            if reaches(high, z) {
                low = high;
            } else {
                for _ in 0..40 {
                    let middle = f64::midpoint(low, high);
                    if reaches(middle, z) {
                        low = middle;
                    } else {
                        high = middle;
                    }
                }
            }
            WorkspaceSample { z_mm: z, radius_mm: low }
        })
        .collect();
    WorkspaceProfile { samples }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine_templates::machine_template;

    #[test]
    fn a_delta_reaches_nothing_off_axis_at_the_very_top_and_its_print_radius_below() {
        let definition = machine_template("delta_printer_r120").unwrap().definition().unwrap();
        let profile = workspace_radius_at_z(&definition);
        assert_eq!(profile.samples.len(), 25);
        assert!(profile.samples[0].radius_mm > 89.9, "{:?}", profile.samples[0]);
        assert!(profile.samples[24].radius_mm < 0.01, "{:?}", profile.samples[24]);
        assert!(profile.samples.windows(2).all(|pair| pair[1].radius_mm <= pair[0].radius_mm + 1e-6));
        let mill = machine_template("mill_3axis_300").unwrap().definition().unwrap();
        assert!(workspace_radius_at_z(&mill).samples.is_empty());
    }
}
