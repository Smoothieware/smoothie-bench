//! Restore at a journal boundary and then apply the rest must end exactly as applying the whole journal.
use super::super::Simulation;
use crate::recovery::apply;
use crate::session_journal::JournalItem;
use bench_config::{machine_template, parse_definition, BoardDefinition, MachineDefinition, PortMap};
use bench_config::{SdBacking, SimulatorSetup};
use bench_ingest::event::{BenchEvent, BenchEventKind, HomingMotion};
use bench_ingest::replay::{replay, ReplayMode};
use bench_ingest::sbrec::{self, Meta};
use bench_types::snapshot::ControlCommand;
use bench_types::{ActuatorId, BoardId, NullLogger, PinIndex, SimTime};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

const MACHINE: &str = "m1";

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(name)
}

fn new_simulation() -> Simulation {
    Simulation::new(MACHINE, 1, Arc::new(NullLogger))
}

fn setup_json(definition: MachineDefinition) -> String {
    let board = BoardDefinition {
        board_id: BoardId::from_index(0),
        machine_id: definition.machine_id.clone(),
        name: "Board 0".into(),
        sd: SdBacking::Folder,
        ports: PortMap { bind: "127.0.0.1".into(), redirects: Vec::new() },
        mac: None,
        autostart: false,
    };
    SimulatorSetup { machine_revision: None, boards: vec![board], definition }.to_json().unwrap()
}

fn configure(definition: MachineDefinition) -> JournalItem {
    JournalItem::Configure { machine_id: MACHINE.into(), definition_json: setup_json(definition) }
}

fn command(command: ControlCommand) -> JournalItem {
    JournalItem::Command(command)
}

fn replay_items(items: &[JournalItem]) -> Simulation {
    let mut sim = new_simulation();
    for item in items {
        apply(&mut sim, item.clone(), 1);
    }
    sim
}

/// What recovery does after the last journal item.
fn finish(sim: &mut Simulation) {
    sim.timeline().close_interrupted_holds();
    sim.discard_pending();
}

/// A stock whose minimum corner is `corner` from the tool tip of the machine `definition` powers on with.
fn stock(definition: &MachineDefinition, corner: [f64; 3], size: [f64; 3], shape: &str) -> JournalItem {
    let sim = replay_items(&[configure(definition.clone())]);
    let tip = sim.machine_state().expect("configured").tool_in_part.translation;
    let request = serde_json::json!({
        "id": "stock", "name": "Stock",
        "shape": { "kind": shape, "size_mm": size },
        "origin_in_machine_mm": [tip.x + corner[0], tip.y + corner[1], tip.z + corner[2]],
        "material": "aluminium_6061", "pitch_mm": 0.25, "resolution_mode": "optimized",
    });
    command(ControlCommand::CreateWorkpiece(request.to_string()))
}

/// Batches of irregular size, so that boundaries fall inside motion segments.
fn batches(events: &[BenchEvent], count: usize) -> Vec<JournalItem> {
    let base = (events.len() / count).max(1);
    let (mut items, mut at) = (Vec::new(), 0);
    while at < events.len() {
        let size = base / 2 + (items.len() * 7 % (base + 1)) + 1;
        let end = (at + size).min(events.len());
        items.push(JournalItem::Events(events[at..end].to_vec()));
        at = end;
    }
    items
}

fn recording(name: &str) -> Vec<BenchEvent> {
    let data = std::fs::read(fixture(&format!("streams/{name}.sbrec.zst"))).unwrap();
    replay(&sbrec::read(data.as_slice()).unwrap(), ReplayMode::AsFastAsPossible).events
}

/// The events of a raw real-firmware capture.
fn raw_events(name: &str) -> Vec<BenchEvent> {
    let raw = std::fs::read(fixture(&format!("streams/{name}.rawrec.fixture"))).unwrap();
    let meta = Meta { bench_version: "t".into(), machine_id: "fixture".into(), ..Default::default() };
    let recording =
        sbrec::parse(&bench_ingest::rawrec::convert(&raw, Vec::new(), &meta).unwrap()).unwrap();
    replay(&recording, ReplayMode::AsFastAsPossible).events
}

