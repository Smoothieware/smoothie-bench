//! The machine's fixed obstacles as the processes see them, and the pause a collision may ask for.
use super::WorkpieceHost;
use crate::process_setup;
use bench_processes::mill::holder::FixtureBox;
use glam::DVec3;

impl WorkpieceHost {
    /// Takes the machine's fixtures and table (`process_setup::fixtures`); the processes restart.
    pub fn set_fixtures(&mut self, (boxes, table): (Vec<FixtureBox>, bool)) {
        self.fixtures = (boxes, None);
        self.params.table = table;
        self.dispatcher =
            process_setup::dispatcher(&self.params, &self.extruders, &self.lasers, &self.libraries);
        self.fixtures.1 = None;
    }

    /// Whether a process asked for a pause since the last call.
    pub fn take_pause(&mut self) -> bool {
        std::mem::take(&mut self.pause_requested)
    }

    /// Hands the fixtures to the processes in a frame whose origin is `origin` in the part frame.
    pub(super) fn place_fixtures(&mut self, origin: DVec3) {
        if self.fixtures.1 == Some(origin) {
            return;
        }
        let moved: Vec<FixtureBox> = self
            .fixtures
            .0
            .iter()
            .map(|b| FixtureBox { id: b.id.clone(), min: b.min - origin, max: b.max - origin })
            .collect();
        self.dispatcher.set_fixtures(&moved);
        self.fixtures.1 = Some(origin);
    }
}
