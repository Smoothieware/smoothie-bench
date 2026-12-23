//! Plan 05 PR-23: tool changes recovered from the journal end as an uninterrupted run. The board's opening
//! records come from a real-firmware recording; the tool selections after them are synthetic.
use bench_config::definition::{
    PeripheralDefinition, PinRef, ToolChangeSequence, ToolChangerDefinition, ToolChangerKind, ToolSlot,
};
use bench_config::{machine_template, BoardDefinition, PortMap, SdBacking, SimulatorSetup};
use bench_ingest::event::{BenchEvent, BenchEventKind};
use bench_ingest::pipeline::PipelineItem;
use bench_ingest::replay::{replay, ReplayMode};
use bench_ingest::sbrec;
use bench_simulator::recovery::Recorder;
use bench_simulator::run::Simulation;
use bench_simulator::session_journal::JournalItem;
use bench_types::{BoardId, RecordingLogger, SimTime, ToolId};
use bench_wire::ipc::ConfigureSim;
use std::path::Path;
use std::sync::Arc;

/// The mill template with a two-slot rack holding one tool.
fn setup() -> (String, String) {
    let mut def = machine_template("mill_3axis_300").unwrap().definition().unwrap();
    let spindle = def
        .peripherals
        .iter()
        .find(|p| matches!(p, PeripheralDefinition::Spindle(_)))
        .expect("spindle")
        .peripheral_id()
        .to_owned();
    def.tools.iter_mut().for_each(|t| t.default_tool = None);
    let slot = |id: &str, tool: Option<&str>| ToolSlot {
        assembly_id: None,
        workshop_item_id: None,
        slot_id: id.to_owned(),
        position_mm: [0.0; 3],
        tool_id: tool.map(ToolId::new),
        occupied: tool.is_some(),
    };
    def.peripherals.push(PeripheralDefinition::ToolChanger(ToolChangerDefinition {
        peripheral_id: "atc".to_owned(),
        name: String::new(),
        attached_to: None,
        kind: ToolChangerKind::RackLinear,
        slots: vec![slot("1", Some("endmill_3mm_2f")), slot("2", None)],
        drawbar_pin: Some(PinRef::new("PE9")),
        drawbar_motor: None,
        tool_present_input: None,
        spindle,
        sequence_hint: ToolChangeSequence::default(),
        selection: None,
        fork: None,
        slot_tolerance_mm: None,
        release_move_tolerance_mm: None,
        tool_present_timeout_s: None,
    }));
    let machine = def.machine_id.as_str().to_owned();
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
    (machine, json)
}

/// The first records of a real-firmware run: the board's greeting and declarations.
fn opening_records() -> Vec<BenchEvent> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/streams/fw_mill_print_mill.sbrec.zst");
    let data = std::fs::read(path).expect("fixture");
    let mut events =
        replay(&sbrec::read(data.as_slice()).expect("fixture parses"), ReplayMode::AsFastAsPossible).events;
    events.truncate(200);
    events.retain(|event| !matches!(event.kind, BenchEventKind::ToolSelected { .. }));
    events
}

/// The loaded tool, the `ATC_*` warnings as `(code, subject, simulated time)`, and the tool right after
/// the journal was recovered.
type Outcome = (Option<ToolId>, Vec<(String, Option<String>, u64)>, Option<Option<ToolId>>);

/// Selects the tools in turn, losing the simulator before selection `crash_before`.
fn run(name: &str, crash_before: Option<usize>) -> Outcome {
    let (machine, definition_json) = setup();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tools-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let configuration = ConfigureSim {
        data_dir: dir.to_str().expect("path").to_owned(),
        machine_id: machine.clone(),
        generation: 1,
        definition_json,
    };
    let logger = Arc::new(RecordingLogger::default());
    let boot = || {
        let mut sim = Simulation::new(&machine, 1, logger.clone());
        let (recorder, recovered) =
            Recorder::configure(&mut sim, logger.as_ref(), &configuration, None, None).expect("journal");
        (sim, recorder, recovered)
    };
    let (mut sim, mut recorder, _) = boot();
    let mut restored = None;
    let opening = opening_records();
    let last = opening.last().expect("records").clone();
    recorder.record(&JournalItem::Attach { board_id: "board0".into(), generation: last.generation });
    assert_eq!(sim.attach("board0", last.generation), Some(0));
    let item = PipelineItem::Events(opening);
    recorder.record_next(Some(&item));
    sim.on_item(item);
    for (index, tool) in [1_i16, 2, 0, 1].into_iter().enumerate() {
        if crash_before == Some(index) {
            drop((sim, recorder));
            let (again, journal, recovered) = boot();
            assert!(recovered.events > 0, "{recovered:?}");
            (sim, recorder) = (again, journal);
            restored = Some(sim.machine_state().expect("recovered").active_tool.clone());
        }
        let after = index as u64 + 1;
        let event = BenchEvent {
            ordinal: last.ordinal + after,
            board: 0,
            generation: last.generation,
            time: SimTime(last.time.0 + 1_000 * after),
            kind: BenchEventKind::ToolSelected { tool },
        };
        let item = PipelineItem::Events(vec![event]);
        recorder.record_next(Some(&item));
        sim.on_item(item);
    }
    recorder.record_next(None);
    sim.on_idle();
    sim.flush_motion();
    let active = sim.machine_state().expect("configured").active_tool.clone();
    let warnings = sim
        .snapshot(std::time::Instant::now())
        .warnings
        .iter()
        .filter(|w| w.code.starts_with("ATC_"))
        .map(|w| (w.code.clone(), w.subject.clone(), w.sim_time_us))
        .collect();
    let _ = std::fs::remove_dir_all(&dir);
    (active, warnings, restored)
}

#[test]
fn tool_changes_recovered_from_the_journal_match_an_uninterrupted_run() {
    let whole = run("whole", None);
    assert_eq!(whole.0, Some(ToolId::new("endmill_3mm_2f")), "{whole:?}");
    assert!(whole.1.iter().any(|(code, ..)| code == "ATC_TOOL_NOT_FOUND"), "{whole:?}");
    // Selection 1 loaded the end mill and selection 2 names an empty slot, so the tool held after a loss
    // at index 1 can only come from the journal.
    for crash in [1, 2] {
        let crashed = run(&format!("crashed{crash}"), Some(crash));
        assert_eq!(crashed.2, Some(Some(ToolId::new("endmill_3mm_2f"))), "{crashed:?}");
        assert_eq!((crashed.0, crashed.1), (whole.0.clone(), whole.1.clone()));
    }
}