/// The boot of a real-firmware recording: `Hello`, declarations and the first full state.
fn boot(generation: u32) -> Vec<BenchEvent> {
    let events = raw_events("fw_square_20mm");
    let end = events.iter().position(|e| matches!(e.kind, BenchEventKind::FullState(_))).unwrap();
    let mut events = events[..=end].to_vec();
    for event in &mut events {
        event.board = 0;
        event.generation = generation;
        if let BenchEventKind::Hello { generation: g, .. } = &mut event.kind {
            *g = generation;
        }
    }
    events
}

/// Synthetic probing of a stock under the tip, with a pause, a restart, a reload and a reset around it.
fn probing_journal() -> Vec<JournalItem> {
    let definition = machine_template("mill_3axis_300").unwrap().definition().unwrap();
    let booted = boot(1);
    let start = booted.last().unwrap().time.0 + 1;
    let event = |time, kind| BenchEvent { ordinal: 0, board: 0, generation: 1, time: SimTime(time), kind };
    let steps = |from: u64, count: u64, positive| {
        (1..=count)
            .map(|n| {
                event(start + (from + n) * 1_000, BenchEventKind::Step { actuator: ActuatorId(2), positive })
            })
            .collect::<Vec<_>>()
    };
    let cycle = |time, feed_um_s| {
        event(time, BenchEventKind::ProbeCycle { pin: PinIndex(26), token: 7, feed_um_s })
    };
    let mut items = vec![
        configure(definition.clone()),
        JournalItem::Attach { board_id: "board0".into(), generation: 1 },
        JournalItem::Events(booted),
        JournalItem::Idle,
        stock(&definition, [-4.0, -4.0, -6.04], [8.0, 8.0, 5.0], "box"),
        JournalItem::Events(vec![cycle(start, Some(5_000))]),
    ];
    items.extend(batches(&steps(0, 96, false), 9));
    items.push(JournalItem::Idle);
    items.push(command(ControlCommand::Pause));
    items.push(command(ControlCommand::Resume));
    items.extend(batches(&steps(100, 64, true), 5));
    items.push(JournalItem::Events(vec![cycle(start + 170_000, None)]));
    let motion = HomingMotion { axes: 4, feed_milli_units_s: 5_000, backing_off: false };
    let homing = |time, motion| event(time, BenchEventKind::HomingCycle { token: 9, motion });
    items.push(JournalItem::Events(vec![
        homing(start + 180_000, Some(motion)),
        event(start + 180_001, BenchEventKind::HomingDebounce { token: 9, polls: 2 }),
    ]));
    items.extend(batches(&steps(200, 40, true), 4));
    items.push(JournalItem::Events(vec![homing(start + 250_000, None)]));
    items.push(JournalItem::Flush);
    items.push(command(ControlCommand::ApplyDefinition {
        definition_json: serde_json::to_string(&definition).unwrap(),
        machine_revision: 2,
    }));
    items.push(command(ControlCommand::ResetSessionAndStock));
    items.push(JournalItem::Detach { board_id: "board0".into() });
    items.push(JournalItem::Attach { board_id: "board0".into(), generation: 2 });
    items.push(JournalItem::Events(boot(2)));
    items.push(JournalItem::Idle);
    items
}

/// A real-firmware program that mills, prints and mills again, including its tool changes.
fn hybrid_journal() -> Vec<JournalItem> {
    let text = std::fs::read_to_string(fixture("machines/mill_print_300.toml")).unwrap();
    let definition = parse_definition(&text).unwrap();
    let events = recording("fw_mill_print_mill");
    let mut items = vec![
        configure(definition.clone()),
        JournalItem::Attach { board_id: "board0".into(), generation: events[0].generation },
        stock(&definition, [-10.0, -8.0, -5.0], [24.0, 16.0, 5.0], "box"),
    ];
    items.extend(batches(&events, 30));
    let spool = ControlCommand::ReplaceSpool { extruder: "extruder".into(), length_mm: Some(5_000.0) };
    items.insert(items.len() / 2, command(spool));
    items.push(JournalItem::Idle);
    items.push(JournalItem::Flush);
    items
}

