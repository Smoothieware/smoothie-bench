//! Machine tests (plan 03 steps 3.6 and 3.7): step accumulation on both templates, declared steps per unit,
//! generation resets, full-state verification, homing jumps and peripheral bindings.
mod support;

use bench_ingest::event::{
    ActuatorDeclaration, ActuatorTotals, BenchEvent, BenchEventKind, BoardFullState, PwmChannel,
    ThermalChannelDeclaration, ThermalChannelIndex,
};
use bench_machine::{Machine, MachineOutput, PeripheralData, SnapshotOutcome, Trust};
use bench_types::warning;
use bench_types::{ActuatorId, BoardId, NullLogger, PinIndex, SimTime, WarningSeverity};
use std::sync::Arc;
use support::{assert_all_close, close, template};

fn machine(id: &str) -> Machine {
    Machine::new(Arc::new(template(id)), &[], Arc::new(NullLogger)).expect("machine builds")
}

fn board0() -> BoardId {
    BoardId::from_index(0)
}

fn event(generation: u32, time: u64, kind: BenchEventKind) -> BenchEvent {
    BenchEvent { ordinal: 0, board: 0, generation, time: SimTime(time), kind }
}

/// Applies `count` steps of one actuator (generation 1) and returns the warnings seen.
fn steps(m: &mut Machine, actuator: u8, positive: bool, count: u32, time: &mut u64) {
    for _ in 0..count {
        *time += 10;
        let out = m.apply(
            &board0(),
            &event(1, *time, BenchEventKind::Step { actuator: ActuatorId(actuator), positive }),
        );
        assert!(out.iter().all(|o| !matches!(o, MachineOutput::Warning(_))), "{out:?}");
    }
    m.refresh_pose();
}

fn full_state(totals: &[(u8, i64, u64, u64)]) -> BenchEventKind {
    BenchEventKind::FullState(Box::new(BoardFullState {
        actuators: totals
            .iter()
            .map(|(a, position, up, down)| ActuatorTotals {
                actuator: ActuatorId(*a),
                position: *position,
                up: *up,
                down: *down,
            })
            .collect(),
        pins: vec![0; 22],
        channels: Vec::new(),
        pwm: None,
    }))
}

fn warnings(out: &[MachineOutput]) -> Vec<(String, WarningSeverity)> {
    out.iter()
        .filter_map(|o| match o {
            MachineOutput::Warning(w) => Some((w.code.clone(), w.severity)),
            _ => None,
        })
        .collect()
}

#[test]
fn seeded_power_on_positions_are_reproducible_and_keep_unlisted_actuators() {
    let mut definition = template("mill_3axis_300");
    let pose = |definition| {
        Machine::new(Arc::new(definition), &[], Arc::new(NullLogger)).unwrap().state().axis_positions.clone()
    };
    definition.power_on.seeded_actuator_positions = Some(bench_config::definition::SeededActuatorPositions {
        seed: 7,
        ranges: vec![(ActuatorId(0), 2.0, 4.0), (ActuatorId(2), -4.0, -2.0)],
    });
    let first = pose(definition.clone());
    assert_eq!(first, pose(definition.clone()));
    assert!((2.0..4.0).contains(&first[0]));
    assert!(first[1].total_cmp(&150.0).is_eq());
    assert!((-4.0..-2.0).contains(&first[2]));
    definition.power_on.seeded_actuator_positions.as_mut().unwrap().ranges.reverse();
    assert_eq!(first, pose(definition.clone()));
    definition.power_on.seeded_actuator_positions.as_mut().unwrap().seed = 8;
    assert_ne!(first, pose(definition));
}

#[test]
fn mill_starts_at_power_on_position_and_steps() {
    let mut m = machine("mill_3axis_300");
    assert_all_close(&m.state().axis_positions, &[150.0, 150.0, -50.0], 0.0);
    let mut time = 0;
    steps(&mut m, 0, true, 400, &mut time);
    steps(&mut m, 2, false, 200, &mut time);
    let s = m.state();
    assert!(
        close(s.axis_positions[0], 151.0, 1e-12) && close(s.axis_positions[2], -50.5, 1e-12),
        "{:?}",
        s.axis_positions
    );
    assert_eq!(s.actuators[0].steps, 400);
    assert_eq!((s.actuators[2].step_total_forward, s.actuators[2].step_total_backward), (0, 200));
    assert!(
        s.tool_pose.translation.abs_diff_eq(glam::DVec3::new(151.0, 0.0, -90.5), 1e-9),
        "{}",
        s.tool_pose.translation
    );
    assert!(s.pose_valid);
    assert_eq!(s.board(&board0()).unwrap().generation, Some(1));
}

