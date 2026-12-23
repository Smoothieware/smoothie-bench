//! The simulator loop of plan 03 step 3.11 without sockets: the real-firmware square fixture replayed through
//! `Simulation`, generation edge cases, the override-before-grant order, pause and resume, and shutdown of the
//! control loop when main closes the socket.
#![allow(clippy::cast_precision_loss)]
use bench_config::{
    machine_template, BoardDefinition, MachineDefinition, PortMap, SdBacking, SimulatorSetup,
};
use bench_ingest::event::{BenchEvent, BenchEventKind};
use bench_ingest::pipeline::PipelineItem;
use bench_ingest::rawrec;
use bench_ingest::replay::{replay, ReplayMode};
use bench_ingest::sbrec::{self, Meta};
use bench_simulator::run::{pump, RestartPolicy, Simulation};
use bench_simulator::sink::{ReturnOp, ReturnSink};
use bench_types::snapshot::{BoardPhase, ControlCommand, SessionState};
use bench_types::{warning, BoardId, NullLogger, PinIndex, SimTime};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;
#[path = "simulation_loop/part.rs"]
mod part;

/// Every write in order, with its slot.
#[derive(Default)]
struct Recorder(Vec<(u8, ReturnOp)>);

impl ReturnSink for Recorder {
    fn write(&mut self, slot: u8, ops: &[ReturnOp]) {
        self.0.extend(ops.iter().map(|op| (slot, *op)));
    }
}

impl Recorder {
    fn grants(&self, slot: u8) -> Vec<u64> {
        self.0
            .iter()
            .filter_map(|(s, op)| match op {
                ReturnOp::Grant(limit) if *s == slot => Some(*limit),
                _ => None,
            })
            .collect()
    }
    fn inputs(&self, slot: u8) -> usize {
        self.0.iter().filter(|(s, op)| *s == slot && matches!(op, ReturnOp::SetInput { .. })).count()
    }
    /// Index of the first grant to `slot` and of the last input write to it before that grant.
    fn first_grant_after_inputs(&self, slot: u8) -> (Option<usize>, Option<usize>) {
        let grant = self.0.iter().position(|(s, op)| *s == slot && matches!(op, ReturnOp::Grant(_)));
        let input = self.0.iter().rposition(|(s, op)| *s == slot && matches!(op, ReturnOp::SetInput { .. }));
        (grant, input)
    }
}

fn square_events() -> Vec<BenchEvent> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/streams/fw_square_20mm.rawrec.fixture");
    let raw = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let meta = Meta {
        created: String::new(),
        bench_version: "t".into(),
        machine_id: "fixture".into(),
        note: String::new(),
        ..Default::default()
    };
    let recording = sbrec::parse(&rawrec::convert(&raw, Vec::new(), &meta).unwrap()).unwrap();
    replay(&recording, ReplayMode::AsFastAsPossible).events
}

/// The fixture's boot: `Hello`, declarations and the first full state, relabelled for `board` and `generation`.
fn boot(board: u8, generation: u32) -> Vec<BenchEvent> {
    let events = square_events();
    let end = events.iter().position(|e| matches!(e.kind, BenchEventKind::FullState(_))).unwrap();
    events[..=end]
        .iter()
        .map(|e| {
            let mut e = e.clone();
            e.board = board;
            e.generation = generation;
            if let BenchEventKind::Hello { generation: g, .. } = &mut e.kind {
                *g = generation;
            }
            e
        })
        .collect()
}

fn boot_time() -> u64 {
    boot(0, 1).last().unwrap().time.0
}

fn event(board: u8, generation: u32, time: u64, kind: BenchEventKind) -> BenchEvent {
    BenchEvent { ordinal: 0, board, generation, time: SimTime(time), kind }
}

fn pace_report(board: u8, generation: u32, time: u64) -> BenchEvent {
    event(
        board,
        generation,
        time,
        BenchEventKind::PaceReport { limit: SimTime(time), held: true, ring: None },
    )
}

fn step(board: u8, generation: u32, time: u64, positive: bool) -> BenchEvent {
    event(board, generation, time, BenchEventKind::Step { actuator: bench_types::ActuatorId(0), positive })
}

