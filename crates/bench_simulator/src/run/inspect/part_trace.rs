//! Bounded history of executed tool motion in the part frame (plan improve-6 section 5), fed at the same
//! completed-segment call as the machine-frame `PathTrace`. Records are independent: the display never joins
//! neighbours, so a gap stays a gap. Totals cover every segment of the epoch, including expired ones.
use bench_machine::{SegmentKind, ToolMotionSegment};
use bench_types::api::ToolPathState;
use bench_types::inspection::{PartTracePage, PartTraceRecord};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Segment records kept.
pub(crate) const PART_TRACE_RECORDS: usize = 65_536;

/// The commanded process state of a segment, shared with the machine-frame trace.
pub(crate) fn segment_state(segment: &ToolMotionSegment) -> ToolPathState {
    match segment.kind {
        SegmentKind::Rapid => ToolPathState::Rapid,
        SegmentKind::Feed if segment.laser_power > 0.0 => ToolPathState::LaserOn,
        SegmentKind::Feed if segment.extruder_delta_mm.iter().any(|delta| *delta > 0.0) => {
            ToolPathState::Extruding
        }
        SegmentKind::Feed if segment.spindle_target_rpm > 0.0 => ToolPathState::Cutting,
        SegmentKind::Feed | SegmentKind::Dwell => ToolPathState::Other,
    }
}

/// Longest time after its last extruder step a move keeps the extruding state, µs. Extruder steps are coarse
/// next to motion segments (one step per 0.2-0.3 mm of a typical printed line against 5 ms segments), so most
/// segments in the middle of an extruding line contain no extruder step of their own, and the segmenter calls
/// such a segment a rapid because nothing was active inside it.
const EXTRUDE_HOLD_US: u64 = 200_000;
/// The hold also ends after this many intervals between the last two extruder steps.
const EXTRUDE_HOLD_INTERVALS: u64 = 3;
/// A step-free move continues the extrusion only while it keeps the extruding direction within 30°.
const SAME_DIRECTION_COS: f64 = 0.866;

/// Labels segments with their process state, carrying the extruding state across the step-free segments of
/// one extruding line. A retraction, a dwell, a turn away from the extruding direction or a pause longer than
/// a few extruder steps ends it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct SegmentStates {
    last_step_us: Option<u64>,
    held_until_us: u64,
    direction: Option<[f64; 3]>,
}

impl SegmentStates {
    pub(crate) fn state(&mut self, segment: &ToolMotionSegment) -> ToolPathState {
        let raw = segment_state(segment);
        let travel = segment.to.translation - segment.from.translation;
        let direction = (travel.length() > 1e-9).then(|| travel.normalize().to_array());
        if segment.extruder_delta_mm.iter().any(|delta| *delta > 0.0) {
            let at = segment.t1.0;
            let interval = self.last_step_us.map_or(EXTRUDE_HOLD_US, |last| at.saturating_sub(last));
            self.last_step_us = Some(at);
            let hold = interval.saturating_mul(EXTRUDE_HOLD_INTERVALS).min(EXTRUDE_HOLD_US);
            self.held_until_us = at.saturating_add(hold);
            if direction.is_some() {
                self.direction = direction;
            }
            return raw;
        }
        let along = match (self.direction, direction) {
            (Some(held), Some(now)) => {
                held.iter().zip(now).map(|(a, b)| a * b).sum::<f64>() >= SAME_DIRECTION_COS
            }
            _ => false,
        };
        let continues = matches!(raw, ToolPathState::Other | ToolPathState::Rapid)
            && segment.kind != SegmentKind::Dwell
            && !segment.extruder_delta_mm.iter().any(|delta| *delta < 0.0)
            && self.last_step_us.is_some()
            && segment.t0.0 <= self.held_until_us
            && along;
        if continues {
            return ToolPathState::Extruding;
        }
        *self = Self::default();
        raw
    }
}

