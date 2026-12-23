use super::*;

#[test]
fn spherical_probe_drives_the_board_on_contact_and_releases_after_retraction() {
    let mut sim = simulation(mill(), vec![]);
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(boot(0, 1))]), &mut sink);
    let tip = sim.machine_state().unwrap().tool_in_part.translation;
    let stock = serde_json::json!({
        "id": "test_stock", "name": "Test stock",
        "shape": { "kind": "box", "size_mm": [8.0, 8.0, 5.0] },
        "origin_in_machine_mm": [tip.x - 4.0, tip.y - 4.0, tip.z - 6.04],
        "material": "aluminium_6061", "pitch_mm": 0.1, "resolution_mode": "optimized",
    });
    sim.command(&ControlCommand::CreateWorkpiece(stock.to_string()), 0).expect("stock creation");
    let start = boot_time() + 1;
    let run_z = |sim: &mut Simulation, sink: &mut Recorder, offset: u64, positive| {
        let steps = (1..=if positive { 96 } else { 64 })
            .map(|n| {
                event(
                    0,
                    1,
                    start + (offset + n) * 1_000,
                    BenchEventKind::Step { actuator: bench_types::ActuatorId(2), positive },
                )
            })
            .collect();
        sim.on_item(PipelineItem::Events(steps));
        let end = if positive { 97 } else { 65 };
        sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, start + (offset + end) * 1_000)]));
        sim.flush(sink);
    };
    let input_level = |sink: &Recorder, expected| {
        sink.0.iter().any(|(slot, op)| {
            *slot == 0
                && matches!(op,
            ReturnOp::SetInput { pin, level, .. } if pin.0 == 26 && *level == expected)
        })
    };
    sink.0.clear();
    run_z(&mut sim, &mut sink, 0, false);
    assert!(sim.machine_state().unwrap().probes[0].triggered, "the descending tip reached the stock");
    assert!(input_level(&sink, true), "contact was sent to board0 PB10");
    sink.0.clear();
    run_z(&mut sim, &mut sink, 70, true);
    assert!(!sim.machine_state().unwrap().probes[0].triggered, "the retracted tip left the stock");
    assert!(input_level(&sink, false), "release was sent to board0 PB10");
}

#[test]
fn a_pending_probe_transition_caps_pacing_until_the_input_is_queued() {
    use bench_types::resolution::{ResolutionCommand, ResolutionMode, ResolutionPolicyPatch};

    let mut definition = mill();
    definition.probes[0].debounce_us = 50_000;
    let mut sim = simulation(definition, vec![]);
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(boot(0, 1))]), &mut sink);
    let tip = sim.machine_state().unwrap().tool_in_part.translation;
    let stock = serde_json::json!({
        "id": "probe_stock", "name": "Probe stock",
        "shape": { "kind": "box", "size_mm": [8.0, 8.0, 5.0] },
        "origin_in_machine_mm": [tip.x - 4.0, tip.y - 4.0, tip.z - 6.001],
        "material": "aluminium_6061", "pitch_mm": 0.1,
    });
    sim.command(&ControlCommand::CreateWorkpiece(stock.to_string()), 0).unwrap();
    let start = boot_time() + 1_000;
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, start)]));
    sim.pace(0);
    sim.flush(&mut sink);
    let first = sink.grants(0)[0];
    let descended_at = first - 1_000;
    let down = event(
        0,
        1,
        descended_at,
        BenchEventKind::Step { actuator: bench_types::ActuatorId(2), positive: false },
    );
    sink.0.clear();
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, descended_at - 1_000), down]));
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, first)]));
    let version_before = sim.snapshot(Instant::now()).workpiece.unwrap().version;
    let full = ResolutionCommand::SetPolicy {
        patch: ResolutionPolicyPatch { mode: Some(ResolutionMode::Full), ..Default::default() },
    };
    sim.command(&ControlCommand::Resolution(serde_json::to_string(&full).unwrap()), 100_000).unwrap();
    let version_after = sim.snapshot(Instant::now()).workpiece.unwrap().version;
    assert!(version_after > version_before, "Full mode rebuilt the stock tiles while the edge was pending");
    sim.pace(100_000);
    sim.flush(&mut sink);
    assert!(!sim.machine_state().unwrap().probes[0].triggered);
    assert_eq!(sink.inputs(0), 0, "debounce is still pending");
    let deadline = sink.grants(0)[0];
    assert!(
        (descended_at + 49_000..=descended_at + 50_000).contains(&deadline),
        "grant {deadline} must end at the contact time plus debounce"
    );

    sink.0.clear();
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, deadline)]));
    sim.pace(200_000);
    sim.flush(&mut sink);
    assert!(sim.machine_state().unwrap().probes[0].triggered);
    assert!(
        matches!(sink.0.as_slice(), [
            (0, ReturnOp::SetInput { pin, level: true, .. }),
            (0, ReturnOp::Grant(next)),
        ] if pin.0 == 26 && *next > deadline),
        "the probe override must precede the next grant: {:?}",
        sink.0
    );
}

