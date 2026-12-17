//! Replay settings of a [`Simulation`]: speed, probe answer pacing and recorded holds.
use super::Simulation;

impl Simulation {
    /// Marks this simulation as a replay of a recording.
    #[doc(hidden)]
    pub fn configure_replay_speed(&mut self, speed: Option<f64>) {
        self.is_replay = true;
        self.is_unpaced = speed.is_none();
        self.speed = speed.unwrap_or(1.0);
    }

    pub(crate) fn configure_probe_answer_replay(&mut self, pacing: Option<bench_types::api::ProbePacing>) {
        self.replay_probe_pacing = pacing;
    }

    pub(crate) fn timeline(&mut self) -> &mut crate::timeline::Timeline {
        &mut self.timeline
    }

    pub(crate) fn recording_hold_starts(&self) -> impl Iterator<Item = bench_ingest::sbrec::HoldUpdate> + '_ {
        self.timeline.hold_starts()
    }

    pub(crate) fn recording_hold_cutoff(
        &self,
        wall_us: u64,
    ) -> impl Iterator<Item = bench_ingest::sbrec::HoldUpdate> + '_ {
        let sim_time = self.boards.first().map_or(0, |board| board.sim_time_us);
        self.timeline.hold_cutoff(sim_time, wall_us)
    }

    pub(crate) fn probe_pacing_mode(&self) -> bench_types::api::ProbePacing {
        self.probe_pacing_mode
    }

    pub(crate) fn replay_speed(&self) -> Option<f64> {
        (!self.is_unpaced).then_some(self.speed)
    }
}