/// Why part of an epoch's history is unavailable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Partial {
    #[default]
    Complete,
    /// Records were evicted from the ring.
    Expired,
    /// Restored from a checkpoint written before the trace existed.
    Restored,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct PartTrace {
    records: VecDeque<PartTraceRecord>,
    next_sequence: u64,
    trace_epoch: u64,
    /// Workpiece identity the records belong to (`id`, epoch).
    identity: Option<(String, u32)>,
    first_t0_us: Option<u64>,
    last_t1_us: u64,
    total_tip_mm: f64,
    partial: Partial,
    /// Labels segments for this trace and the tool path; it outlives a new epoch and travels in checkpoints.
    labels: SegmentStates,
}

impl PartTrace {
    /// A trace restored from a checkpoint that did not carry one: empty and marked partial.
    pub(crate) fn restored_without_history() -> Self {
        Self { partial: Partial::Restored, ..Self::default() }
    }

    /// Start a new epoch: new part, reset or time running backwards.
    pub(crate) fn clear(&mut self) {
        let epoch = self.trace_epoch + 1;
        let labels = std::mem::take(&mut self.labels);
        *self = Self { trace_epoch: epoch, next_sequence: 0, labels, ..Self::default() };
    }

    /// The process state of a segment, carrying extrusion across step-free segments (see [`SegmentStates`]).
    pub(crate) fn label(&mut self, segment: &ToolMotionSegment) -> ToolPathState {
        self.labels.state(segment)
    }

    /// Record one completed segment with its own state (tests).
    #[cfg(test)]
    pub(crate) fn record(&mut self, segment: &ToolMotionSegment, identity: Option<(&str, u32)>) {
        self.record_as(segment, identity, segment_state(segment));
    }

    /// Record one completed segment of the workpiece `identity` (`None` without stock) labelled `category`.
    pub(crate) fn record_as(
        &mut self,
        segment: &ToolMotionSegment,
        identity: Option<(&str, u32)>,
        category: ToolPathState,
    ) {
        let owned = identity.map(|(id, epoch)| (id.to_owned(), epoch));
        if owned != self.identity || (self.first_t0_us.is_some() && segment.t0.0 < self.last_t1_us) {
            // A trace restored without history keeps saying so until a genuinely new epoch starts.
            let restored =
                self.partial == Partial::Restored && self.identity.is_none() && self.records.is_empty();
            self.clear();
            if restored {
                self.partial = Partial::Restored;
            }
            self.identity = owned;
        }
        let (from, to) = (segment.from.translation, segment.to.translation);
        let length = from.distance(to);
        if length.is_finite() {
            self.total_tip_mm += length;
        }
        self.first_t0_us.get_or_insert(segment.t0.0);
        self.last_t1_us = self.last_t1_us.max(segment.t1.0);
        if self.records.len() == PART_TRACE_RECORDS {
            self.records.pop_front();
            self.partial = Partial::Expired;
        }
        self.records.push_back(PartTraceRecord {
            sequence: self.next_sequence,
            segment_id: segment.id,
            t0_us: segment.t0.0,
            t1_us: segment.t1.0,
            from_mm: from.to_array(),
            to_mm: to.to_array(),
            category,
            dwell: segment.kind == SegmentKind::Dwell,
        });
        self.next_sequence += 1;
    }

    fn oldest(&self) -> u64 {
        self.records.front().map_or(self.next_sequence, |record| record.sequence)
    }

