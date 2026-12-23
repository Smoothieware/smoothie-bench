//! Milestone M4 exit criteria on real-firmware recordings (plan 00 M4, plan 05 PR-09 to PR-12):
//!
//! - `fw_cube_20_layers` (`corexy_printer_250`): the deposited volume is within 3% of the filament volume fed,
//!   the walls are PLA with the deposited flag, and their top is exactly 20 layers of 0.2 mm above the plate;
//! - `fw_mill_print_mill` (`mill_print_300`): the slot's floor and the print fuse (dexel union, no gap), the
//!   print is PLA on aluminium, and facing leaves the part flush with the original top.
//!
//! Programs: `crates/bench_boards/tests/print_live.rs`.
use bench_config::definition::{InputDefinition, InputId, InputKind, PeripheralDefinition, PinRef};
use bench_config::{
    machine_template, parse_definition, BoardDefinition, MachineDefinition, PortMap, SdBacking,
    SimulatorSetup,
};
use bench_ingest::pipeline::PipelineItem;
use bench_ingest::replay::{replay, ReplayMode};
use bench_ingest::sbrec;
use bench_simulator::run::Simulation;
use bench_types::snapshot::ControlCommand;
use bench_types::{BoardId, LogEvent, RecordingLogger};
use bench_workpiece::types::{flags, Interval};
use bench_workpiece::TriDexelWorkpiece;
use glam::DVec3;
use std::path::Path;
use std::sync::Arc;

const PITCH: f64 = 0.05;

fn definition_of(machine: &str) -> MachineDefinition {
    if machine == "mill_print_300" {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/machines/mill_print_300.toml");
        parse_definition(&std::fs::read_to_string(path).expect("fixture machine")).expect("parses")
    } else {
        machine_template(machine).unwrap().definition().unwrap()
    }
}

/// Replays `fixture` on `machine` over a box (or empty) workpiece whose minimum corner is `corner` from the
/// default tool tip's start position; returns the simulation and the `FDM_*` and `MILL_*` codes raised.
fn replay_on(
    fixture: &str,
    machine: &str,
    stock: serde_json::Value,
    corner: DVec3,
) -> (Simulation, Vec<String>) {
    replay_with(fixture, definition_of(machine), stock, corner)
}

fn replay_with(
    fixture: &str,
    def: MachineDefinition,
    stock: serde_json::Value,
    corner: DVec3,
) -> (Simulation, Vec<String>) {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../fixtures/streams/{fixture}.sbrec.zst"));
    let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let events =
        replay(&sbrec::read(data.as_slice()).expect("fixture parses"), ReplayMode::AsFastAsPossible).events;
    let machine = def.machine_id.as_str().to_owned();
    let machine = machine.as_str();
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
    let mut sim = Simulation::new(machine, 1, logger.clone());
    sim.configure(machine, 1, &json);
    assert_eq!(sim.attach("board0", events[0].generation), Some(0));
    let tip = sim.machine_state().expect("configured").tool_in_part.translation;
    let mut stock = stock;
    let origin = tip + corner;
    stock["origin_in_machine_mm"] = serde_json::json!([origin.x, origin.y, origin.z]);
    stock["pitch_mm"] = serde_json::json!(PITCH);
    stock["resolution_mode"] = serde_json::json!("full");
    sim.command(&ControlCommand::CreateWorkpiece(stock.to_string()), 0).expect("workpiece created");
    for part in events.chunks(256) {
        sim.on_item(PipelineItem::Events(part.to_vec()));
    }
    sim.on_idle();
    sim.flush_motion();
    let codes = logger
        .events()
        .into_iter()
        .filter_map(|(_, e)| match e {
            LogEvent::ProcessWarning { code, .. } => Some(code),
            _ => None,
        })
        .collect();
    (sim, codes)
}

/// The exact level-0 Z ray nearest to the part-frame point `(x, y)`.
fn ray_at(wp: &TriDexelWorkpiece, x: f64, y: f64) -> Vec<Interval> {
    let dims = wp.dims();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (a, b) = (
        ((x - dims.origin.x) / dims.pitch).round() as u32,
        ((y - dims.origin.y) / dims.pitch).round() as u32,
    );
    wp.z_ray_exact(a, b).expect("exact ray")
}