#[test]
fn homing_waits_at_existing_grant_then_applies_endstop_at_held_due_time() {
    let mut definition = mill();
    // The pinned square fixture declares 800 steps/mm, so its first negative step crosses zero.
    definition.power_on.actuator_positions[0].1 = 0.001;
    let mut sim = simulation(definition, vec![]);
    let mut sink = Recorder::default();
    sim.attach("board0", 1).unwrap();
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(boot(0, 1))]), &mut sink);
    let initial = boot_time() + 1_000;
    let send = |sim: &mut Simulation, sink: &mut Recorder, events: Vec<BenchEvent>, wall_us| {
        sim.on_item(PipelineItem::Events(events));
        sim.pace(wall_us);
        sim.flush(sink);
    };
    sink.0.clear();
    send(&mut sim, &mut sink, vec![pace_report(0, 1, initial)], 0);
    let first = *sink.grants(0).last().unwrap();
    sink.0.clear();
    let arm = |time| {
        event(
            0,
            1,
            time,
            BenchEventKind::HomingCycle {
                token: 41,
                motion: Some(bench_ingest::event::HomingMotion {
                    axes: 1,
                    feed_milli_units_s: 20_000,
                    backing_off: false,
                }),
            },
        )
    };
    send(&mut sim, &mut sink, vec![arm(first - 20)], first + 100_000);
    assert!(sink.0.is_empty(), "old grant is still in force");
    send(&mut sim, &mut sink, vec![pace_report(0, 1, first)], first + 100_000);
    let ceiling = first + 50;
    assert_eq!(
        sink.0,
        vec![
            (0, ReturnOp::ProbeReady { pin: PinIndex(bench_wire::HOMING_READY_INDEX), token: 41 }),
            (0, ReturnOp::Grant(ceiling)),
        ]
    );

    sink.0.clear();
    send(&mut sim, &mut sink, vec![step(0, 1, ceiling - 5, false)], first + 200_000);
    assert!(sink.0.is_empty(), "no input write until the ceiling confirms it");
    send(&mut sim, &mut sink, vec![pace_report(0, 1, ceiling)], first + 200_000);
    // The step reached the switch at the travel minimum; the frame stop pins the axis there instead of letting it pass.
    assert!(sim.machine_state().unwrap().axis_positions[0] <= 0.0);
    assert_eq!(sink.inputs(0), 0, "configured 50 microsecond switch latency is still pending");
    let due = *sink.grants(0).last().unwrap();
    assert!((ceiling + 1..=ceiling + 50).contains(&due), "{due} vs {ceiling}");
    sink.0.clear();
    send(&mut sim, &mut sink, vec![pace_report(0, 1, due)], first + 200_000);
    assert!(
        matches!(sink.0.as_slice(), [
        (0, ReturnOp::SetHeldInput { pin, level: true, at_us, .. }),
        (0, ReturnOp::Grant(next)),
    ] if pin.name().as_deref() == Some("PD0") && *at_us == due && *next > due),
        "{:?}",
        sink.0
    );
}

fn board(index: u8, def: &MachineDefinition) -> BoardDefinition {
    BoardDefinition {
        board_id: BoardId::from_index(index),
        machine_id: def.machine_id.clone(),
        name: format!("Board {index}"),
        sd: SdBacking::Folder,
        ports: PortMap { bind: "127.0.0.1".into(), redirects: Vec::new() },
        mac: None,
        autostart: false,
    }
}

/// With two boards every pin names its board: the spindle's go to board 0.
fn spindle_on_board0(def: &mut MachineDefinition) {
    for p in &mut def.peripherals {
        if let bench_config::definition::PeripheralDefinition::Spindle(s) = p {
            if let Some(pin) = &mut s.enable_pin {
                pin.board = Some(BoardId::from_index(0));
            }
            if let bench_config::definition::SpindleSpeedSource::Pwm { pin, .. } = &mut s.speed_source {
                pin.board = Some(BoardId::from_index(0));
            }
        }
    }
}

