//! Part of `simulation_loop`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

#[test]
pub(super) fn same_generation_reattach_reasserts_inputs_after_a_fresh_firmware_watermark() {
    let mut sim = simulation(mill(), vec![]);
    sim.attach("board0", 1);
    let boot = boot(0, 1);
    let t = boot.last().unwrap().time.0;
    let mut sink = Recorder::default();
    sim.on_item(PipelineItem::Events(boot.clone()));
    sim.on_idle();
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, t)]));
    sim.pace(0);
    sim.flush(&mut sink);
    let pin = PinIndex(48);
    sim.command(
        &ControlCommand::SetInputOverride { board: BoardId::from_index(0), pin, level: Some(true) },
        0,
    )
    .unwrap();
    sim.discard_pending();
    let before = sim.machine_state().unwrap().axis_positions.clone();
    let ceiling = t + 100_000;
    sim.attach("board0", 1);
    // An already queued pace report cannot reopen grants before the recovery handshake.
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, ceiling)]));
    let mut recovered = Recorder::default();
    sim.pace(100_000);
    sim.flush(&mut recovered);
    assert_eq!(recovered.0, [(0, ReturnOp::RequestHello)]);
    let mut reply: Vec<_> = boot
        .into_iter()
        .map(|mut event| {
            event.time = SimTime(ceiling);
            event
        })
        .collect();
    reply.push(pace_report(0, 1, ceiling));
    sim.on_item(PipelineItem::Events(reply));
    sim.pace(200_000);
    sim.flush(&mut recovered);
    assert!(recovered
        .0
        .iter()
        .any(|(_, op)| matches!(op, ReturnOp::SetInput { pin: p, level: true, .. } if *p == pin)));
    let (grant, last_input) = recovered.first_grant_after_inputs(0);
    assert!(grant.is_some_and(|grant| last_input.is_some_and(|input| input < grant)), "{:?}", recovered.0);
    assert!(recovered.grants(0).iter().all(|grant| *grant > ceiling));
    assert_eq!(sim.machine_state().unwrap().axis_positions, before);
}

#[test]
pub(super) fn pause_withholds_grants_and_keeps_records_queued() {
    let mut sim = simulation(mill(), vec![]);
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    let t = boot_time();
    let mut first = boot(0, 1);
    first.push(pace_report(0, 1, t));
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(first)]), &mut sink);
    assert_eq!(sink.grants(0).len(), 1);
    sim.command(&ControlCommand::Pause, 0).unwrap();
    assert_eq!(sim.session_state(), SessionState::Held);
    let mut queued: VecDeque<PipelineItem> = (1..=30)
        .map(|i| PipelineItem::Events(vec![step(0, 1, t + i * 10, true), pace_report(0, 1, t + i * 10)]))
        .collect();
    let applied = sim.snapshot(Instant::now()).counters.events;
    for _ in 0..5 {
        assert_eq!(pump(&mut sim, &mut || queued.pop_front(), &mut sink, 0), 0);
    }
    assert_eq!(queued.len(), 30, "records stay queued while paused");
    assert_eq!(sink.grants(0).len(), 1, "no grant while paused");
    let snapshot = sim.snapshot(Instant::now());
    assert_eq!(snapshot.session.hold_causes, vec!["user_pause".to_owned()]);
    sim.command(&ControlCommand::Resume, 0).unwrap();
    run(&mut sim, &mut queued, &mut sink);
    assert_eq!(sim.snapshot(Instant::now()).counters.events, applied + 60, "nothing lost");
    assert_eq!(sim.machine_state().unwrap().actuators[0].step_total_forward, 30);
    assert_eq!(sink.grants(0).last(), Some(&(t + 100_000)), "resume cannot spend paused wall time");
    // An increase of 300 microseconds is below the 10 ms grant step: it waits for a larger one.
    sim.pace(300);
    sim.flush(&mut sink);
    assert_eq!(sink.grants(0).last(), Some(&(t + 100_000)));
}

#[test]
pub(super) fn paused_live_step_stops_at_the_exact_additional_limit() {
    let mut sim = simulation(mill(), vec![]);
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    let start = boot_time();
    let mut first = boot(0, 1);
    first.push(pace_report(0, 1, start));
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(first)]), &mut sink);
    let paused_at = start + 100_000;
    assert_eq!(sink.grants(0), vec![paused_at]);
    let step = ControlCommand::StepLiveTime(137_000);
    assert!(sim.command(&step, 0).is_err());
    sim.command(&ControlCommand::Pause, 0).unwrap();
    assert!(sim.command(&step, 0).is_err(), "the previous grant is still outstanding");
    assert!(!sim.snapshot(Instant::now()).session.can_step);
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, paused_at)]));
    assert!(sim.snapshot(Instant::now()).session.can_step);
    sim.command(&step, 0).unwrap();
    assert!(!sim.snapshot(Instant::now()).session.can_step);
    assert!(sim.command(&step, 0).is_err(), "the step is still outstanding");

    sim.pace(0);
    sim.flush(&mut sink);
    let first_limit = paused_at + 100_000;
    assert_eq!(sink.grants(0), vec![paused_at, first_limit]);
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, first_limit)]));
    sim.pace(1_000);
    sim.flush(&mut sink);
    let final_limit = paused_at + 137_000;
    assert_eq!(sink.grants(0), vec![paused_at, first_limit, final_limit]);
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, final_limit)]));
    sim.pace(20_000);
    sim.flush(&mut sink);
    assert_eq!(sink.grants(0), vec![paused_at, first_limit, final_limit]);
    assert_eq!(sim.session_state(), SessionState::Held);
    let snapshot = sim.snapshot(Instant::now());
    assert!(snapshot.session.can_step);
    assert_eq!(snapshot.session.max_sim_time_us, snapshot.sim_time_us);
}