/// A real-firmware program that modulates a laser over a thin sheet.
fn laser_journal() -> Vec<JournalItem> {
    let definition = machine_template("laser_corexy_400").unwrap().definition().unwrap();
    let events = raw_events("fw_laser_duty");
    let mut items = vec![
        configure(definition.clone()),
        JournalItem::Attach { board_id: "board0".into(), generation: events[0].generation },
        stock(&definition, [-4.0, -4.0, -3.0], [30.0, 8.0, 3.0], "box"),
    ];
    items.extend(batches(&events, 20));
    items.push(JournalItem::Idle);
    items.push(JournalItem::Flush);
    items
}

/// Everything a client can see, without the fields that follow the wall clock or this process (resolution
/// interests expire on the wall clock; memory use counts allocation capacity).
fn visible(sim: &mut Simulation, at: Instant) -> serde_json::Value {
    let mut snapshot = serde_json::to_value(sim.snapshot(at)).unwrap();
    strip(&mut snapshot);
    snapshot
}

fn strip(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            map.retain(|key, _| !key.contains("wall") && !key.contains("unix") && key != "warning_id" && key != "interests" && key != "memory_bytes");
            map.values_mut().for_each(strip);
        }
        serde_json::Value::Array(values) => values.iter_mut().for_each(strip),
        _ => {}
    }
}

fn first_difference(a: &serde_json::Value, b: &serde_json::Value) -> Option<String> {
    use serde_json::Value::{Array, Object};
    match (a, b) {
        (Object(x), Object(y)) if x.len() == y.len() => x.iter().find_map(|(key, value)| {
            first_difference(value, y.get(key)?).map(|found| format!("{key}.{found}"))
        }),
        (Array(x), Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().find_map(|(index, (x, y))| {
            first_difference(x, y).map(|found| format!("{index}.{found}"))
        }),
        _ => (a != b).then(|| format!("restored {a} whole {b}").chars().take(600).collect()),
    }
}

fn stock_of(sim: &mut Simulation) -> Option<(u64, u64, usize)> {
    let ops = sim.workpiece_op_count();
    sim.host_mut().workpiece().map(|wp| (wp.checksum(), wp.version(), ops))
}

fn restore_matches_replay(items: &[JournalItem], at: impl Iterator<Item = usize>) {
    let mut whole = replay_items(items);
    finish(&mut whole);
    let whole_state = whole.save_state().expect("writable");
    let now = Instant::now();
    let whole_stock = stock_of(&mut whole);
    let whole_view = visible(&mut whole, now);
    for k in at {
        let saved = replay_items(&items[..k]).save_state().unwrap_or_else(|| panic!("save at {k}"));
        let mut restored = new_simulation();
        assert_eq!(restored.load_state(1, &saved), Ok(()), "load at {k}");
        let again = restored.save_state().expect("writable");
        assert!(again == saved, "state at {k} did not round trip: {:?}", super::differences(&saved, &again));
        for item in &items[k..] {
            apply(&mut restored, item.clone(), 1);
        }
        finish(&mut restored);
        let restored_state = restored.save_state().expect("writable");
        assert_eq!(stock_of(&mut restored), whole_stock, "stock after restoring at {k}");
        let view = visible(&mut restored, now);
        assert_eq!(first_difference(&view, &whole_view), None, "view after restoring at {k}");
        assert!(
            restored_state == whole_state,
            "state after restoring at {k}: {:?}",
            super::differences(&whole_state, &restored_state)
        );
    }
}

#[test]
fn restoring_during_probing_ends_as_the_whole_replay() {
    let items = probing_journal();
    restore_matches_replay(&items, 1..=items.len());
}

#[test]
fn restoring_during_lasering_ends_as_the_whole_replay() {
    let items = laser_journal();
    restore_matches_replay(&items, (1..=items.len()).step_by(2));
}

#[test]
fn restoring_during_milling_and_printing_ends_as_the_whole_replay() {
    let items = hybrid_journal();
    restore_matches_replay(&items, (1..=items.len()).step_by(3));
}

mod recovery;

#[test]
fn a_teardown_hold_is_not_restored_as_a_user_pause() {
    let mut sim = replay_items(&probing_journal());
    finish(&mut sim);
    sim.quiesce();
    assert!(sim.paused());
    let mut restored = new_simulation();
    assert_eq!(restored.load_state(1, &sim.save_state().expect("writable")), Ok(()));
    assert!(!restored.paused());
}