fn mill() -> MachineDefinition {
    machine_template("mill_3axis_300").unwrap().definition().unwrap()
}

fn simulation(def: MachineDefinition, boards: Vec<BoardDefinition>) -> Simulation {
    let json = SimulatorSetup { machine_revision: None, definition: def, boards }.to_json().unwrap();
    let mut sim = Simulation::new("m1", 1, Arc::new(NullLogger));
    sim.configure("m1", 1, &json);
    sim
}

/// Feeds `items` one pump at a time until the queue is empty (the last pump sees a quiet source).
fn run(sim: &mut Simulation, items: &mut VecDeque<PipelineItem>, sink: &mut Recorder) {
    loop {
        pump(sim, &mut || items.pop_front(), sink, 0);
        if items.is_empty() {
            pump(sim, &mut || None, sink, 0);
            return;
        }
    }
}

#[path = "simulation/probe_geometry.rs"]
mod probe_geometry;
#[path = "simulation/probe_lockstep.rs"]
mod probe_lockstep;
#[path = "simulation/probe_inspection.rs"]
mod probe_inspection;

#[test]
fn square_fixture_replays_to_the_firmware_positions() {
    let events = square_events();
    let generation = events[0].generation;
    let mut sim = simulation(mill(), vec![]);
    assert_eq!(sim.attach("board0", generation), Some(0));
    let start = sim.machine_state().unwrap().axis_positions.clone();
    let (mut low, mut high) = (start.clone(), start.clone());
    let mut sink = Recorder::default();
    for chunk in events.chunks(10) {
        sim.on_item(PipelineItem::Events(chunk.to_vec()));
        let positions = &sim.machine_state().unwrap().axis_positions;
        for (axis, value) in positions.iter().enumerate() {
            low[axis] = low[axis].min(*value);
            high[axis] = high[axis].max(*value);
        }
    }
    sim.on_idle();
    sim.flush(&mut sink);
    let state = sim.machine_state().unwrap();
    let check = state.last_snapshot_check.as_ref().expect("the fixture ends with full-state records");
    let step_mm = 1.0 / state.actuators[0].steps_per_unit;
    assert!(check.positions_match, "{check:?}");
    assert!(check.max_axis_error <= step_mm + 1e-9, "{check:?}");
    // The commanded square is 20 mm: no axis leaves a 20 mm box around its start, Z stays put.
    for axis in 0..2 {
        assert!(high[axis] - low[axis] <= 20.0 + step_mm, "axis {axis}: {} .. {}", low[axis], high[axis]);
    }
    assert!(high[2] - low[2] <= step_mm, "Z moved: {} .. {}", low[2], high[2]);
    assert!(high[0] - low[0] > 1.0, "X moved");
    let snapshot = sim.snapshot(Instant::now());
    assert_eq!(snapshot.session.boards[0].phase, BoardPhase::Running);
    assert_eq!(snapshot.session.boards[0].buffered, 0);
    assert!(snapshot.counters.events > 0 && snapshot.counters.events <= events.len() as u64);
    assert!(sink.inputs(0) > 0, "initial overrides were written");
}

#[test]
fn records_before_declarations_are_buffered_then_applied() {
    let mut sim = simulation(mill(), vec![]);
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    // Steps before any Hello (a simulator attached mid-run): held, nothing granted.
    let early: Vec<BenchEvent> = (1..=5).map(|t| step(0, 1, t, true)).collect();
    sim.on_item(PipelineItem::Events(early));
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, 6)]));
    sim.pace(0);
    sim.flush(&mut sink);
    assert!(sink.grants(0).is_empty(), "no grant before declarations");
    assert_eq!(sim.boards()[0].buffered(), 6);
    assert_eq!(sim.session_state(), SessionState::WaitingForBoard);
    let mut items = VecDeque::from([PipelineItem::Events(boot(0, 1))]);
    run(&mut sim, &mut items, &mut sink);
    assert_eq!(sim.boards()[0].phase, BoardPhase::Running);
    assert_eq!(sim.boards()[0].buffered(), 0);
    // The buffered records were applied after the declarations (the full state then adopts the firmware's
    // totals, so the steps themselves are not visible in the totals).
    assert!(sim.snapshot(Instant::now()).counters.events >= 6);
    assert_eq!(sim.session_state(), SessionState::Running);
}