#[test]
pub(super) fn commands_validate_their_arguments() {
    let mut sim = simulation(mill(), vec![]);
    assert_eq!(
        sim.command(&ControlCommand::SetPlaybackSpeed(0.01), 0).unwrap_err().code,
        "command.invalid_argument"
    );
    sim.command(&ControlCommand::SetPlaybackSpeed(4.0), 0).unwrap();
    assert!(
        (sim.snapshot(Instant::now()).session.playback_speed - 1.0).abs() < 1e-12,
        "live is capped at 1x"
    );
    assert_eq!(
        sim.command(&ControlCommand::Seek { sim_time_us: 1 }, 0).unwrap_err().code,
        "command.unsupported"
    );
    let spool =
        |extruder: &str, length_mm| ControlCommand::ReplaceSpool { extruder: extruder.into(), length_mm };
    for bad in [spool("nope", None), spool("nope", Some(f64::NAN)), spool("nope", Some(0.0))] {
        assert_eq!(sim.command(&bad, 0).unwrap_err().code, "command.invalid_argument");
    }
    let load = |tool: Option<&str>| ControlCommand::LoadTool { tool: tool.map(str::to_owned) };
    assert_eq!(sim.command(&load(Some("nope")), 0).unwrap_err().code, "command.invalid_argument");
    sim.command(&load(Some("endmill_3mm_2f")), 0).unwrap();
    assert_eq!(
        sim.machine_state().unwrap().active_tool.as_ref().map(bench_types::ToolId::as_str),
        Some("endmill_3mm_2f")
    );
    sim.command(&load(None), 0).unwrap();
    assert!(sim.machine_state().unwrap().active_tool.is_none());
    sim.command(&ControlCommand::ClearWarnings, 0).unwrap();
    sim.command(&ControlCommand::ReloadDefinition, 0).unwrap();
    sim.command(&ControlCommand::ResetSession { keep_workpieces: true }, 0).unwrap();
    assert!(sim.machine_state().unwrap().active_tool.is_none(), "an emptied spindle stays empty");
    sim.command(&load(Some("endmill_3mm_2f")), 0).unwrap();
    for again in [ControlCommand::ReloadDefinition, ControlCommand::ResetSession { keep_workpieces: true }] {
        sim.command(&again, 0).unwrap();
        let tool = sim.machine_state().unwrap().active_tool.clone();
        assert_eq!(tool.as_ref().map(bench_types::ToolId::as_str), Some("endmill_3mm_2f"), "{again:?}");
    }
    let mut passthrough = Simulation::new("m1", 1, Arc::new(NullLogger));
    assert_eq!(
        passthrough.command(&ControlCommand::ReloadDefinition, 0).unwrap_err().code,
        "command.no_definition"
    );
}

#[test]
pub(super) fn an_invalid_definition_is_not_started() {
    let mut def = mill();
    def.axes.clear();
    let mut sim = simulation(def, vec![]);
    assert_eq!(sim.session_state(), SessionState::Failed);
    assert!(sim.machine_state().is_none());
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    let mut first = boot(0, 1);
    first.push(pace_report(0, 1, boot_time()));
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(first)]), &mut sink);
    assert!(sink.grants(0).is_empty(), "a failed session is not granted");
    assert!(sim.snapshot(Instant::now()).session.hold_causes.contains(&"definition_invalid".to_owned()));
}

#[test]
pub(super) fn control_loop_exits_quickly_when_main_closes_the_socket() {
    use bench_wire::channel::{ControlChannel, Received};
    use bench_wire::ipc::{ConfigureSim, MainToSim, SimToMain};
    use std::os::fd::AsRawFd;
    let (main_end, child_end) = ControlChannel::pair().unwrap();
    let server = std::thread::spawn(move || bench_simulator::control::serve(&child_end));
    assert!(matches!(
        main_end.recv::<SimToMain>(5000),
        Received::Message { message: SimToMain::Hello(_), .. }
    ));
    let json =
        SimulatorSetup { machine_revision: None, definition: mill(), boards: vec![] }.to_json().unwrap();
    let configure = ConfigureSim {
        machine_id: "m1".into(),
        generation: 1,
        definition_json: json,
        data_dir: String::new(),
    };
    main_end.send(1, &MainToSim::Configure(configure), &[]).unwrap();
    let (record_main, _record_firmware) = std::os::unix::net::UnixStream::pair().unwrap();
    let attach =
        MainToSim::AttachBoard { board_id: "board0".into(), board_generation: 1, boot_errors: Vec::new() };
    main_end.send(2, &attach, &[record_main.as_raw_fd()]).unwrap();
    main_end.send(3, &MainToSim::Command(ControlCommand::Pause), &[]).unwrap();
    let end = Instant::now() + std::time::Duration::from_secs(5);
    let mut replied = false;
    while !replied && Instant::now() < end {
        if let Received::Message { message: SimToMain::CommandReply(reply), header, .. } =
            main_end.recv::<SimToMain>(100)
        {
            assert_eq!((header.request_id, reply.result), (3, Ok(())));
            replied = true;
        }
    }
    assert!(replied, "the pause command was answered");
    let closed = Instant::now();
    drop(main_end);
    assert_eq!(server.join().unwrap(), 0);
    assert!(closed.elapsed() < std::time::Duration::from_millis(500), "took {:?}", closed.elapsed());
}