    /// A page: after a sequence (exclusive), before one (exclusive), or the newest `limit` records.
    ///
    /// # Errors
    /// Both cursors given, or a zero or oversized limit.
    pub(crate) fn page(
        &self,
        generation: u32,
        after: Option<u64>,
        before: Option<u64>,
        limit: u16,
    ) -> Result<PartTracePage, &'static str> {
        if after.is_some() && before.is_some() {
            return Err("give either after or before, not both");
        }
        if !(1..=bench_types::inspection::MAX_TRACE_PAGE).contains(&limit) {
            return Err("limit must be 1 to 4096");
        }
        let limit = usize::from(limit);
        let oldest = self.oldest();
        let index = |sequence: u64| usize::try_from(sequence.saturating_sub(oldest)).unwrap_or(usize::MAX);
        let (range, gap) = match (after, before) {
            (Some(after), _) => {
                let start = index(after.saturating_add(1)).min(self.records.len());
                (start..(start + limit).min(self.records.len()), after.saturating_add(1) < oldest)
            }
            (_, Some(before)) => {
                let end = index(before).min(self.records.len());
                (end.saturating_sub(limit)..end, end.saturating_sub(limit) == 0 && oldest > 0)
            }
            (None, None) => {
                let end = self.records.len();
                (end.saturating_sub(limit)..end, false)
            }
        };
        let partial_reason = match self.partial {
            Partial::Complete => None,
            Partial::Expired => Some("expired".to_owned()),
            Partial::Restored => Some("restored".to_owned()),
        };
        Ok(PartTracePage {
            generation,
            trace_epoch: self.trace_epoch,
            oldest_sequence: oldest,
            next_sequence: self.next_sequence,
            gap: gap || (range.start == 0 && self.partial == Partial::Restored && before.is_some()),
            partial_reason,
            records: self.records.range(range).cloned().collect(),
            elapsed_us: self.first_t0_us.map_or(0, |first| self.last_t1_us.saturating_sub(first)),
            total_tip_mm: self.total_tip_mm,
        })
    }
}

#[cfg(test)]
#[allow(clippy::float_cmp)] // poses are exact copies of the inputs
mod tests {
    use super::*;
    use bench_types::{Isometry3, SimTime};
    use glam::DVec3;

    fn pose(x: f64, y: f64, z: f64) -> Isometry3 {
        Isometry3 { rotation: glam::DQuat::IDENTITY, translation: DVec3::new(x, y, z) }
    }

    /// A feed in the part frame while the machine-frame tool stays at the origin.
    fn segment(
        id: u64,
        t: (u64, u64),
        from: Isometry3,
        to: Isometry3,
        kind: SegmentKind,
    ) -> ToolMotionSegment {
        let still = pose(0.0, 0.0, 0.0);
        ToolMotionSegment {
            id,
            t0: SimTime(t.0),
            t1: SimTime(t.1),
            from,
            to,
            from_machine: still,
            to_machine: still,
            kind,
            tool: None,
            assembly_id: None,
            spindle_rpm: 0.0,
            spindle_target_rpm: 12_000.0,
            spindle_turns: [0.0; 2],
            spindle_command_time: SimTime(0),
            spindle_counterclockwise: false,
            extruder_rate_mm_s: std::iter::empty().collect(),
            laser_power: 0.0,
            pen_down: None,
            extruder_delta_mm: std::iter::empty().collect(),
            hotend_c: std::iter::empty().collect(),
            bed_c: None,
            max_deviation_mm: 0.0,
        }
    }

    const PIECE: Option<(&str, u32)> = Some(("stock", 1));

    fn speed_mm_min(record: &PartTraceRecord) -> Option<f64> {
        let length = DVec3::from_array(record.from_mm).distance(DVec3::from_array(record.to_mm));
        let elapsed = record.t1_us - record.t0_us;
        (elapsed > 0).then(|| 60_000_000.0 * length / elapsed as f64)
    }

    #[test]
    fn feed_dwell_and_return_give_the_plan_totals() {
        let mut trace = PartTrace::default();
        let (a, b) = (pose(0.0, 0.0, 0.0), pose(3.0, 4.0, 0.0));
        trace.record(&segment(1, (0, 500_000), a, b, SegmentKind::Feed), PIECE);
        trace.record(&segment(2, (500_000, 1_500_000), b, b, SegmentKind::Dwell), PIECE);
        trace.record(&segment(3, (1_500_000, 1_750_000), b, a, SegmentKind::Feed), PIECE);
        let page = trace.page(7, None, None, 4096).unwrap();
        assert!((page.total_tip_mm - 10.0).abs() < 1e-9);
        assert_eq!(page.elapsed_us, 1_750_000);
        let speeds: Vec<_> = page.records.iter().map(speed_mm_min).collect();
        assert!((speeds[0].unwrap() - 600.0).abs() < 1e-9);
        assert!(page.records[1].dwell && speeds[1] == Some(0.0));
        assert!((speeds[2].unwrap() - 1200.0).abs() < 1e-9);
        assert_eq!(page.records[0].category, ToolPathState::Cutting);
        // Asking again after the second record returns only the third: no duplicate.
        let again = trace.page(7, Some(1), None, 4096).unwrap();
        assert_eq!(again.records.len(), 1);
        assert_eq!(again.records[0].sequence, 2);
        assert!(!again.gap && again.partial_reason.is_none());
    }