#[test]
fn a_second_hello_restarts_the_generation_and_rewrites_overrides_first() {
    let mut sim = simulation(mill(), vec![]);
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    let t = boot_time();
    let mut first = boot(0, 1);
    first.push(pace_report(0, 1, t));
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(first)]), &mut sink);
    let moves: Vec<BenchEvent> = (1..=80).map(|i| step(0, 1, t + i * 10, true)).collect();
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(moves)]), &mut sink);
    let start_x = 150.0;
    let writes_before = sink.0.len();
    // The firmware restarted: generation 2 boots again.
    let mut second = boot(0, 2);
    for e in &mut second {
        e.time = SimTime(e.time.0 + t + 10_000);
    }
    let t2 = second.last().unwrap().time.0;
    sim.on_item(PipelineItem::Events(second));
    assert_eq!(sim.boards()[0].phase, BoardPhase::Declaring);
    assert_eq!(sim.session_state(), SessionState::BoardRestarting);
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(vec![pace_report(0, 2, t2)])]), &mut sink);
    assert_eq!(sim.boards()[0].phase, BoardPhase::Running);
    // Physical position kept across the restart: the 80 steps of the first generation (0.1 mm), not the new
    // generation's firmware position.
    let after = &sim.machine_state().unwrap().axis_positions;
    let step_mm = 1.0 / sim.machine_state().unwrap().actuators[0].steps_per_unit;
    assert!((after[0] - (start_x + 80.0 * step_mm)).abs() < 1e-9, "{after:?}");
    let tail: Vec<_> = sink.0[writes_before..].to_vec();
    let grant = tail.iter().position(|(_, op)| matches!(op, ReturnOp::Grant(_))).expect("granted again");
    assert!(tail[..grant].iter().any(|(_, op)| matches!(op, ReturnOp::SetInput { .. })), "{tail:?}");
    let snapshot = sim.snapshot(Instant::now());
    assert!(snapshot.warnings.iter().any(|w| w.code == warning::SESSION_BOARD_RESTARTED));
}

#[test]
fn the_ask_restart_policy_waits_for_an_answer_and_keep_workpiece_gives_it() {
    let mut sim = simulation(mill(), vec![]);
    sim.set_restart_policy(RestartPolicy::Ask);
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    let t = boot_time();
    let mut first = boot(0, 1);
    first.push(pace_report(0, 1, t));
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(first)]), &mut sink);
    assert!(!sim.snapshot(Instant::now()).session.is_answer_required, "no question at first boot");
    let mut second = boot(0, 2);
    for e in &mut second {
        e.time = SimTime(e.time.0 + t + 10_000);
    }
    sim.on_item(PipelineItem::Events(second));
    assert!(sim.snapshot(Instant::now()).session.is_answer_required);
    sim.command(&ControlCommand::KeepWorkpiece, 0).unwrap();
    assert!(!sim.snapshot(Instant::now()).session.is_answer_required);
}

#[test]
fn reattaching_a_board_discards_late_events_and_lifecycle_from_its_old_channel() {
    let mut sim = simulation(mill(), vec![]);
    sim.attach("board0", 1);
    sim.on_item(PipelineItem::Events(boot(0, 1)));
    sim.on_idle();
    sim.attach("board0", 2);
    sim.on_item(PipelineItem::Generation { board: 0, generation: 1, ended: None });
    sim.on_item(PipelineItem::Events(boot(0, 1)));
    sim.on_idle();
    assert_eq!(sim.boards()[0].generation, Some(2));
    assert_eq!(sim.boards()[0].phase, BoardPhase::AwaitingHello);
    sim.on_item(PipelineItem::Events(boot(0, 2)));
    sim.on_idle();
    assert_eq!(sim.boards()[0].phase, BoardPhase::Running);
}

