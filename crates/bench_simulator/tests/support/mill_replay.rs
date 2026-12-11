//! Replays of the real-firmware face-and-pocket recording (`fixtures/streams/fw_face_pocket.sbrec.zst`,
//! program in `crates/bench_boards/tests/face_pocket_live.rs`) through `Simulation` and `MillProcess` over a
//! 12 x 12 x 5 mm stock placed relative to the tool tip, with every `MILL_*` warning recorded. Shared by the
//! I6 test (`safety_levels.rs`) and the screening bench (`benches/screening.rs`).
#![allow(dead_code)]
use bench_config::{machine_template, BoardDefinition, PortMap, SdBacking, SimulatorSetup};
use bench_ingest::event::BenchEvent;
use bench_ingest::pipeline::PipelineItem;
use bench_ingest::replay::{replay, ReplayMode};
use bench_ingest::sbrec;
use bench_simulator::run::Simulation;
use bench_types::snapshot::ControlCommand;
use bench_types::{BoardId, LogEvent, RecordingLogger};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const MACHINE: &str = "mill_3axis_300";

/// The recording's events.
pub fn events() -> Vec<BenchEvent> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/streams/fw_face_pocket.sbrec.zst");
    let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    replay(&sbrec::read(data.as_slice()).expect("fixture parses"), ReplayMode::AsFastAsPossible).events
}

/// What one replay reported.
pub struct Run {
    /// `(code, message)` of every `MILL_*` warning raised, in order.
    pub warnings: Vec<(String, String)>,
    /// Levels in use in the stock before and after the replay.
    pub levels: (Vec<i8>, Vec<i8>),
    /// Wall time of feeding the events (segment processing, edits and checks).
    pub wall: Duration,
    /// Workpiece checksum at the end.
    pub checksum: u64,
}

/// Replays the program over a 12 x 12 x 5 mm stock whose top is `top_mm` above the tool tip's start height
/// (X from the tip, Y centred on it), in `mode` (`full` or `optimized`), with `threads` edit threads.
pub fn run(events: &[BenchEvent], mode: &str, top_mm: f64, threads: usize) -> Run {
    let def = machine_template(MACHINE).unwrap().definition().unwrap();
    let board = BoardDefinition {
        board_id: BoardId::from_index(0),
        machine_id: def.machine_id.clone(),
        name: "Board 0".into(),
        sd: SdBacking::Folder,
        ports: PortMap { bind: "127.0.0.1".into(), redirects: Vec::new() },
        mac: None,
        autostart: false,
    };
    let json =
        SimulatorSetup { machine_revision: None, boards: vec![board], definition: def }.to_json().unwrap();
    let logger = Arc::new(RecordingLogger::default());
    let mut sim = Simulation::new(MACHINE, 1, logger.clone());
    sim.host_mut().set_threads(threads);
    sim.configure(MACHINE, 1, &json);
    assert_eq!(sim.attach("board0", events[0].generation), Some(0));
    let tip = sim.machine_state().expect("configured").tool_in_part.translation;
    let stock = serde_json::json!({
        "id": "stock",
        "name": "Face and pocket stock",
        "shape": { "kind": "box", "size_mm": [12.0, 12.0, 5.0] },
        "origin_in_machine_mm": [tip.x, tip.y - 6.0, tip.z + top_mm - 5.0],
        "material": "aluminium_6061",
        "pitch_mm": 0.1,
        "resolution_mode": mode,
    });
    sim.command(&ControlCommand::CreateWorkpiece(stock.to_string()), 0).expect("stock created");
    let levels = |sim: &mut Simulation| {
        sim.host_mut().workpiece().expect("workpiece").cell_levels().levels_in_use().collect::<Vec<_>>()
    };
    let before = levels(&mut sim);
    let started = Instant::now();
    for part in events.chunks(256) {
        sim.on_item(PipelineItem::Events(part.to_vec()));
    }
    sim.on_idle();
    sim.flush_motion();
    let wall = started.elapsed();
    let after = levels(&mut sim);
    let checksum = sim.host_mut().workpiece().expect("workpiece").checksum();
    let warnings = logger
        .events()
        .into_iter()
        .filter_map(|(_, e)| match e {
            LogEvent::ProcessWarning { code, message, .. } if code.starts_with("MILL_") => {
                Some((code, message))
            }
            _ => None,
        })
        .collect();
    Run { warnings, levels: (before, after), wall, checksum }
}

/// The `MILL_SPINDLE_NOT_AT_SPEED` messages of a run.
pub fn not_at_speed(run: &Run) -> Vec<&str> {
    run.warnings
        .iter()
        .filter(|(code, _)| code == "MILL_SPINDLE_NOT_AT_SPEED")
        .map(|(_, m)| m.as_str())
        .collect()
}