    #[test]
    fn a_moving_table_is_part_relative_travel() {
        let mut trace = PartTrace::default();
        // The table moves +10 mm in X in one second; the tool, fixed in the machine, travels -10 mm on the part.
        trace.record(
            &segment(1, (0, 1_000_000), pose(0.0, 0.0, 5.0), pose(-10.0, 0.0, 5.0), SegmentKind::Feed),
            PIECE,
        );
        let page = trace.page(1, None, None, 10).unwrap();
        assert!((page.total_tip_mm - 10.0).abs() < 1e-9);
        assert!((speed_mm_min(&page.records[0]).unwrap() - 600.0).abs() < 1e-9);
        assert_eq!(page.records[0].to_mm, [-10.0, 0.0, 5.0]);
    }

    #[test]
    fn a_zero_duration_jump_has_unknown_speed() {
        let mut trace = PartTrace::default();
        trace
            .record(&segment(1, (5, 5), pose(0.0, 0.0, 0.0), pose(1.0, 0.0, 0.0), SegmentKind::Rapid), PIECE);
        let page = trace.page(1, None, None, 10).unwrap();
        assert_eq!(speed_mm_min(&page.records[0]), None);
        assert!((page.total_tip_mm - 1.0).abs() < 1e-12);
    }

    #[test]
    fn eviction_keeps_totals_and_reports_a_gap() {
        let mut trace = PartTrace::default();
        let count = PART_TRACE_RECORDS as u64 + 10;
        for i in 0..count {
            let x = i as f64;
            trace.record(
                &segment(
                    i,
                    (i * 10, i * 10 + 10),
                    pose(x, 0.0, 0.0),
                    pose(x + 1.0, 0.0, 0.0),
                    SegmentKind::Feed,
                ),
                PIECE,
            );
        }
        let page = trace.page(1, Some(0), None, 16).unwrap();
        assert!(page.gap, "records 1 to 9 expired");
        assert_eq!(page.oldest_sequence, 10);
        assert_eq!(page.records[0].sequence, 10);
        assert_eq!(page.partial_reason.as_deref(), Some("expired"));
        assert!((page.total_tip_mm - count as f64).abs() < 1e-6, "totals include expired records");
        assert_eq!(page.elapsed_us, count * 10);
        let older = trace.page(1, None, Some(12), 16).unwrap();
        assert_eq!(older.records.iter().map(|r| r.sequence).collect::<Vec<_>>(), vec![10, 11]);
        assert!(older.gap);
        assert!(trace.page(1, Some(1), Some(2), 16).is_err());
        assert!(trace.page(1, None, None, 0).is_err());
    }

    #[test]
    fn new_part_and_backward_time_start_a_new_epoch() {
        let mut trace = PartTrace::default();
        let (a, b) = (pose(0.0, 0.0, 0.0), pose(1.0, 0.0, 0.0));
        trace.record(&segment(1, (100, 200), a, b, SegmentKind::Feed), PIECE);
        let first = trace.page(1, None, None, 10).unwrap().trace_epoch;
        trace.record(&segment(2, (50, 60), b, a, SegmentKind::Feed), PIECE);
        let page = trace.page(1, None, None, 10).unwrap();
        assert_ne!(page.trace_epoch, first);
        assert_eq!(page.records.len(), 1);
        trace.record(&segment(3, (60, 70), a, b, SegmentKind::Feed), Some(("other", 1)));
        let other = trace.page(1, None, None, 10).unwrap();
        assert_ne!(other.trace_epoch, page.trace_epoch);
        assert!((other.total_tip_mm - 1.0).abs() < 1e-12);
    }

