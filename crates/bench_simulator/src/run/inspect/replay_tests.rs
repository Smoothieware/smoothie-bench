//! Plan improve-6 acceptance: identical input replayed with inspection on and off. The real-firmware
//! face-and-pocket recording is replayed twice; the second replay answers a section, baseline, classification
//! and trace query after every chunk of events. The stock checksum, removed volume and version must match,
//! and so must the whole simulation checkpoint (probe results, warnings, tool path and trace included).
use super::super::Simulation;
use bench_config::{machine_template, BoardDefinition, PortMap, SdBacking, SimulatorSetup};
use bench_ingest::event::BenchEvent;
use bench_ingest::pipeline::PipelineItem;
use bench_ingest::replay::{replay, ReplayMode};
use bench_ingest::sbrec;
use bench_types::snapshot::ControlCommand;
use bench_types::{BoardId, NullLogger};
use bench_wire::ipc::{InspectQuery, SimQuery};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MACHINE: &str = "mill_3axis_300";

#[allow(clippy::cast_possible_truncation)] // test coordinates are millimetres
fn nm(mm: f64) -> i64 {
    (mm * 1e6).round() as i64
}

fn events() -> Vec<BenchEvent> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/streams/fw_face_pocket.sbrec.zst");
    let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    replay(&sbrec::read(data.as_slice()).expect("fixture parses"), ReplayMode::AsFastAsPossible).events
}

struct Outcome {
    checksum: u64,
    removed_mm3: f64,
    version: u64,
    answered: usize,
    /// The whole simulation checkpoint: machine, probes and their results, warnings, tool path and trace.
    state: Vec<u8>,
}

/// An exhausted query still exercised the inspection path. Compare the full replay state after it too.
fn answer(sim: &mut Simulation, query: SimQuery) -> Option<String> {
    match sim.query(query, None) {
        Ok(reply) => Some(reply),
        Err(error) if error.code == "inspection.busy" => None,
        Err(error) => panic!("inspection query failed: {error:?}"),
    }
}

fn replay_with(events: &[BenchEvent], mode: &str, inspect: bool) -> Outcome {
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
    let mut sim = Simulation::new(MACHINE, 1, Arc::new(NullLogger));
    sim.configure(MACHINE, 1, &json);
    assert_eq!(sim.attach("board0", events[0].generation), Some(0));
    let tip = sim.machine_state().expect("configured").tool_in_part.translation;
    let origin = [tip.x, tip.y - 6.0, tip.z - 6.0];
    let stock = serde_json::json!({
        "id": "stock", "name": "Face and pocket stock", "shape": { "kind": "box", "size_mm": [12.0, 12.0, 5.0] },
        "origin_in_machine_mm": origin, "material": "aluminium_6061", "pitch_mm": 0.1, "resolution_mode": mode,
    });
    sim.command(&ControlCommand::CreateWorkpiece(stock.to_string()), 0).expect("stock created");
    let origin_nm = origin.map(nm);
    let mut answered_by_query = [0; 6];
    for (index, part) in events.chunks(4096).enumerate() {
        sim.on_item(PipelineItem::Events(part.to_vec()));
        if !inspect {
            continue;
        }
        let epoch = sim.host_mut().epoch();
        let section = |axis, at_mm: f64, baseline, settled| {
            SimQuery::Inspect(InspectQuery::Section {
                workpiece: "stock".into(),
                epoch,
                origin_nm,
                axis,
                position_nm: nm(at_mm),
                baseline,
                settled,
            })
        };
        let reply = answer(&mut sim, section(2, 4.5, false, index % 2 == 0));
        answered_by_query[0] += usize::from(reply.is_some());
        let reply = reply.unwrap_or_else(|| {
            answer(&mut sim, section(2, 4.5, false, false))
                .expect("preview determines the classification cutoff")
        });
        let found: serde_json::Value = serde_json::from_str(&reply).unwrap();
        let op = |key: &str| found[key].as_str().unwrap().parse::<u64>().unwrap();
        let queries = [
            section(0, 6.0, true, true),
            section(1, 3.0, false, false),
            SimQuery::Inspect(InspectQuery::Baseline { workpiece: "stock".into(), epoch, origin_nm }),
            SimQuery::Inspect(InspectQuery::Classify {
                workpiece: "stock".into(),
                epoch,
                origin_nm,
                reset_op: op("reset_op"),
                cutoff_op: op("cutoff_op"),
                points_nm: (0..64).map(|k| [nm(0.2 * f64::from(k) - 0.1), nm(6.0), nm(4.6)]).collect(),
            }),
            SimQuery::Inspect(InspectQuery::Trace { after: None, before: None, limit: 4096 }),
        ];
        for (answered, query) in answered_by_query[1..].iter_mut().zip(queries) {
            *answered += usize::from(answer(&mut sim, query).is_some());
        }
    }
    if inspect {
        assert!(
            answered_by_query.iter().all(|&count| count > 0),
            "each query answered: {answered_by_query:?}"
        );
    }
    sim.on_idle();
    sim.flush_motion();
    let checksum = sim.host_mut().workpiece().expect("workpiece").checksum();
    let summary = sim.host_mut().summary(Instant::now() + Duration::from_secs(2)).expect("summary");
    let state = sim.save_state().expect("the simulation checkpoints after the replay");
    Outcome {
        checksum,
        removed_mm3: summary.removed_mm3,
        version: summary.version,
        answered: answered_by_query.iter().sum(),
        state,
    }
}

#[test]
fn inspection_on_and_off_leave_the_replayed_stock_identical() {
    compare_on_and_off("full");
}

#[test]
fn inspection_on_and_off_leave_the_replayed_stock_identical_in_optimized_mode() {
    compare_on_and_off("optimized");
}

fn compare_on_and_off(mode: &str) {
    let events = events();
    let off = replay_with(&events, mode, false);
    let on = replay_with(&events, mode, true);
    assert!(on.answered > 30, "queries ran during the cut: {}", on.answered);
    assert!(off.removed_mm3 > 200.0, "the program cut: {} mm³", off.removed_mm3);
    assert_eq!(on.checksum, off.checksum, "stock checksum");
    assert_eq!(on.removed_mm3.to_bits(), off.removed_mm3.to_bits(), "removed volume");
    assert_eq!(on.version, off.version, "workpiece version (edit count)");
    assert!(
        on.state == off.state,
        "simulation state differs in {:?}",
        super::super::checkpoint::differences(&off.state, &on.state)
    );
}