#[test]
fn corexy_printer_steps_and_extruder_feeds_filament() {
    let mut m = machine("corexy_printer_250");
    assert!(
        close(m.state().axis_positions[0], 125.0, 1e-12) && close(m.state().axis_positions[1], 125.0, 1e-12)
    );
    let mut time = 0;
    steps(&mut m, 0, true, 80, &mut time);
    let s = m.state();
    assert!(
        close(s.axis_positions[0], 125.5, 1e-12) && close(s.axis_positions[1], 125.5, 1e-12),
        "{:?}",
        s.axis_positions
    );
    let before = s.tool_pose;
    steps(&mut m, 3, true, 93, &mut time);
    let s = m.state();
    assert_eq!(s.tool_pose, before, "extruder steps do not move the tool");
    let Some(PeripheralData::Extruder { filament_fed_mm, filament_left_mm, .. }) = s.peripheral("extruder")
    else {
        panic!()
    };
    assert!(close(*filament_fed_mm, 1.0, 1e-9) && close(*filament_left_mm, 330_000.0 - 1.0, 1e-6));
}

#[test]
fn declared_steps_per_unit_is_used_and_mismatch_warned() {
    let mut m = machine("mill_3axis_300");
    let declaration = ActuatorDeclaration {
        actuator: ActuatorId(0),
        axis_letter: 'x',
        name: "alpha".into(),
        step_pin: PinIndex(0),
        dir_pin: PinIndex(1),
        dir_inverted: false,
        steps_per_mm: 800.0,
    };
    let out = m.apply(&board0(), &event(1, 1, BenchEventKind::ActuatorDeclared(Box::new(declaration))));
    assert_eq!(
        warnings(out),
        [(warning::MACHINE_STEPS_PER_UNIT_MISMATCH.to_owned(), WarningSeverity::Caution)]
    );
    assert!(m.state().actuators[0].steps_per_unit_declared);
    let mut time = 1;
    steps(&mut m, 0, true, 800, &mut time);
    assert!(close(m.state().axis_positions[0], 151.0, 1e-12), "{:?}", m.state().axis_positions);
    assert!(m.declarations(&board0()).unwrap().actuator(ActuatorId(0)).is_some());
}

#[test]
fn generation_reset_keeps_the_physical_position_and_writes_inputs() {
    let mut m = machine("mill_3axis_300");
    let mut time = 0;
    steps(&mut m, 0, true, 400, &mut time);
    let out = m.apply(
        &board0(),
        &event(2, time + 10, BenchEventKind::PaceReport { limit: SimTime(0), held: false, ring: None }),
    );
    let overrides: Vec<MachineOutput> =
        out.iter().filter(|o| matches!(o, MachineOutput::InputOverride(..))).cloned().collect();
    assert_eq!(overrides.len(), 4, "x_min, y_min, z_max and probe get their initial level");
    let s = m.state();
    assert!(close(s.axis_positions[0], 151.0, 1e-12), "no teleport: {:?}", s.axis_positions);
    assert_eq!(s.actuators[0].steps, 0);
    assert!(close(s.actuators[0].base_position, 151.0, 1e-12));
    assert_eq!(s.board(&board0()).unwrap().generation, Some(2));
    assert!(s.homed.iter().all(|h| !h));
    let x_min = overrides.iter().find_map(|o| match o {
        MachineOutput::InputOverride(board, o) if o.pin == PinIndex(3 * 16) => Some((board.clone(), o.level)),
        _ => None,
    });
    assert_eq!(x_min, Some((board0(), false)), "x_min (PD0) starts released (active high)");
}

#[test]
fn matching_keyframe_is_accepted_silently() {
    let mut m = machine("mill_3axis_300");
    let mut time = 0;
    steps(&mut m, 0, true, 10, &mut time);
    steps(&mut m, 1, false, 4, &mut time);
    let out =
        m.apply(&board0(), &event(1, time + 1, full_state(&[(0, 10, 10, 0), (1, -4, 0, 4), (2, 0, 0, 0)])));
    assert!(warnings(out).is_empty());
    let check = m.state().last_snapshot_check.clone().unwrap();
    assert!(check.positions_match && check.totals_match);
    assert_eq!(check.outcome, SnapshotOutcome::Matched);
    assert!(check.max_axis_error.abs() < 1e-12);
}

