//! The machine's fixed obstacles as the processes see them, and the pause a collision may ask for.
use super::WorkpieceHost;
use bench_processes::mill::holder::FixtureBox;
use bench_types::warning::CollisionEvidence;
use glam::DVec3;

impl WorkpieceHost {
    /// Takes the machine's fixtures and table (`process_setup::fixtures`); the processes restart.
    pub fn set_fixtures(&mut self, (boxes, table): (Vec<FixtureBox>, bool)) {
        self.fixtures = (boxes, None);
        self.params.table = table;
        self.restart_processes();
        self.fixtures.1 = None;
    }

    /// Fixed clearances in chuck coordinates. The tailstock normally parks
    /// beyond travel. Fitting a centre or taper brings its nose up to the face.
    pub(super) fn fit_lathe(&mut self, fittings: &[String]) {
        self.fixtures.0.retain(|b| !b.id.starts_with("lathe:"));
        for id in fittings {
            let (start, end, radius) = match id.as_str() {
                "rotary_holding_live_centre" | "rotary_holding_dead_centre" => (198., 240., 8.),
                "lathe_tooling_drill_chuck_on_taper" => (200., 240., 21.),
                "lathe_tooling_tap_guide" | "lathe_tooling_die_holder" => (198., 240., 12.),
                "lathe_tooling_carriage_stop" => (0., 55., 100.),
                "rotary_holding_steady_rest" => (86., 114., 55.),
                "rotary_holding_4_jaw_chuck" | "lathe_tooling_jaw_set" => (0., 19., 70.),
                "lathe_tooling_centre_height_gauge" => (184., 204., 44.),
                "lathe_tooling_chuck_key" => (0., 240., 100.),
                _ => continue,
            };
            self.fixtures.0.push(FixtureBox {
                id: format!("lathe:{id}"),
                min: DVec3::new(-radius, -radius, start),
                max: DVec3::new(radius, radius, end),
            });
        }
        self.fixtures.1 = None;
    }

    /// Whether a process asked for a pause since the last call.
    pub fn take_pause(&mut self) -> bool {
        std::mem::take(&mut self.pause_requested)
    }

    /// Evidence for the collision warnings returned since the last call, in order.
    pub fn take_collisions(&mut self) -> Vec<CollisionEvidence> {
        std::mem::take(&mut self.collisions)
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

/// Moves process evidence from stock coordinates to the part frame, keeping a point only with its frame.
pub(super) fn part_frame(
    evidence: &mut Vec<CollisionEvidence>,
    origin: DVec3,
) -> impl Iterator<Item = CollisionEvidence> + '_ {
    evidence.drain(..).map(move |mut item| {
        item.part_position_mm = item.part_position_mm.map(|p| (DVec3::from_array(p) + origin).to_array());
        item
    })
}
