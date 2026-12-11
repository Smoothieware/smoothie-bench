//! Exact playback density and the live/recorded pacing annotations shown on it.
use crate::timeline_counts::TimelineCounts;
use bench_ingest::event::{BenchEvent, BenchEventKind};
use bench_ingest::sbrec::{HoldEnd, HoldUpdate};
use bench_types::resolution::FlowCause;
use bench_types::timeline::{DensityBin, MarkerKind, PlaybackDensity, TimelineMarker};
use std::collections::BTreeMap;

#[derive(Debug, Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Timeline {
    counts: TimelineCounts,
    generations: BTreeMap<u8, u32>,
    #[serde(with = "crate::state_json")]
    markers: Vec<TimelineMarker>,
    active_holds: BTreeMap<FlowCause, OpenHold>,
    hold_updates: Vec<HoldUpdate>,
    next_hold_serial: u64,
    #[serde(skip)]
    wall_us: u64,
}

#[derive(Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
struct OpenHold {
    serial: u64,
    sim_time_us: u64,
    // A prior process's monotonic clock cannot be compared to this process's.
    #[serde(skip)]
    wall_us: Option<u64>,
}

impl Timeline {
    pub(crate) fn record(&mut self, event: &BenchEvent) {
        let time = event.time.0;
        self.counts.record(time, matches!(event.kind, BenchEventKind::Step { .. }));
        if self.generations.insert(event.board, event.generation).is_some_and(|old| old != event.generation) {
            self.mark(MarkerKind::BoardRestart, time, format!("board{}:{}", event.board, event.generation));
        }
        if let BenchEventKind::ToolSelected { tool } = event.kind {
            self.mark(MarkerKind::ToolChange, time, format!("t{tool}"));
        }
    }

    pub(crate) fn mark(&mut self, kind: MarkerKind, sim_time_us: u64, reference: String) {
        self.markers.push(TimelineMarker {
            kind,
            sim_time_us,
            reference,
            until_us: None,
            label: None,
            wall_duration_us: None,
            is_truncated: None,
        });
    }

    pub(crate) fn set_wall_us(&mut self, wall_us: u64) {
        self.wall_us = wall_us;
    }

    pub(crate) fn holds(&mut self, time: u64, wall_us: u64, causes: &[FlowCause]) {
        self.set_wall_us(wall_us);
        self.active_holds.retain(|&cause, start| {
            if causes.contains(&cause) {
                return true;
            }
            let end = HoldEnd {
                wall_duration_us: wall_us.saturating_sub(start.wall_us.unwrap_or(wall_us)),
                is_truncated: false,
            };
            self.markers.push(hold_marker(cause, start.sim_time_us, Some(time), Some(end)));
            self.hold_updates.push(HoldUpdate {
                serial: start.serial,
                cause,
                sim_time_us: time,
                end: Some(end),
            });
            false
        });
        for &cause in causes {
            self.active_holds.entry(cause).or_insert_with(|| {
                let serial = self.next_hold_serial;
                self.next_hold_serial = serial.saturating_add(1);
                self.hold_updates.push(HoldUpdate { serial, cause, sim_time_us: time, end: None });
                OpenHold { serial, sim_time_us: time, wall_us: Some(wall_us) }
            });
        }
    }

    pub(crate) fn take_hold_updates(&mut self) -> Vec<HoldUpdate> {
        std::mem::take(&mut self.hold_updates)
    }

    pub(crate) fn hold_starts(&self) -> impl Iterator<Item = HoldUpdate> + '_ {
        self.active_holds.iter().map(|(&cause, start)| HoldUpdate {
            serial: start.serial,
            cause,
            sim_time_us: start.sim_time_us,
            end: None,
        })
    }

    pub(crate) fn hold_cutoff(&self, time: u64, wall_us: u64) -> impl Iterator<Item = HoldUpdate> + '_ {
        self.active_holds.iter().filter_map(move |(&cause, start)| {
            Some(HoldUpdate {
                serial: start.serial,
                cause,
                sim_time_us: time,
                end: Some(HoldEnd {
                    wall_duration_us: wall_us.saturating_sub(start.wall_us?),
                    is_truncated: true,
                }),
            })
        })
    }

    pub(crate) fn restore_hold(&mut self, update: HoldUpdate) {
        let HoldUpdate { serial, cause, sim_time_us, end } = update;
        self.next_hold_serial = self.next_hold_serial.max(serial.saturating_add(1));
        if let Some(end) = end {
            if self.active_holds.get(&cause).is_some_and(|start| start.serial == serial) {
                let start = self.active_holds.remove(&cause).expect("matched hold start");
                self.markers.push(hold_marker(cause, start.sim_time_us, Some(sim_time_us), Some(end)));
            }
        } else if self.active_holds.get(&cause).is_none_or(|start| start.serial != serial) {
            // A second start can follow a crash or a lost recording entry.
            let open = OpenHold { serial, sim_time_us, wall_us: None };
            if let Some(previous) = self.active_holds.insert(cause, open) {
                self.markers.push(hold_marker(cause, previous.sim_time_us, Some(previous.sim_time_us), None));
            }
        }
    }

    pub(crate) fn close_interrupted_holds(&mut self) {
        for (cause, start) in std::mem::take(&mut self.active_holds) {
            self.markers.push(hold_marker(cause, start.sim_time_us, Some(start.sim_time_us), None));
        }
    }

    pub(crate) fn density(
        &self,
        recording: Option<&Self>,
        warnings: &[TimelineMarker],
        from_us: u64,
        to_us: u64,
        bins: u16,
    ) -> PlaybackDensity {
        let span = to_us - from_us;
        let bin_us = span.div_ceil(u64::from(bins)).max(1);
        let count = u64::from(bins).min(span.saturating_add(1)) as usize;
        let mut bins = vec![DensityBin::default(); count];
        recording.unwrap_or(self).counts.density(from_us, to_us, bin_us, &mut bins);
        let recorded = recording.into_iter().flat_map(|timeline| timeline.markers.iter());
        let mut markers: Vec<_> = self
            .markers
            .iter()
            .chain(recorded)
            .chain(warnings)
            .filter(|m| m.sim_time_us <= to_us && m.until_us.unwrap_or(m.sim_time_us) >= from_us)
            .cloned()
            .collect();
        markers.extend(self.active_holds.iter().filter(|(_, start)| start.sim_time_us <= to_us).map(
            |(&cause, start)| {
                let mut marker = hold_marker(cause, start.sim_time_us, None, None);
                marker.wall_duration_us = start.wall_us.map(|wall| self.wall_us.saturating_sub(wall));
                marker
            },
        ));
        markers.sort_by_key(|marker| marker.sim_time_us);
        PlaybackDensity { from_us, to_us, bin_us, bins, markers }
    }
}