#[test]
fn mismatching_keyframe_warns_and_adopts() {
    let mut m = machine("mill_3axis_300");
    let mut time = 0;
    steps(&mut m, 0, true, 10, &mut time);
    let out = m.apply(&board0(), &event(1, time + 1, full_state(&[(0, 12, 12, 0)])));
    assert_eq!(warnings(out), [(warning::MACHINE_KINEMATICS_MISMATCH.to_owned(), WarningSeverity::Caution)]);
    let s = m.state();
    assert_eq!(s.actuators[0].steps, 12);
    assert!(close(s.axis_positions[0], 150.0 + 12.0 / 400.0, 1e-12));
    let check = s.last_snapshot_check.clone().unwrap();
    assert!(!check.positions_match && !check.totals_match);
    assert_eq!(check.outcome, SnapshotOutcome::Adopted);
    assert!(close(check.max_axis_error, 2.0 / 400.0, 1e-12));
    // A second mismatch within the rate-limit interval is not warned again.
    steps(&mut m, 0, true, 1, &mut time);
    let out = m.apply(&board0(), &event(1, time + 1, full_state(&[(0, 20, 20, 0)])));
    assert!(warnings(out).is_empty());
}

#[test]
fn dropped_events_degrade_trust_then_keyframe_adopts_silently() {
    let mut m = machine("mill_3axis_300");
    let mut time = 0;
    steps(&mut m, 0, true, 10, &mut time);
    m.apply(&board0(), &event(1, time + 1, BenchEventKind::Dropped { count: 5 }));
    assert_eq!(m.state().board(&board0()).unwrap().trust, Trust::Degraded);
    let out = m.apply(&board0(), &event(1, time + 2, full_state(&[(0, 15, 15, 0)])));
    assert!(warnings(out).is_empty(), "known loss: no mismatch warning");
    let s = m.state();
    assert_eq!(s.actuators[0].steps, 15);
    assert_eq!(s.board(&board0()).unwrap().trust, Trust::Ok);
    assert_eq!(s.last_snapshot_check.as_ref().unwrap().outcome, SnapshotOutcome::Adopted);
}

#[test]
fn position_jump_without_steps_is_homing() {
    let mut m = machine("mill_3axis_300");
    let out = m.apply(&board0(), &event(1, 10, full_state(&[(0, 0, 0, 0), (1, 0, 0, 0), (2, 0, 0, 0)])));
    assert!(warnings(out).is_empty());
    let out = m.apply(&board0(), &event(1, 20, full_state(&[(0, -400, 0, 0), (1, 0, 0, 0), (2, 0, 0, 0)])));
    assert_eq!(warnings(out), [(warning::MACHINE_HOMING_DETECTED.to_owned(), WarningSeverity::Info)]);
    let s = m.state();
    assert!(close(s.axis_positions[0], 150.0, 1e-12), "homing does not move the machine");
    assert_eq!(s.actuators[0].firmware_step_offset, -400);
    assert_eq!(s.homed, [true, false, false]);
    assert!(close(s.firmware_offset[0], 151.0, 1e-12), "physical 150 = firmware -1 + 151");
    let check = s.last_snapshot_check.as_ref().unwrap();
    assert_eq!(check.outcome, SnapshotOutcome::PositionJump);
    // Later steps compare against the shifted firmware position.
    let mut time = 20;
    steps(&mut m, 0, true, 4, &mut time);
    let out =
        m.apply(&board0(), &event(1, time + 1, full_state(&[(0, -396, 4, 0), (1, 0, 0, 0), (2, 0, 0, 0)])));
    assert!(warnings(out).is_empty());
    assert!(m.state().last_snapshot_check.as_ref().unwrap().positions_match);
}

#[test]
fn spindle_follows_enable_pin_and_pwm_duty() {
    let mut m = machine("mill_3axis_300");
    // PI4 is inverted (`PI4!`): low enables the spindle.
    let pi4 = PinIndex(8 * 16 + 4);
    let out = m.apply(&board0(), &event(1, 1, BenchEventKind::PinLevel { pin: pi4, level: false }));
    assert!(out.iter().any(|o| matches!(o, MachineOutput::PeripheralChanged(_))));
    let out = m.apply(
        &board0(),
        &event(1, 2, BenchEventKind::Duty { channel: PwmChannel(1), duty: 0.5, frequency_hz: 1000 }),
    );
    assert!(out.iter().any(|o| matches!(o, MachineOutput::PeripheralChanged(_))));
    let Some(PeripheralData::Spindle { on, rpm_target, rpm_actual, clockwise, cutting_ready }) =
        m.state().peripheral("spindle")
    else {
        panic!()
    };
    assert!(*on && *clockwise && !*cutting_ready);
    // The actual speed lags (τ = 400 ms, step 3.9): 1 µs after the command it has barely started.
    assert!(close(*rpm_target, 12_000.0, 1e-9) && *rpm_actual < 1.0, "{rpm_actual}");
    m.apply(&board0(), &event(1, 3, BenchEventKind::PinLevel { pin: pi4, level: true }));
    let Some(PeripheralData::Spindle { on, rpm_target, .. }) = m.state().peripheral("spindle") else {
        panic!()
    };
    assert!(!*on && close(*rpm_target, 0.0, 0.0));
}