#[test]
fn more_declared_actuators_than_bound_is_a_finding() {
    let mut def = mill();
    def.actuators[2].board = Some(BoardId::from_index(1));
    for input in &mut def.inputs {
        input.pin.board = Some(BoardId::from_index(0));
    }
    for actuator in &mut def.actuators[..2] {
        actuator.board = Some(BoardId::from_index(0));
    }
    spindle_on_board0(&mut def);
    let boards = vec![board(0, &def), board(1, &def)];
    let mut sim = simulation(def, boards);
    assert_eq!(sim.failure(), None, "the definition is valid");
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    let mut boot0 = boot(0, 1);
    boot0.push(pace_report(0, 1, boot_time()));
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(boot0)]), &mut sink);
    let snapshot = sim.snapshot(Instant::now());
    assert!(
        snapshot.warnings.iter().any(|w| w.code == warning::SESSION_CONFIG_INCOMPATIBLE
            && w.subject.as_deref() == Some("board0")),
        "{:?}",
        snapshot.warnings
    );
    assert_eq!(snapshot.session.boards[0].phase, BoardPhase::Running);
}

#[test]
fn two_boards_with_interleaved_records() {
    let mut def = mill();
    for actuator in &mut def.actuators {
        actuator.board = Some(BoardId::from_index(0));
    }
    spindle_on_board0(&mut def);
    for input in &mut def.inputs {
        input.pin.board = Some(BoardId::from_index(u8::from(input.input_id.as_str() == "y_min")));
    }
    let boards = vec![board(0, &def), board(1, &def)];
    let mut sim = simulation(def, boards);
    sim.attach("board0", 1);
    sim.attach("board1", 1);
    let mut merged: Vec<BenchEvent> = boot(0, 1).into_iter().chain(boot(1, 1)).collect();
    let t = boot_time();
    merged.push(pace_report(0, 1, t));
    merged.push(pace_report(1, 1, t));
    for i in 1..=40 {
        merged.push(step(0, 1, t + i * 10, true));
        merged.push(pace_report(1, 1, t + i * 10));
    }
    merged.sort_by_key(|e| e.time);
    let mut sink = Recorder::default();
    let mut items: VecDeque<_> = merged.chunks(7).map(|c| PipelineItem::Events(c.to_vec())).collect();
    run(&mut sim, &mut items, &mut sink);
    assert!(sim.boards().iter().all(|b| b.phase == BoardPhase::Running));
    assert_eq!(sink.inputs(1), 1, "y_min is wired to board 1");
    assert_eq!(sink.inputs(0), 3);
    for slot in [0, 1] {
        let (grant, input) = sink.first_grant_after_inputs(slot);
        assert!(grant.is_some_and(|g| input.is_some_and(|i| i < g)), "slot {slot}: {:?}", sink.0);
    }
    assert_eq!(sim.machine_state().unwrap().actuators[0].step_total_forward, 40);
}

#[test]
fn no_grant_before_the_initial_overrides() {
    let mut sim = simulation(mill(), vec![]);
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    let mut first = boot(0, 1);
    first.push(pace_report(0, 1, boot_time()));
    sim.on_item(PipelineItem::Events(first));
    sim.pace(0);
    sim.flush(&mut sink);
    assert!(sink.grants(0).is_empty(), "declarations not complete yet: {:?}", sink.0);
    sim.on_idle();
    sim.pace(0);
    sim.flush(&mut sink);
    let order: Vec<&ReturnOp> = sink.0.iter().map(|(_, op)| op).collect();
    let grant = order.iter().position(|op| matches!(op, ReturnOp::Grant(_))).expect("a grant");
    let inputs = order.iter().filter(|op| matches!(op, ReturnOp::SetInput { .. })).count();
    assert_eq!(inputs, 4, "x_min, y_min, z_max and probe: {order:?}");
    assert!(order[grant..].iter().all(|op| !matches!(op, ReturnOp::SetInput { .. })), "{order:?}");
    assert_eq!(sink.grants(0), vec![boot_time() + 100_000]);

    // A limit acknowledged by the board cannot drive grants faster than the live clock.
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, boot_time() + 100_000)]));
    sim.pace(0);
    sim.flush(&mut sink);
    assert_eq!(sink.grants(0), vec![boot_time() + 100_000]);
    sim.pace(10_000);
    sim.flush(&mut sink);
    assert_eq!(sink.grants(0).last(), Some(&(boot_time() + 110_000)));
}