#[test]
fn armed_probe_waits_for_each_watermark_and_writes_the_pin_before_advancing() {
    paced_probe_contact(bench_types::api::ProbePacing::Lockstep, 5_000);
    paced_probe_contact(bench_types::api::ProbePacing::Lockstep, 20_000);
}

#[test]
fn lookahead_preserves_normal_grants_and_writes_the_edge_before_the_board_holds() {
    paced_probe_contact(bench_types::api::ProbePacing::Lookahead, 5_000);
    paced_probe_contact(bench_types::api::ProbePacing::Lookahead, 20_000);
}

fn paced_probe_contact(mode: bench_types::api::ProbePacing, feed_um_s: u32) {
    use bench_simulator::pace::GRANT_AHEAD_US;
    use bench_types::api::ProbePacing;
    use bench_types::resolution::FlowCause;
    use bench_types::{ActuatorId, PinIndex};

    let mut def = mill();
    // The second tip shares the electrical input but is too short to touch
    // the stock. Exercise both orders of the shared sensors at disarm.
    if mode == ProbePacing::Lockstep {
        let mut secondary = def.probes[0].clone();
        secondary.probe_id = "short_tip".into();
        secondary.tip = bench_config::definition::ProbeTip::Point;
        // At 5 mm/s the short tip is outside the 0.5 mm pacing window.
        def.probes.insert(usize::from(feed_um_s != 5_000), secondary);
    }
    let mut sim = simulation(def, vec![]);
    sim.command(&ControlCommand::SetProbePacing(mode), 0).unwrap();
    let lockstep = mode == ProbePacing::Lockstep;
    // Lockstep windows move the tool at most 1 µm (`PROBE_TRAVEL_UM`), never shorter than the default 50 µs.
    let window = if lockstep { 50.max(1_000_000 / u64::from(feed_um_s)) } else { GRANT_AHEAD_US };
    let other_mode = if lockstep { ProbePacing::Lookahead } else { ProbePacing::Lockstep };
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(boot(0, 1))]), &mut sink);
    let tip = sim.machine_state().unwrap().tool_in_part.translation;
    let stock = serde_json::json!({
        "id": "probe_stock", "name": "Probe stock",
        "shape": { "kind": "box", "size_mm": [8.0, 8.0, 5.0] },
        "origin_in_machine_mm": [tip.x - 4.0, tip.y - 4.0, tip.z - 6.001],
        "material": "aluminium_6061", "pitch_mm": 0.1,
    });
    sim.command(&ControlCommand::CreateWorkpiece(stock.to_string()), 0).unwrap();
    let initial = boot_time() + 1_000;
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, initial)]));
    sim.pace(0);
    sim.flush(&mut sink);
    let first = sink.grants(0)[0];
    let cycle = |time, feed_um_s| {
        event(0, 1, time, BenchEventKind::ProbeCycle { pin: PinIndex(26), token: 7, feed_um_s })
    };

    sink.0.clear();
    sim.on_item(PipelineItem::Events(vec![cycle(first - 20, Some(feed_um_s))]));
    assert_eq!(
        sim.command(&ControlCommand::SetProbePacing(other_mode), 100_000).unwrap_err().code,
        "command.state_conflict"
    );
    sim.pace(100_000);
    sim.flush(&mut sink);
    assert!(sink.0.is_empty(), "the earlier grant must finish before probing begins");
    assert_eq!(sim.flow_status().flow.primary == Some(FlowCause::ProbePending), lockstep);

    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, first)]));
    sim.pace(100_000);
    sim.flush(&mut sink);
    let next = first + window;
    assert_eq!(
        sink.0,
        vec![(0, ReturnOp::ProbeReady { pin: PinIndex(26), token: 7 }), (0, ReturnOp::Grant(next)),]
    );

    sink.0.clear();
    let running =
        event(0, 1, first, BenchEventKind::PaceReport { limit: SimTime(next), held: false, ring: None });
    let down = event(0, 1, first + 20, BenchEventKind::Step { actuator: ActuatorId(2), positive: false });
    if !lockstep {
        sim.on_item(PipelineItem::Events(vec![running.clone()]));
        sim.pace(100_000 + window);
        sim.flush(&mut sink);
        assert!(
            sink.0.is_empty(),
            "acknowledging a grant without advancing time must not extend the probe window"
        );
    }
    sim.on_item(PipelineItem::Events(vec![running, down]));
    sim.pace(if lockstep { 100_000 } else { 100_000 + window });
    sim.flush(&mut sink);
    let is_contact =
        |op| matches!(op, (0, ReturnOp::SetInput { pin: PinIndex(26), level: true, at_us, .. }) if at_us > 0);
    if !lockstep {
        assert!(
            sink.0.len() == 1 && is_contact(sink.0[0]),
            "lookahead sends the edge while the board is still running"
        );
        assert!(sim
            .snapshot(Instant::now())
            .warnings
            .iter()
            .any(|warning| warning.code == "PROBE_LATE_EDGE"));
        return;
    }
    assert!(sink.0.is_empty(), "the delivered step is not a completion watermark");

    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, next)]));
    sim.pace(101_000);
    sim.flush(&mut sink);
    assert!(sink.0.len() == 2 && is_contact(sink.0[0]) && sink.0[1] == (0, ReturnOp::Grant(next + window)));
    assert!(!sim.snapshot(Instant::now()).warnings.iter().any(|warning| warning.code == "PROBE_LATE_EDGE"));

    sink.0.clear();
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, next + window), cycle(next + window, None)]));
    sim.pace(200_000);
    sim.flush(&mut sink);
    assert_ne!(sim.flow_status().flow.primary, Some(FlowCause::ProbePending));
    assert!(sink.grants(0)[0] > next + 2 * window, "disarming restores the normal grant window");
    assert!(!sim.snapshot(Instant::now()).warnings.iter().any(|warning| warning.code == "PROBE_NO_CONTACT"));
}

