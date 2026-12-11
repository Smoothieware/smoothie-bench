//! Bounded history of the machine-frame tool tip from completed motion segments.
use bench_machine::{SegmentKind, ToolMotionSegment};
use bench_types::api::{ToolPath, ToolPathPoint, ToolPathState};
use std::collections::VecDeque;

const HISTORY_POINTS: usize = 250_000;

#[derive(Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct PathTrace(VecDeque<ToolPathPoint>);

impl PathTrace {
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    pub(super) fn record(&mut self, segment: &ToolMotionSegment) {
        let state = match segment.kind {
            SegmentKind::Rapid => ToolPathState::Rapid,
            SegmentKind::Feed if segment.laser_power > 0.0 => ToolPathState::LaserOn,
            SegmentKind::Feed if segment.extruder_delta_mm.iter().any(|delta| *delta > 0.0) => {
                ToolPathState::Extruding
            }
            SegmentKind::Feed if segment.spindle_target_rpm > 0.0 => ToolPathState::Cutting,
            SegmentKind::Feed | SegmentKind::Dwell => ToolPathState::Other,
        };
        if self.0.back().is_some_and(|last| last.sim_time_us > segment.t0.0) {
            self.clear();
        }
        for (time, position) in
            [(segment.t0, segment.from_machine.translation), (segment.t1, segment.to_machine.translation)]
        {
            let point = ToolPathPoint { sim_time_us: time.0, position_mm: position.to_array(), state };
            if self.0.back() == Some(&point) {
                continue;
            }
            if self.0.len() == HISTORY_POINTS {
                self.0.pop_front();
            }
            self.0.push_back(point);
        }
    }

    pub(super) fn encode(&self, from_us: u64, to_us: u64, max_points: usize) -> serde_json::Result<String> {
        let first = self.0.partition_point(|point| point.sim_time_us < from_us);
        let end = self.0.partition_point(|point| point.sim_time_us <= to_us);
        let available = end.saturating_sub(first);
        let count = available.min(max_points);
        let points = (0..count)
            .map(|index| {
                let offset = if count == 1 { available - 1 } else { index * (available - 1) / (count - 1) };
                self.0[first + offset]
            })
            .collect();
        serde_json::to_string(&ToolPath { points })
    }
}