#[test]
fn firmware_idle_input_releases_and_is_preserved_across_board_generations() {
    let mut sim = simulation(mill(), vec![]);
    let mut sink = Recorder::default();
    let board = BoardId::from_index(0);
    let pin = PinIndex(48);
    sim.attach("board0", 1);
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(boot(0, 1))]), &mut sink);
    sink.0.clear();

    let release = ControlCommand::SetInputFirmwareIdle { board: board.clone(), pin };
    sim.command(&release, 0).unwrap();
    sim.command(&release, 0).unwrap();
    sim.flush(&mut sink);
    assert!(
        matches!(sink.0.as_slice(), [(0, ReturnOp::ReleaseInput { pin: released, .. })] if *released == pin)
    );
    sink.0.clear();

    sim.attach("board0", 2);
    let mut events = boot(0, 2);
    events.push(pace_report(0, 2, boot_time()));
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(events)]), &mut sink);
    let release = sink
        .0
        .iter()
        .position(|(_, op)| matches!(op, ReturnOp::ReleaseInput { pin: released, .. } if *released == pin))
        .unwrap();
    let grant = sink.0.iter().position(|(_, op)| matches!(op, ReturnOp::Grant(_))).unwrap();
    assert!(release < grant);
    assert!(!sink
        .0
        .iter()
        .any(|(_, op)| matches!(op, ReturnOp::SetInput { pin: driven, .. } if *driven == pin)));
    sink.0.clear();

    sim.command(&ControlCommand::SetInputOverride { board, pin, level: None }, 0).unwrap();
    sim.flush(&mut sink);
    assert!(matches!(sink.0.as_slice(), [(0, ReturnOp::SetInput { pin: driven, .. })] if *driven == pin));
}

#[test]
fn running_acknowledgements_bound_grants_to_the_board_clock_after_restart() {
    use bench_simulator::pace::GRANT_AHEAD_US;

    let mut sim = simulation(mill(), vec![]);
    let mut sink = Recorder::default();
    let boot_at = boot_time();
    for (generation, wall_at) in [(1, 0), (2, 120_000_000)] {
        sim.attach("board0", generation);
        let mut events = boot(0, generation);
        events.push(pace_report(0, generation, boot_at));
        sim.on_item(PipelineItem::Events(events));
        sim.on_idle();
        sim.pace(wall_at);
        sim.flush(&mut sink);
        let ceiling = boot_at + GRANT_AHEAD_US;
        assert_eq!(sink.grants(0), vec![ceiling]);
        sink.0.clear();

        // More than the 10 ms grant step (`pace::MIN_CLOCK_STEP_US`) past boot, so the raised limit is granted.
        let running_at = boot_at + 20_000;
        sim.on_item(PipelineItem::Events(vec![event(
            0,
            generation,
            running_at,
            BenchEventKind::PaceReport { limit: SimTime(ceiling), held: false, ring: None },
        )]));
        // The playback clock must also have run past the raised limit, or it caps the grant instead.
        sim.pace(wall_at + 20_000);
        sim.flush(&mut sink);
        assert_eq!(sink.grants(0), vec![running_at + GRANT_AHEAD_US]);
        sink.0.clear();
    }
}

/// A sink whose firmware end is gone.
struct Gone;

/// A turn over heavy items ends on its time budget, so requests are served between them (the max-speed
/// replay 503), and the remaining items are handled by later turns.
#[test]
fn a_pump_turn_over_slow_items_ends_early() {
    let mut sim = simulation(mill(), vec![]);
    let mut left = 8;
    let mut next = || {
        std::thread::sleep(std::time::Duration::from_millis(20));
        (left > 0).then(|| {
            left -= 1;
            PipelineItem::Events(Vec::new())
        })
    };
    let handled = pump(&mut sim, &mut next, &mut Recorder::default(), 0);
    assert!((1..8).contains(&handled), "handled {handled}");
}