#[test]
fn heater_temperature_comes_from_the_firmware() {
    let mut m = machine("corexy_printer_250");
    let channel = ThermalChannelDeclaration {
        channel: ThermalChannelIndex(0),
        sensor: "ADC1_1".into(),
        heater_pin: "PE0".into(),
    };
    m.apply(&board0(), &event(1, 1, BenchEventKind::ThermalChannelDeclared(Box::new(channel))));
    let out = m.apply(
        &board0(),
        &event(
            1,
            2,
            BenchEventKind::Temperature { channel: ThermalChannelIndex(0), celsius: 205.5, heater_on: true },
        ),
    );
    assert!(out.iter().any(|o| matches!(o, MachineOutput::PeripheralChanged(_))));
    let Some(PeripheralData::Heater { celsius, level, .. }) = m.state().peripheral("hotend") else {
        panic!()
    };
    assert!((*celsius - 205.5).abs() < 1e-6 && (*level - 1.0).abs() < 1e-6);
    let Some(PeripheralData::Extruder { hot, .. }) = m.state().peripheral("extruder") else { panic!() };
    assert!(*hot);
}

#[test]
fn unknown_pins_and_unused_events_are_counted() {
    let mut m = machine("mill_3axis_300");
    let out = m.apply(&board0(), &event(1, 1, BenchEventKind::PinLevel { pin: PinIndex(5), level: true }));
    assert!(out.iter().all(|o| matches!(o, MachineOutput::InputOverride(..))), "{out:?}");
    m.apply(&board0(), &event(1, 2, BenchEventKind::NetSteps { deltas: vec![(ActuatorId(0), 5)] }));
    m.apply(&board0(), &event(1, 3, BenchEventKind::Step { actuator: ActuatorId(5), positive: true }));
    let runtime = m.state().board(&board0()).unwrap();
    assert_eq!((runtime.unbound_pin_events, runtime.ignored_events, runtime.unbound_steps), (1, 1, 1));
    assert_eq!(m.state().actuators[0].steps, 0, "NetSteps does not move the model");
}

#[test]
fn other_boards_are_ignored_and_reset_restores_power_on() {
    let mut m = machine("mill_3axis_300");
    let out = m.apply(
        &BoardId::from_index(3),
        &event(1, 1, BenchEventKind::Step { actuator: ActuatorId(0), positive: true }),
    );
    assert!(out.is_empty());
    let mut time = 0;
    steps(&mut m, 0, true, 40, &mut time);
    m.reset(bench_machine::ResetReason::Requested);
    let s = m.state();
    assert_all_close(&s.axis_positions, &[150.0, 150.0, -50.0], 0.0);
    assert_eq!(s.epoch.0, 1);
    assert_eq!(s.board(&board0()).unwrap().generation, None);
}

#[test]
fn hand_fitted_pen_reaches_motion_without_a_pin_event() {
    use bench_ingest::event::MovePiece;
    use bench_machine::SegmentKind;
    use bench_types::ToolId;

    let mut m = machine("plotter_corexy_400");
    for (i, tool) in [Some(ToolId::new("marker_felt_2")), None].into_iter().enumerate() {
        assert!(m.load_tool(tool.clone()));
        let piece = MovePiece { continuing_feed: 0, duration_us: 10000, shape: 1.0, deltas: [80, 80, 0, 0, 0, 0] };
        let mut moved = false;
        let mut check = |outputs: &[MachineOutput]| {
            for output in outputs {
                if let MachineOutput::Segment(segment) = output {
                    if segment.kind != SegmentKind::Dwell {
                        assert_eq!(segment.tool, tool);
                        moved = true;
                    }
                }
            }
        };
        check(m.apply(&board0(), &event(1, i as u64 * 20000, BenchEventKind::Move(piece))));
        check(m.flush_motion());
        assert!(moved);
    }
}