/// Regression (M3b live check): an idle board whose pace reports carry a grant limit far ahead of its clock is
/// not "lagging" (the old lag was limit minus processed time and held idle boards about once a second); records
/// queued by the ingest layer but not yet processed are.
#[test]
pub(super) fn simulation_lag_counts_received_records_not_the_grant_limit() {
    let mut sim = simulation(mill(), vec![]);
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    let t = boot_time();
    let mut first = boot(0, 1);
    first.push(pace_report(0, 1, t));
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(first)]), &mut sink);
    for k in 1..=40_u64 {
        let now = t + k * 100_000;
        let ahead = event(
            0,
            1,
            now,
            BenchEventKind::PaceReport { limit: SimTime(now + 900_000), held: false, ring: None },
        );
        sim.set_ingest_load(0.0, now);
        let mut once = Some(PipelineItem::Events(vec![ahead]));
        pump(&mut sim, &mut || once.take(), &mut sink, k * 100_000);
        assert_ne!(
            sim.flow_status().flow.state,
            bench_types::resolution::FlowStateKind::Held,
            "idle board held at step {k}"
        );
    }
    // Two simulated seconds received but not processed: held for simulation lag.
    let processed = t + 40 * 100_000;
    for k in 41..=80_u64 {
        sim.set_ingest_load(0.0, processed + 2_000_000);
        pump(&mut sim, &mut || None, &mut sink, k * 100_000);
    }
    let status = sim.flow_status();
    assert_eq!(status.flow.state, bench_types::resolution::FlowStateKind::Held);
    assert_eq!(status.flow.primary, Some(bench_types::resolution::FlowCause::SimulationLag));
}

#[test]
pub(super) fn a_recording_that_lost_entries_is_warned_once() {
    let mut sim = simulation(mill(), vec![]);
    let status = |is_lossy| bench_types::snapshot::RecordingStatus {
        name: "take-1".into(),
        bytes: 10,
        records: 1,
        started_sim_time_us: 0,
        is_lossy,
        is_failed: false,
    };
    let warned = |sim: &mut Simulation| {
        let snapshot = sim.snapshot(Instant::now());
        snapshot.warnings.iter().filter(|w| w.code == warning::RECORDING_LOSSY).count()
    };
    sim.set_recording(Some(status(false)));
    assert_eq!(warned(&mut sim), 0);
    sim.set_recording(Some(status(true)));
    sim.set_recording(Some(bench_types::snapshot::RecordingStatus { bytes: 20, ..status(true) }));
    assert_eq!(warned(&mut sim), 1);
}

impl ReturnSink for Gone {
    fn write(&mut self, _slot: u8, _ops: &[ReturnOp]) {}

    fn is_closed(&self, _slot: u8) -> bool {
        true
    }
}

#[test]
pub(super) fn an_input_change_on_a_closed_firmware_channel_is_reported_once() {
    let mut sim = simulation(mill(), vec![]);
    sim.attach("board0", 1);
    sim.on_item(PipelineItem::Events(boot(0, 1)));
    sim.on_idle();
    sim.flush(&mut Recorder::default());
    for level in [true, false] {
        let board = BoardId::from_index(0);
        let command = ControlCommand::SetInputOverride { board, pin: PinIndex(48), level: Some(level) };
        sim.command(&command, 0).unwrap();
        sim.pace(0);
        sim.flush(&mut Gone);
    }
    let warnings = sim.snapshot(Instant::now()).warnings;
    assert_eq!(
        warnings.iter().filter(|w| w.code == warning::RETURN_CHANNEL_UNAVAILABLE).count(),
        1,
        "{warnings:?}"
    );
}

#[test]
pub(super) fn a_custom_process_is_reported_as_unmodelled() {
    let mut definition = mill();
    definition.processes.push(bench_config::definition::ProcessSelection {
        process: bench_config::definition::ProcessKind::Custom,
        tool_mount: None,
    });
    let mut sim = simulation(definition, vec![]);
    let warnings = sim.snapshot(Instant::now()).warnings;
    assert!(warnings.iter().any(|w| w.code == warning::UNSUPPORTED_FEATURE), "{warnings:?}");
}