#[test]
fn a_twenty_layer_cube_matches_the_filament_fed_and_its_layer_heights() {
    // Program: 3 mm square perimeter from the start XY, first layer 0.2 mm above the plate, which the program
    // brings 20 mm up to the nozzle: the plate is the workpiece bottom, 20 mm below the start tip.
    let stock = serde_json::json!({
        "id": "plate",
        "name": "Build plate",
        "shape": { "kind": "empty", "size_mm": [10.0, 10.0, 8.0] },
        "material": "pla",
    });
    let (mut sim, codes) =
        replay_on("fw_cube_20_layers", "corexy_printer_250", stock, DVec3::new(-3.5, -3.5, -20.0));
    let host = sim.host_mut();
    let extruder = host.extruder_views().into_iter().next().expect("one extruder");
    let wp = host.workpiece().expect("workpiece");
    let fed_mm3 = extruder.filament_used_mm * std::f64::consts::PI * 0.875 * 0.875;
    let volume = wp.volume().total_mm3;
    let error = (volume - fed_mm3).abs() / fed_mm3;
    assert!(error < 0.03, "deposited {volume:.3} mm³ for {fed_mm3:.3} mm³ fed ({:.2}%)", error * 100.0);
    assert!(
        (extruder.filament_used_mm - 80.0 * 3.0 * 0.081_416 / (std::f64::consts::PI * 0.875 * 0.875)).abs()
            < 0.01,
        "{}",
        extruder.filament_used_mm
    );
    for code in [
        "FDM_COLD_EXTRUSION",
        "FDM_FIRST_LAYER_FLOATING",
        "FDM_UNSUPPORTED_BEAD",
        "FDM_TEMP_UNKNOWN",
        "ATC_TOOL_LENGTH_UNKNOWN",
    ] {
        assert!(!codes.iter().any(|c| c == code), "{code} raised: {codes:?}");
    }
    // The middle of the first side (X 1.5 from the start, Y 0): one PLA interval from the plate to 4.0 mm.
    let ray = ray_at(wp, 3.5 + 1.5, 3.5);
    assert_eq!(ray.len(), 1, "{ray:?}");
    assert_eq!(wp.config().materials.by_name("pla").map(|m| m.id.0), Some(ray[0].material));
    assert!(ray[0].flags & flags::DEPOSITED != 0);
    assert!(f64::from(ray[0].lo).abs() < 1e-4, "first layer on the plate: {ray:?}");
    assert!((f64::from(ray[0].hi) - 4.0).abs() < 1e-4, "20 layers of 0.2 mm: {ray:?}");
    assert!(ray_at(wp, 5.0, 5.0).is_empty(), "the square is hollow");
    assert!((extruder.layer_height_mm - 0.2).abs() < 1e-5, "{}", extruder.layer_height_mm);
    assert!(extruder.filament_remaining_mm < extruder.filament_initial_mm);
}

#[test]
fn mill_then_print_then_mill_fuses_and_keeps_material_tags() {
    // Stock 24 x 16 x 5 mm, top at the spindle's start height, X from 10 mm behind it, Y centred.
    let stock = serde_json::json!({
        "id": "stock",
        "name": "Hybrid stock",
        "shape": { "kind": "box", "size_mm": [24.0, 16.0, 5.0] },
        "material": "aluminium_6061",
    });
    let (mut sim, codes) =
        replay_on("fw_mill_print_mill", "mill_print_300", stock, DVec3::new(-10.0, -8.0, -5.0));
    let host = sim.host_mut();
    let wp = host.workpiece().expect("workpiece");
    let table = &wp.config().materials;
    let (al, pla) = (table.by_name("aluminum_6061").unwrap().id.0, table.by_name("pla").unwrap().id.0);
    assert!(!codes.iter().any(|c| c == "FDM_COLD_EXTRUSION" || c == "MILL_RAPID_IN_MATERIAL"), "{codes:?}");
    // In the slot (X 2 from the start, Y 0): aluminium up to the floor 0.6 mm down, PLA from the floor to the
    // faced top, no gap between them.
    let ray = ray_at(wp, 12.0, 8.0);
    assert_eq!(ray.len(), 2, "{ray:?}");
    assert_eq!((ray[0].material, ray[1].material), (al, pla), "{ray:?}");
    assert!((f64::from(ray[0].hi) - 4.4).abs() < 1e-3, "slot floor: {ray:?}");
    // The bead bottom is the surface below (layer height measured from it): no gap, within f32 rounding.
    assert!((ray[1].lo - ray[0].hi).abs() < 1e-5, "the print rests on the milled floor: {ray:?}");
    assert!(ray[1].flags & flags::DEPOSITED != 0);
    assert!((f64::from(ray[1].hi) - 5.0).abs() < 1e-3, "faced flush with the original top: {ray:?}");
    // Beside the slot: aluminium only, still at the original top.
    let side = ray_at(wp, 12.0, 14.0);
    assert_eq!(side.len(), 1, "{side:?}");
    assert_eq!(side[0].material, al);
    assert!((f64::from(side[0].hi) - 5.0).abs() < 1e-3);
    // Nothing of the fourth layer (above the top) survives the facing.
    assert!(wp.height_at_exact(12.0, 8.0).unwrap().is_some_and(|z| z <= 5.0 + 1e-3));
}