fn hold_marker(cause: FlowCause, start: u64, until_us: Option<u64>, end: Option<HoldEnd>) -> TimelineMarker {
    TimelineMarker {
        kind: MarkerKind::Held,
        sim_time_us: start,
        until_us: until_us.map(|time| time.max(start)),
        reference: cause.as_str().to_owned(),
        label: None,
        wall_duration_us: end.map(|end| end.wall_duration_us),
        is_truncated: until_us.filter(|_| end.is_none_or(|end| end.is_truncated)).map(|_| true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bench_types::{ActuatorId, SimTime};

    #[test]
    fn query_includes_endpoints_and_intersecting_holds() {
        let mut timeline = Timeline::default();
        let mut event = BenchEvent {
            ordinal: 0,
            board: 0,
            generation: 1,
            time: SimTime(10),
            kind: BenchEventKind::Step { actuator: ActuatorId(0), positive: true },
        };
        timeline.record(&event);
        event.time = SimTime(12);
        event.kind = BenchEventKind::ToolSelected { tool: 2 };
        timeline.record(&event);
        event.time = SimTime(20);
        event.generation = 2;
        event.kind = BenchEventKind::DeclarationsReset;
        timeline.record(&event);
        timeline.holds(7, 100, &[FlowCause::UserPause]);
        timeline.holds(11, 900, &[]);
        timeline.holds(18, 901, &[FlowCause::QueueHighWater]);
        timeline.holds(18, 1200, &[FlowCause::QueueHighWater]);
        let data = timeline.density(None, &[], 10, 20, 2);
        assert_eq!(data.bin_us, 5);
        assert_eq!(data.bins, [DensityBin { steps: 1, records: 2 }, DensityBin { steps: 0, records: 1 }]);
        assert_eq!(
            data.markers
                .iter()
                .map(|m| (m.kind, m.sim_time_us, m.until_us, m.reference.as_str(), m.wall_duration_us))
                .collect::<Vec<_>>(),
            [
                (MarkerKind::Held, 7, Some(11), "user_pause", Some(800)),
                (MarkerKind::ToolChange, 12, None, "t2", None),
                (MarkerKind::Held, 18, None, "queue_high_water", Some(299)),
                (MarkerKind::BoardRestart, 20, None, "board0:2", None),
            ]
        );
        let point = timeline.density(None, &[], 20, 20, 2000);
        assert_eq!(point.bins, [DensityBin { steps: 0, records: 1 }]);
    }

    #[test]
    fn a_missing_start_does_not_assign_the_wrong_wall_duration() {
        let cause = FlowCause::UserPause;
        let mut replay = Timeline::default();
        replay.restore_hold(HoldUpdate { serial: 1, cause, sim_time_us: 4, end: None });
        replay.restore_hold(HoldUpdate {
            serial: 2,
            cause,
            sim_time_us: 4,
            end: Some(HoldEnd { wall_duration_us: 100, is_truncated: false }),
        });
        replay.close_interrupted_holds();
        let data = replay.density(None, &[], 4, 4, 1);
        assert_eq!(data.markers.len(), 1);
        assert_eq!(data.markers[0].wall_duration_us, None);
        assert_eq!(data.markers[0].is_truncated, Some(true));
    }

    #[test]
    fn restores_completed_and_interrupted_holds_at_the_same_simulated_time() {
        let mut live = Timeline::default();
        let mut replay = Timeline::default();
        live.holds(12, 100, &[FlowCause::UserPause, FlowCause::MemoryBudget]);
        live.holds(12, 1_002_000, &[FlowCause::MemoryBudget]);
        for update in live.take_hold_updates() {
            replay.restore_hold(update);
        }
        replay.close_interrupted_holds();
        let result = replay.density(None, &[], 12, 12, 1);
        assert_eq!(result.markers.len(), 2);
        assert_eq!(result.markers[0].wall_duration_us, Some(1_001_900));
        assert_eq!(result.markers[0].until_us, Some(12));
        assert_eq!(result.markers[1].wall_duration_us, None);
        assert_eq!(result.markers[1].is_truncated, Some(true));
    }
}