    #[test]
    fn a_legacy_restore_is_labelled() {
        let trace = PartTrace::restored_without_history();
        let page = trace.page(1, None, None, 10).unwrap();
        assert_eq!(page.partial_reason.as_deref(), Some("restored"));
        let bytes = postcard::to_stdvec(&trace).unwrap();
        let back: PartTrace = postcard::from_bytes(&bytes).unwrap();
        assert_eq!(back.page(1, None, None, 10).unwrap(), page);
    }

    #[test]
    fn an_extruding_line_stays_extruding_between_its_extruder_steps() {
        // A line along +X at 10 mm/s in 5 ms segments, with an extruder step every 20 ms.
        let at = |id, t0: u64, x: f64, dx: f64, kind, delta: f64| {
            let mut s = segment(id, (t0, t0 + 5_000), pose(x, 0.0, 0.0), pose(x + dx, 0.0, 0.0), kind);
            s.spindle_target_rpm = 0.0;
            s.extruder_delta_mm = std::iter::once(delta).collect();
            s
        };
        let (rapid, feed) = (SegmentKind::Rapid, SegmentKind::Feed);
        let mut states = SegmentStates::default();
        let mut label = |s: &ToolMotionSegment| states.state(s);
        assert_eq!(label(&at(1, 0, 0.0, 0.05, rapid, 0.0)), ToolPathState::Rapid, "nothing fed yet");
        assert_eq!(label(&at(2, 5_000, 0.05, 0.05, feed, 0.01)), ToolPathState::Extruding);
        assert_eq!(label(&at(3, 10_000, 0.1, 0.05, rapid, 0.0)), ToolPathState::Extruding, "between steps");
        assert_eq!(label(&at(4, 25_000, 0.15, 0.05, feed, 0.01)), ToolPathState::Extruding);
        assert_eq!(label(&at(5, 30_000, 0.2, 0.05, rapid, 0.0)), ToolPathState::Extruding);
        assert_eq!(
            label(&at(6, 35_000, 0.25, -0.05, rapid, 0.0)),
            ToolPathState::Rapid,
            "a turn back ends it"
        );
        assert_eq!(label(&at(7, 40_000, 0.2, 0.05, rapid, 0.0)), ToolPathState::Rapid);
        assert_eq!(label(&at(8, 45_000, 0.25, 0.05, feed, 0.01)), ToolPathState::Extruding);
        assert_eq!(label(&at(9, 65_000, 0.3, 0.05, feed, 0.01)), ToolPathState::Extruding);
        assert_eq!(
            label(&at(10, 120_000, 0.35, 0.05, rapid, 0.0)),
            ToolPathState::Extruding,
            "within 3 steps"
        );
        assert_eq!(label(&at(11, 200_000, 0.4, 0.05, rapid, 0.0)), ToolPathState::Rapid, "a pause ends it");
        assert_eq!(label(&at(12, 205_000, 0.45, 0.05, feed, 0.01)), ToolPathState::Extruding);
        assert_eq!(
            label(&at(13, 210_000, 0.5, 0.05, feed, -0.5)),
            ToolPathState::Other,
            "a retraction ends it"
        );
        assert_eq!(label(&at(14, 215_000, 0.55, 0.05, rapid, 0.0)), ToolPathState::Rapid);
        assert_eq!(label(&at(15, 220_000, 0.6, 0.05, feed, 0.01)), ToolPathState::Extruding);
        assert_eq!(
            label(&at(16, 225_000, 0.65, 0.0, SegmentKind::Dwell, 0.0)),
            ToolPathState::Other,
            "a dwell"
        );
        assert_eq!(label(&at(17, 230_000, 0.65, 0.05, rapid, 0.0)), ToolPathState::Rapid);
    }
}
