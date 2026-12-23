//! Synthetic constant-speed pneumatic travel on the pilot fork rack.
//! Position uses integer microseconds of travel, so reversing a command or
//! changing the board grant size cannot accumulate rounding error.
use super::{Machine, SimTime};

const FULL_US: u64 = 50_000;

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Stroke {
    pub(super) opening: bool,
    position: u64,
    pub(super) since: SimTime,
}

impl Stroke {
    pub(crate) fn end(self) -> SimTime {
        SimTime(self.since.0.saturating_add(self.remaining()))
    }

    fn remaining(self) -> u64 {
        if self.opening { FULL_US - self.position } else { self.position }
    }

    fn at(self, now: SimTime) -> u64 {
        let travel = now.saturating_since(self.since).0.min(self.remaining());
        if self.opening { self.position + travel } else { self.position - travel }
    }

    pub(super) fn rebase(&mut self, previous: SimTime) {
        self.position = self.at(previous);
        self.since = SimTime::ZERO;
    }

    pub(crate) fn valid(self) -> bool {
        self.position <= FULL_US
    }
}

impl Machine {
    pub(super) fn command_stroke(&mut self, opening: bool, time: SimTime, id: &str) {
        let target = self.atc.stroke.map_or(self.atc.open, |s| s.opening);
        if opening == target {
            return;
        }
        let position = self.atc.stroke.map_or(u64::from(self.atc.open) * FULL_US, |s| s.at(time));
        let stroke = Stroke { opening, position, since: time };
        self.atc.stroke = (stroke.remaining() != 0).then_some(stroke);
        self.publish_stroke();
        self.sync_tool_changer(id, time);
    }

    pub(crate) fn publish_stroke(&mut self) {
        self.state.drawbar_fraction = self.atc.stroke.map_or(f64::from(u8::from(self.atc.open)), |s| {
            s.at(self.state.time) as f64 / FULL_US as f64
        });
    }

    /// Settle the prior command before applying a board edge at the same time.
    pub(crate) fn advance_changer(&mut self, now: SimTime) {
        self.advance_stroke(now);
        // A board can remain idle for the entire feedback timeout. A large
        // grant can also cover both the closing stroke and its deadline.
        if self.atc.present_deadline.is_some_and(|deadline| deadline <= now) {
            if let Some(changer) = self.changer() {
                self.check_tool_present(&changer, now);
            }
        }
    }

    fn advance_stroke(&mut self, now: SimTime) {
        let Some(stroke) = self.atc.stroke else { return };
        let end = stroke.end();
        if now < end {
            self.state.drawbar_fraction = stroke.at(now) as f64 / FULL_US as f64;
            return;
        }
        if self.pose_dirty {
            self.refresh_pose();
        }
        self.state.time = end;
        self.atc.stroke = None;
        if let Some(changer) = self.changer() {
            self.finish_drawbar(&changer, stroke.opening, end);
            self.publish_stroke();
            self.sync_tool_changer(&changer.peripheral_id, end);
            self.update_tool_state(end);
        }
    }
}