#[test]
fn an_expired_probe_forecast_does_not_trigger_the_pin_or_stall_grants() {
    use bench_types::{ActuatorId, PinIndex};

    let mut sim = simulation(mill(), vec![]);
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(boot(0, 1))]), &mut sink);
    let tip = sim.machine_state().unwrap().tool_in_part.translation;
    let stock = serde_json::json!({
        "id": "probe_stock", "name": "Probe stock",
        "shape": { "kind": "box", "size_mm": [8.0, 8.0, 5.0] },
        "origin_in_machine_mm": [tip.x - 4.0, tip.y - 4.0, tip.z - 6.004],
        "material": "aluminium_6061", "pitch_mm": 0.1,
    });
    sim.command(&ControlCommand::CreateWorkpiece(stock.to_string()), 0).unwrap();
    let initial = boot_time() + 1_000;
    let arm = event(
        0,
        1,
        initial,
        BenchEventKind::ProbeCycle { pin: PinIndex(26), token: 7, feed_um_s: Some(100_000) },
    );
    sim.on_item(PipelineItem::Events(vec![arm, pace_report(0, 1, initial)]));
    sim.pace(0);
    sim.flush(&mut sink);
    let first = sink.grants(0)[0];
    assert_eq!(first, initial + 50);

    sink.0.clear();
    let down = event(0, 1, first - 1, BenchEventKind::Step { actuator: ActuatorId(2), positive: false });
    sim.on_item(PipelineItem::Events(vec![down, pace_report(0, 1, first)]));
    sim.pace(5_000);
    sim.flush(&mut sink);
    let forecast = sink.grants(0)[0];
    assert!(
        (first + 1..first + 50).contains(&forecast),
        "forecast capped the next window: {forecast} after {first}"
    );
    assert_eq!(sink.inputs(0), 0);

    sink.0.clear();
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, forecast)]));
    sim.pace(6_000);
    sim.flush(&mut sink);
    assert_eq!(sink.0, vec![(0, ReturnOp::Grant(forecast + 50))]);
    assert!(!sim.machine_state().unwrap().probes[0].triggered);
}

#[test]
fn a_probing_cycle_that_touches_nothing_is_reported_when_it_ends() {
    use bench_types::PinIndex;

    let mut sim = simulation(mill(), vec![]);
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(boot(0, 1))]), &mut sink);
    let cycle = |time, feed_um_s| {
        event(0, 1, time, BenchEventKind::ProbeCycle { pin: PinIndex(26), token: 3, feed_um_s })
    };
    let missed = |sim: &mut Simulation| {
        sim.snapshot(Instant::now()).warnings.iter().any(|warning| warning.code == "PROBE_NO_CONTACT")
    };
    let start = boot_time() + 1_000;
    sim.on_item(PipelineItem::Events(vec![cycle(start, Some(5_000))]));
    assert!(!missed(&mut sim), "the cycle is still running");
    sim.on_item(PipelineItem::Events(vec![cycle(start + 1_000, None)]));
    assert!(missed(&mut sim));
}