#[test]
fn a_runout_sensor_follows_the_spool_and_clears_on_a_new_one() {
    let mut def = definition_of("corexy_printer_250");
    // The cube feeds about 8 mm: a 5 mm spool runs out during the print.
    for peripheral in &mut def.peripherals {
        if let PeripheralDefinition::Extruder(e) = peripheral {
            e.spool.length_mm = 5.0;
        }
    }
    def.inputs.push(InputDefinition {
        input_id: InputId::new("runout"),
        pin: PinRef { board: None, pin: "PD12".into() },
        active_level: false,
        latency_us: None,
        kind: InputKind::FilamentRunout { extruder_id: "extruder".into() },
    });
    let stock = serde_json::json!({
        "id": "plate",
        "name": "Build plate",
        "shape": { "kind": "empty", "size_mm": [10.0, 10.0, 8.0] },
        "material": "pla",
    });
    let (mut sim, codes) = replay_with("fw_cube_20_layers", def, stock, DVec3::new(-3.5, -3.5, -20.0));
    assert!(codes.iter().any(|c| c == "FDM_FILAMENT_RUNOUT"), "{codes:?}");
    let active = |sim: &Simulation| {
        let state = sim.machine_state().expect("configured");
        state.inputs.last().expect("the runout input").active
    };
    assert!(active(&sim), "the sensor reports the runout");
    let command = ControlCommand::ReplaceSpool { extruder: "extruder".into(), length_mm: None };
    sim.command(&command, 0).expect("new spool");
    assert!(!active(&sim), "a new spool clears the sensor");
}

/// Plan 05 PR-23: a print interrupted halfway and recovered from its journal ends as an uninterrupted one.
#[test]
fn a_print_recovered_from_its_journal_matches_an_uninterrupted_one() {
    use bench_simulator::recovery::Recorder;
    use bench_simulator::session_journal::JournalItem;
    use bench_wire::ipc::ConfigureSim;

    let def = definition_of("corexy_printer_250");
    let machine = def.machine_id.as_str().to_owned();
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/streams/fw_cube_20_layers.sbrec.zst");
    let data = std::fs::read(&path).expect("fixture");
    let events =
        replay(&sbrec::read(data.as_slice()).expect("fixture parses"), ReplayMode::AsFastAsPossible).events;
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
    let chunks: Vec<_> = events.chunks(256).map(<[_]>::to_vec).collect();

    // Runs the print, losing the simulator after `crash_after` chunks.
    let run = |name: &str, crash_after: Option<usize>| {
        let dir =
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("recovery-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let configuration = ConfigureSim {
            data_dir: dir.to_str().expect("path").to_owned(),
            machine_id: machine.clone(),
            generation: 1,
            definition_json: json.clone(),
        };
        let logger = Arc::new(RecordingLogger::default());
        let boot = || {
            let mut sim = Simulation::new(&machine, 1, logger.clone());
            let (recorder, recovered) =
                Recorder::configure(&mut sim, logger.as_ref(), &configuration, None, None).expect("journal");
            (sim, recorder, recovered)
        };
        let (mut sim, mut recorder, _) = boot();
        let generation = events[0].generation;
        recorder.record(&JournalItem::Attach { board_id: "board0".into(), generation });
        assert_eq!(sim.attach("board0", generation), Some(0));
        let tip = sim.machine_state().expect("configured").tool_in_part.translation;
        let origin = tip + DVec3::new(-3.5, -3.5, -20.0);
        let stock = serde_json::json!({
            "id": "plate", "name": "Build plate", "material": "pla", "pitch_mm": PITCH,
            "resolution_mode": "full", "shape": { "kind": "empty", "size_mm": [10.0, 10.0, 8.0] },
            "origin_in_machine_mm": [origin.x, origin.y, origin.z],
        });
        let create = ControlCommand::CreateWorkpiece(stock.to_string());
        recorder.record(&JournalItem::Command(create.clone()));
        sim.command(&create, 0).expect("workpiece created");
        for (index, chunk) in chunks.iter().enumerate() {
            if crash_after == Some(index) {
                drop((sim, recorder));
                let (again, journal, recovered) = boot();
                assert!(recovered.events > 0, "{recovered:?}");
                (sim, recorder) = (again, journal);
            }
            let item = PipelineItem::Events(chunk.clone());
            recorder.record_next(Some(&item));
            sim.on_item(item);
        }
        recorder.record_next(None);
        sim.on_idle();
        sim.flush_motion();
        let filament = sim.host_mut().extruder_views()[0].filament_used_mm;
        let checksum = sim.host_mut().workpiece().expect("workpiece").checksum();
        // Return-path codes depend on the transport, not on the process.
        let warnings: Vec<_> = sim
            .snapshot(std::time::Instant::now())
            .warnings
            .iter()
            .filter(|w| !["INPUT_OVERRIDE_UNREAD", "RETURN_CHANNEL_UNAVAILABLE"].contains(&w.code.as_str()))
            .map(|w| (w.code.clone(), w.subject.clone(), w.sim_time_us))
            .collect();
        let _ = std::fs::remove_dir_all(&dir);
        (checksum, filament.to_bits(), warnings)
    };
    assert_eq!(run("whole", None), run("crashed", Some(chunks.len() / 2)));
}
