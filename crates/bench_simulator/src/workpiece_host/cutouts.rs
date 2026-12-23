//! Pieces a laser cuts free (plan 05 PR-13, `fall_policy = Remove`).
use bench_machine::{SegmentKind, ToolMotionSegment};
use bench_workpiece::journal::ChangeSource;
use bench_workpiece::ops::EditOp;
use bench_workpiece::TriDexelWorkpiece;

/// Remembers a cut until the head next moves with the beam off, then drops what came free.
#[derive(Default)]
pub(super) struct Cutouts {
    fall: bool,
    cut_since_check: bool,
}

impl Cutouts {
    pub(super) fn new(fall: bool) -> Self {
        Self { fall, cut_since_check: false }
    }

    /// Called after a segment removed `removed_mm3`; returns the volume that fell away.
    pub(super) fn cut_since_check(&self) -> bool {
        self.cut_since_check
    }

    pub(super) fn set_cut_since_check(&mut self, cut: bool) {
        self.cut_since_check = cut;
    }

    pub(super) fn after(
        &mut self,
        segment: &ToolMotionSegment,
        removed_mm3: f64,
        wp: &mut TriDexelWorkpiece,
    ) -> f64 {
        let parting = segment.tool.as_ref().is_some_and(|id| id.as_str() == "turn_part");
        if !self.fall && !parting {
            return 0.0;
        }
        if parting && segment.spindle_target_rpm > 0.0 {
            self.cut_since_check |= removed_mm3 > 0.0;
            // A part is free when the blade reaches the axis. Keep the piece in the jaws.
            if !self.cut_since_check || segment.to.translation.truncate().length() > 0.001 {
                return 0.0;
            }
        } else if segment.laser_power > 0.0 {
            self.cut_since_check |= removed_mm3 > 0.0;
            return 0.0;
        }
        if !self.cut_since_check || (!parting && segment.kind != SegmentKind::Rapid) {
            return 0.0;
        }
        self.cut_since_check = false;
        // The largest body is the sheet. A part too large to index keeps its pieces.
        let Ok(mut bodies) = wp.bodies(false) else { return 0.0 };
        if parting {
            bodies.sort_by(|a, b| a.seed.z.total_cmp(&b.seed.z));
        } else {
            bodies.sort_by(|a, b| b.volume_mm3.total_cmp(&a.volume_mm3));
        }
        let mut fallen = 0.0;
        for body in bodies.into_iter().skip(1) {
            let op = EditOp::DeleteConnectedBody { seed: body.seed };
            if let Ok(report) = wp.apply(&op, segment.t1, &ChangeSource::User) {
                fallen += report.removed_volume_mm3;
            }
        }
        fallen
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bench_types::{Isometry3, SimTime};
    use bench_workpiece::materials::MaterialTable;
    use bench_workpiece::ops::{InitialShape, WorkpieceConfig};
    use glam::DVec3;

    fn segment(kind: SegmentKind, laser_power: f32) -> ToolMotionSegment {
        let at = Isometry3 { rotation: glam::DQuat::IDENTITY, translation: DVec3::ZERO };
        ToolMotionSegment {
            id: 1,
            t0: SimTime(0),
            t1: SimTime(1),
            from: at,
            to: at,
            from_machine: at,
            to_machine: at,
            kind,
            tool: None,
            assembly_id: None,
            spindle_rpm: 0.0,
            spindle_target_rpm: 0.0,
            spindle_turns: [0.0; 2],
            spindle_command_time: SimTime(0),
            spindle_counterclockwise: false,
            extruder_rate_mm_s: std::iter::empty().collect(),
            laser_power,
            pen_down: None,
            extruder_delta_mm: std::iter::empty().collect(),
            hotend_c: std::iter::empty().collect(),
            bed_c: None,
            max_deviation_mm: 0.0,
        }
    }

    /// A sheet with a 4 mm square cut free in its middle.
    fn cut_sheet() -> TriDexelWorkpiece {
        let material = MaterialTable::builtin().by_name("plywood").expect("built-in").id;
        let config = WorkpieceConfig::new(
            "sheet",
            DVec3::ZERO,
            DVec3::new(10.0, 10.0, 2.0),
            0.1,
            InitialShape::Block { material },
        );
        let mut wp = TriDexelWorkpiece::create(config, 1).expect("sheet");
        for (min, max) in [
            ((2.5, 2.5), (7.5, 3.0)),
            ((2.5, 7.0), (7.5, 7.5)),
            ((2.5, 2.5), (3.0, 7.5)),
            ((7.0, 2.5), (7.5, 7.5)),
        ] {
            let op = EditOp::SubtractBox {
                min: DVec3::new(min.0, min.1, -1.0),
                max: DVec3::new(max.0, max.1, 3.0),
            };
            wp.apply(&op, SimTime(0), &ChangeSource::User).expect("slot");
        }
        wp
    }

    #[test]
    fn a_cut_free_piece_falls_at_the_next_move_with_the_beam_off() {
        let mut wp = cut_sheet();
        let mut cutouts = Cutouts::new(true);
        assert!(cutouts.after(&segment(SegmentKind::Feed, 5.0), 1.0, &mut wp) < 1e-9);
        let fallen = cutouts.after(&segment(SegmentKind::Rapid, 0.0), 0.0, &mut wp);
        assert!((25.0..40.0).contains(&fallen), "{fallen}");
        assert_eq!(wp.body_count(false).expect("count"), 1);
    }

    #[test]
    fn pieces_stay_by_default() {
        let mut wp = cut_sheet();
        let mut cutouts = Cutouts::default();
        cutouts.after(&segment(SegmentKind::Feed, 5.0), 1.0, &mut wp);
        assert!(cutouts.after(&segment(SegmentKind::Rapid, 0.0), 0.0, &mut wp) < 1e-9);
        assert_eq!(wp.body_count(false).expect("count"), 2);
    }

    #[test]
    fn parting_keeps_the_chuck_end_even_if_it_is_smaller() {
        let config = WorkpieceConfig::new("bar", DVec3::ZERO, DVec3::new(6., 6., 20.), 0.1,
            InitialShape::Block { material: bench_workpiece::types::MaterialId(1) });
        let mut wp = TriDexelWorkpiece::create(config, 1).unwrap();
        let op = EditOp::SubtractBox { min: DVec3::new(-1., -1., 5.), max: DVec3::new(7., 7., 7.) };
        wp.apply(&op, SimTime(0), &ChangeSource::User).unwrap();
        let mut blade = segment(SegmentKind::Feed, 0.);
        blade.tool = Some(bench_types::ToolId::new("turn_part"));
        blade.spindle_target_rpm = 600.;
        let fallen = Cutouts::default().after(&blade, 72., &mut wp);
        assert!((fallen - 468.).abs() < 5., "{fallen}");
        assert!(wp.material_at_exact(DVec3::new(3., 3., 2.)).unwrap().is_some());
        assert_eq!(wp.body_count(false).unwrap(), 1);
    }
}