#[test]
fn an_active_input_the_firmware_never_reads_is_reported_after_two_seconds() {
    let mut sim = simulation(mill(), vec![]);
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(boot(0, 1))]), &mut sink);
    let tip = sim.machine_state().unwrap().tool_in_part.translation;
    let stock = serde_json::json!({
        "id": "unread_stock", "name": "Unread stock",
        "shape": { "kind": "box", "size_mm": [8.0, 8.0, 5.0] },
        "origin_in_machine_mm": [tip.x - 4.0, tip.y - 4.0, tip.z - 6.04],
        "material": "aluminium_6061", "pitch_mm": 0.1,
    });
    sim.command(&ControlCommand::CreateWorkpiece(stock.to_string()), 0).unwrap();
    let unread = |sim: &mut Simulation| {
        sim.snapshot(Instant::now()).warnings.iter().any(|warning| warning.code == "INPUT_OVERRIDE_UNREAD")
    };
    let start = boot_time() + 1_000;
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, start)]));
    sim.pace(0);
    sim.pace(2_100_000);
    assert!(!unread(&mut sim), "idle inputs are not reported");
    let down = (1..=96)
        .map(|n| {
            let step = BenchEventKind::Step { actuator: bench_types::ActuatorId(2), positive: false };
            event(0, 1, start + n * 1_000, step)
        })
        .collect();
    sim.on_item(PipelineItem::Events(down));
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, start + 100_000)]));
    assert!(sim.machine_state().unwrap().probes[0].triggered);
    sim.pace(3_000_000);
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, start + 300_000)]));
    sim.pace(4_000_000);
    assert!(!unread(&mut sim), "two seconds have not passed");
    sim.pace(5_100_000);
    assert!(unread(&mut sim));
}

#[test]
fn a_probing_cycle_started_with_the_spindle_on_is_reported() {
    use bench_types::PinIndex;

    let mut sim = simulation(mill(), vec![]);
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(boot(0, 1))]), &mut sink);
    let start = boot_time() + 1_000;
    // `PI4!`: low enables the spindle; the duty sets its speed.
    let enable = BenchEventKind::PinLevel { pin: PinIndex(8 * 16 + 4), level: false };
    let speed =
        BenchEventKind::Duty { channel: bench_ingest::event::PwmChannel(1), duty: 0.5, frequency_hz: 1000 };
    let arm = BenchEventKind::ProbeCycle { pin: PinIndex(26), token: 3, feed_um_s: Some(5_000) };
    sim.on_item(PipelineItem::Events(vec![
        event(0, 1, start, enable),
        event(0, 1, start + 1, speed),
        event(0, 1, start + 2, arm),
    ]));
    assert!(sim.snapshot(Instant::now()).warnings.iter().any(|w| w.code == "PROBE_ARMED_WHILE_CUTTING"));
}

#[test]
fn a_replay_with_an_active_input_reports_the_missing_return_channel() {
    let mut sim = simulation(mill(), vec![]);
    sim.configure_replay_speed(None);
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(boot(0, 1))]), &mut sink);
    let tip = sim.machine_state().unwrap().tool_in_part.translation;
    let stock = serde_json::json!({
        "id": "replay_stock", "name": "Replay stock",
        "shape": { "kind": "box", "size_mm": [8.0, 8.0, 5.0] },
        "origin_in_machine_mm": [tip.x - 4.0, tip.y - 4.0, tip.z - 6.04],
        "material": "aluminium_6061", "pitch_mm": 0.1,
    });
    sim.command(&ControlCommand::CreateWorkpiece(stock.to_string()), 0).unwrap();
    let start = boot_time() + 1_000;
    let down = (1..=96)
        .map(|n| {
            let step = BenchEventKind::Step { actuator: bench_types::ActuatorId(2), positive: false };
            event(0, 1, start + n * 1_000, step)
        })
        .collect();
    sim.on_item(PipelineItem::Events(down));
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, start + 100_000)]));
    sim.pace(0);
    let count = sim
        .snapshot(Instant::now())
        .warnings
        .iter()
        .filter(|w| w.code == "RETURN_CHANNEL_UNAVAILABLE")
        .count();
    assert_eq!(count, 1);
}
