//! Input, endstop and homing tests (plan 03 step 3.10): crossing interpolation, hysteresis, inverted pins,
//! initial overrides, board routing, override polarity, out-of-travel latch and the homing tracker.
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
mod support;

use bench_config::definition::{
    ActuatorUnit, InputDefinition, InputId, InputKind, PeripheralDefinition, PinRef, SpindleSpeedSource,
};
use bench_config::{BoardDefinition, MachineDefinition, PortMap, SdBacking};
use bench_ingest::event::{ActuatorTotals, BenchEvent, BenchEventKind, BoardFullState, HomingMotion};
use bench_machine::sensors::endstop::{crossing_time, endstop_triggered};
use bench_machine::sensors::homing::HomingPhase;
use bench_machine::sensors::inputs::{override_level_for, OverridePolarity};
use bench_machine::{Declarations, InputOverride, Machine, MachineOptions, MachineOutput};
use bench_types::warning;
use bench_types::{ActuatorId, BoardId, NullLogger, PinIndex, SimTime};
use std::sync::Arc;
use support::template;

const PD0: PinIndex = PinIndex(3 * 16);

fn board0() -> BoardId {
    BoardId::from_index(0)
}

fn board(index: u8, machine: &MachineDefinition) -> BoardDefinition {
    BoardDefinition {
        board_id: BoardId::from_index(index),
        machine_id: machine.machine_id.clone(),
        name: format!("Board {index}"),
        sd: SdBacking::Folder,
        ports: PortMap { bind: "127.0.0.1".into(), redirects: Vec::new() },
        mac: None,
        autostart: false,
    }
}

fn build(def: MachineDefinition) -> Machine {
    Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).expect("machine builds")
}

#[test]
fn probe_step_spacing_accounts_for_coupling_and_rotary_leverage() {
    let mut head = template("mill_5axis_head");
    for rotary in head.actuators.iter_mut().filter(|actuator| actuator.unit == ActuatorUnit::Degree) {
        rotary.steps_per_unit = Some(4.0);
        rotary.gear_ratio = 1.0;
    }
    let head = build(head);
    let probe = &head.definition().probes[0];
    let centre = head.probe_in_part(&probe.probe_id).unwrap().pose.translation;
    let expected = 80.0 * (0.25_f64.to_radians() * 0.5).sin();
    let step = head.probe_step_mm(probe, None, centre).unwrap();
    assert!((step - expected).abs() < 1e-9, "rotary step {step}, expected {expected}");

    let corexy = build(template("corexy_printer_250"));
    let mut probe = probe.clone();
    probe.attached_to = "hotend".into();
    let tip = corexy.state().tool_in_part.translation;
    let step = corexy.probe_step_mm(&probe, None, tip).unwrap();
    let expected = 0.5_f64.sqrt() / 80.0;
    assert!((step - expected).abs() < 1e-9, "CoreXY step {step}, expected {expected}");
}

/// The mill with its x_min endstop moved to `trigger` (so tests need few steps from X = 150).
fn mill_with_x_trigger(trigger: f64) -> MachineDefinition {
    let mut def = template("mill_3axis_300");
    let x_min = def.endstops.iter_mut().find(|e| e.endstop_id == "x_min").expect("x_min");
    x_min.trigger_position = trigger;
    def
}

/// Steps actuator 0 `count` times, every `period` µs; returns every output.
fn step_x(m: &mut Machine, positive: bool, count: u32, period: u64, time: &mut u64) -> Vec<MachineOutput> {
    let mut all = Vec::new();
    for _ in 0..count {
        *time += period;
        let kind = BenchEventKind::Step { actuator: ActuatorId(0), positive };
        let event = BenchEvent { ordinal: 0, board: 0, generation: 1, time: SimTime(*time), kind };
        all.extend_from_slice(m.apply(&board0(), &event));
    }
    all
}

fn full_state(x_position: i64) -> BenchEventKind {
    let totals =
        |actuator, position| ActuatorTotals { actuator: ActuatorId(actuator), position, up: 0, down: 0 };
    BenchEventKind::FullState(Box::new(BoardFullState {
        actuators: vec![totals(0, x_position), totals(1, 0), totals(2, 0)],
        pins: vec![0; 22],
        channels: Vec::new(),
        pwm: None,
    }))
}

fn overrides(out: &[MachineOutput]) -> Vec<(BoardId, InputOverride)> {
    out.iter()
        .filter_map(|o| match o {
            MachineOutput::InputOverride(board, o) => Some((board.clone(), *o)),
            _ => None,
        })
        .collect()
}

fn warning_codes(out: &[MachineOutput]) -> Vec<String> {
    out.iter()
        .filter_map(|o| match o {
            MachineOutput::Warning(w) | MachineOutput::WarningOccurrence(w, _) => Some(w.code.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn geometric_probe_contact_drives_the_bound_pin_with_the_supplied_time() {
    let mut machine = build(template("mill_3axis_300"));
    machine.on_generation(&board0(), 1, &Declarations::default());
    assert!(machine.probe_in_part("touch_probe").unwrap().pose.translation.is_finite());
    assert!(machine.probe_in_part("missing").is_none());
    let pin = PinIndex(16 + 10);
    let triggered = overrides(machine.set_probe_contact("touch_probe", true, SimTime(125)));
    assert_eq!(triggered, vec![(board0(), InputOverride { pin, level: true, at: SimTime(125) })]);
    assert!(machine.state().probes[0].triggered);
    assert!(overrides(machine.set_probe_contact("touch_probe", true, SimTime(126))).is_empty());
    let released = overrides(machine.set_probe_contact("touch_probe", false, SimTime(205)));
    assert_eq!(released, vec![(board0(), InputOverride { pin, level: false, at: SimTime(205) })]);
    assert!(!machine.state().probes[0].triggered);
}

#[test]
fn endstop_crossing_time_matches_the_analytic_crossing() {
    // Constant speed: one step of 1/400 mm every 25 µs from X = 150 at t = 0, so x(t) = 150 − t / 10 000.
    let trigger = 149.9037;
    let mut m = build(mill_with_x_trigger(trigger));
    let mut time = 0;
    let out = step_x(&mut m, false, 64, 25, &mut time);
    let pd0: Vec<InputOverride> =
        overrides(&out).into_iter().filter(|(_, o)| o.pin == PD0 && o.level).map(|(_, o)| o).collect();
    assert_eq!(pd0.len(), 1, "{out:?}");
    let analytic = (150.0 - trigger) * 10_000.0 + 50.0; // plus the endstop's default 50 µs latency
    assert!((pd0[0].at.0 as f64 - analytic).abs() <= 1.0, "{:?} vs {analytic}", pd0[0].at);
    assert!(pd0[0].at.0 as f64 >= analytic - 1e-9, "rounded up");
    assert!(m.state().endstops[0].triggered);
    assert!(m.state().inputs[0].active && m.state().inputs[0].level);
    // The exact helper: crossing 0.5 of the way from t = 100 to t = 103 rounds up to 102.
    assert_eq!(crossing_time(SimTime(100), 0.0, SimTime(103), 1.0, 0.5), SimTime(102));
    assert_eq!(crossing_time(SimTime(100), 0.0, SimTime(104), 1.0, 0.5), SimTime(102));
}

#[test]
fn endstop_release_needs_the_hysteresis() {
    let def = mill_with_x_trigger(149.9);
    let x_min = def.endstops[0].clone();
    assert!(endstop_triggered(&x_min, 149.9, false));
    assert!(!endstop_triggered(&x_min, 149.92, false));
    assert!(endstop_triggered(&x_min, 149.92, true), "inside the 0.05 hysteresis band");
    assert!(!endstop_triggered(&x_min, 149.951, true));
    let mut m = build(def);
    let mut time = 0;
    let out = step_x(&mut m, false, 64, 25, &mut time); // to 149.84
    let pd0: Vec<bool> = overrides(&out).iter().filter(|(_, o)| o.pin == PD0).map(|(_, o)| o.level).collect();
    assert_eq!(pd0, [false, true], "the generation's initial (released) level, then the crossing");
    let out = step_x(&mut m, true, 32, 25, &mut time); // back to 149.92: still triggered
    assert!(overrides(&out).iter().all(|(_, o)| o.pin != PD0), "{out:?}");
    assert!(m.state().endstops[0].triggered);
    let out = step_x(&mut m, true, 32, 25, &mut time); // to 150.0: released past 149.95
    let released: Vec<InputOverride> =
        overrides(&out).into_iter().filter(|(_, o)| o.pin == PD0).map(|(_, o)| o).collect();
    assert_eq!(released.len(), 1);
    assert!(!released[0].level);
    // 149.95 is reached 12 steps into the last 32 (t = 2 400 + 12 · 25 = 2 700), plus 50 µs latency.
    assert!((released[0].at.0 as f64 - 2_750.0).abs() <= 1.0, "{:?}", released[0].at);
}

#[test]
fn inverted_endstop_pin_follows_the_polarity_answer() {
    let mut def = mill_with_x_trigger(149.9);
    let input = def.inputs.iter_mut().find(|i| i.input_id.as_str() == "x_min").unwrap();
    input.pin.pin = "PD0!".into();
    input.active_level = false; // a normally-closed switch: low when pressed
    for (polarity, pressed_level) in
        [(OverridePolarity::Electrical, false), (OverridePolarity::Logical, true)]
    {
        let options = MachineOptions { polarity, ..MachineOptions::default() };
        let mut m = Machine::with_options(Arc::new(def.clone()), &[], Arc::new(NullLogger), options).unwrap();
        let mut time = 0;
        let out = step_x(&mut m, false, 64, 25, &mut time);
        let pd0: Vec<bool> =
            overrides(&out).into_iter().filter(|(_, o)| o.pin == PD0).map(|(_, o)| o.level).collect();
        // The generation start writes the released level, the crossing the pressed one.
        assert_eq!(pd0, [!pressed_level, pressed_level], "{polarity:?}");
    }
}

/// One fixture per answer of plan 03 step 3.4 item 4 (and per pin modifier, activity and active level).
#[test]
fn override_polarity_fixtures() {
    let input = |pin: &str, active_level: bool, kind: InputKind| InputDefinition {
        input_id: InputId::new("i"),
        pin: PinRef { board: None, pin: pin.into() },
        active_level,
        latency_us: None,
        kind,
    };
    let endstop = || InputKind::Endstop { endstop_id: "e".into() };
    let cases = [
        // (polarity, pin, active_level, active) -> level
        (OverridePolarity::Electrical, "PD0", true, true, true),
        (OverridePolarity::Electrical, "PD0", true, false, false),
        (OverridePolarity::Electrical, "PD0", false, true, false),
        (OverridePolarity::Electrical, "PD0", false, false, true),
        (OverridePolarity::Electrical, "PD0!", true, true, true),
        (OverridePolarity::Electrical, "PD0!", false, true, false),
        (OverridePolarity::Logical, "PD0", true, true, true),
        (OverridePolarity::Logical, "PD0", false, true, false),
        (OverridePolarity::Logical, "PD0!", true, true, false),
        (OverridePolarity::Logical, "PD0!", true, false, true),
        (OverridePolarity::Logical, "PD0!", false, true, true),
        (OverridePolarity::Logical, "PD0!", false, false, false),
    ];
    for (polarity, pin, active_level, active, expected) in cases {
        let level = override_level_for(polarity, &input(pin, active_level, endstop()), active);
        assert_eq!(level, expected, "{polarity:?} {pin} active_level={active_level} active={active}");
    }
    // Static inputs carry their level (XORed with `!` under Logical).
    let fixed = |level| InputKind::Static { level };
    assert!(override_level_for(OverridePolarity::Electrical, &input("PD0!", true, fixed(true)), false));
    assert!(!override_level_for(OverridePolarity::Logical, &input("PD0!", true, fixed(true)), false));
    assert_eq!(OverridePolarity::default(), OverridePolarity::Electrical);
    assert!(!bench_machine::override_level(&input("PD0!", false, endstop()), true));
}

#[test]
fn initial_overrides_are_written_at_generation_start() {
    // X powers on at its min endstop: the first override already says "pressed".
    let mut def = template("mill_3axis_300");
    def.power_on.actuator_positions[0].1 = 0.0;
    let mut m = build(def);
    let out = m.on_generation(&board0(), 1, &Declarations::default()).to_vec();
    let written = overrides(&out);
    let pins: Vec<PinIndex> = written.iter().map(|(_, o)| o.pin).collect();
    assert_eq!(written.len(), 4, "x_min, y_min, z_max and probe: {written:?}");
    let mut sorted = pins.clone();
    sorted.sort_unstable_by_key(|p| p.0);
    sorted.dedup();
    assert_eq!(sorted.len(), 4, "one override per pin");
    assert!(written.iter().all(|(b, o)| b == &board0() && o.at == SimTime::ZERO));
    let x = written.iter().find(|(_, o)| o.pin == PD0).unwrap();
    assert!(x.1.level, "x_min starts pressed");
    assert!(written.iter().filter(|(_, o)| o.pin != PD0).all(|(_, o)| !o.level));
    // Nothing but overrides precedes the first grant.
    assert!(out.iter().all(|o| matches!(o, MachineOutput::InputOverride(..))), "{out:?}");
}

#[test]
fn overrides_go_to_the_owning_board_only() {
    let mut def = mill_with_x_trigger(149.9);
    // With two boards every pin reference names its board: everything on board 0 except y_min.
    for actuator in &mut def.actuators {
        actuator.board = Some(board0());
    }
    for p in &mut def.peripherals {
        if let PeripheralDefinition::Spindle(s) = p {
            if let Some(pin) = &mut s.enable_pin {
                pin.board = Some(board0());
            }
            if let SpindleSpeedSource::Pwm { pin, .. } = &mut s.speed_source {
                pin.board = Some(board0());
            }
        }
    }
    for input in &mut def.inputs {
        let owner = u8::from(input.input_id.as_str() == "y_min");
        input.pin.board = Some(BoardId::from_index(owner));
    }
    let boards = [board(0, &def), board(1, &def)];
    let mut m = Machine::new(Arc::new(def), &boards, Arc::new(NullLogger)).unwrap();
    let on_board1 = overrides(m.on_generation(&BoardId::from_index(1), 1, &Declarations::default()));
    assert_eq!(on_board1.len(), 1);
    assert_eq!(on_board1[0].0, BoardId::from_index(1));
    let on_board0 = overrides(m.on_generation(&board0(), 1, &Declarations::default()));
    assert_eq!(on_board0.len(), 3);
    assert!(on_board0.iter().all(|(b, _)| b == &board0()));
    let mut time = 0;
    let out = step_x(&mut m, false, 64, 25, &mut time);
    let crossing = overrides(&out);
    assert_eq!(crossing.len(), 1);
    assert_eq!((&crossing[0].0, crossing[0].1.pin), (&board0(), PD0), "x_min is wired to board 0");
}

#[test]
fn out_of_travel_is_warned_once_per_excursion() {
    let mut def = template("mill_3axis_300");
    def.axes[0].max = 150.05;
    let mut m = build(def);
    // Home X: a quiet position jump of the firmware (as in the step 3.7 homing test).
    for (time, position) in [(10, 0), (20, -400)] {
        let event = BenchEvent {
            ordinal: 0,
            board: 0,
            generation: 1,
            time: SimTime(time),
            kind: full_state(position),
        };
        m.apply(&board0(), &event);
    }
    assert!(m.state().homed[0]);
    let mut time = 20;
    let count = |out: &[MachineOutput]| {
        warning_codes(out).iter().filter(|c| c.as_str() == warning::MACHINE_OUT_OF_TRAVEL).count()
    };
    let out = step_x(&mut m, true, 64, 25, &mut time); // to 150.16
    assert_eq!(count(&out), 1);
    let out = step_x(&mut m, true, 64, 25, &mut time); // further out: latched
    assert_eq!(count(&out), 0);
    let out = step_x(&mut m, false, 128, 25, &mut time); // back inside: re-armed
    assert_eq!(count(&out), 0);
    m.refresh_pose();
    assert!((m.state().axis_positions[0] - 149.73).abs() < 1e-8);
    let out = step_x(&mut m, true, 160, 25, &mut time); // out again
    assert_eq!(count(&out), 1);
}

#[test]
fn announced_debounce_extends_only_the_triggered_switch_travel_allowance() {
    let mut def = mill_with_x_trigger(149.9);
    def.axes[0].min = 149.9;
    let mut m = build(def);
    let mut time = 0;
    step_x(&mut m, false, 64, 250, &mut time);
    step_x(&mut m, true, 160, 250, &mut time);
    let arm = BenchEvent {
        ordinal: 1,
        board: 0,
        generation: 1,
        time: SimTime(time),
        kind: BenchEventKind::HomingCycle {
            token: 1,
            motion: Some(HomingMotion { axes: 1, feed_milli_units_s: 10_000, backing_off: false }),
        },
    };
    m.apply(&board0(), &arm);
    m.apply(
        &board0(),
        &BenchEvent { ordinal: 2, kind: BenchEventKind::HomingDebounce { token: 1, polls: 2 }, ..arm },
    );
    let normal = step_x(&mut m, false, 236, 250, &mut time);
    assert!(m.state().homed[0]);
    assert!(!warning_codes(&normal).contains(&warning::MACHINE_OUT_OF_TRAVEL.to_owned()));
    let beyond = step_x(&mut m, false, 80, 250, &mut time);
    assert!(warning_codes(&beyond).contains(&warning::MACHINE_OUT_OF_TRAVEL.to_owned()));
}

#[test]
fn homing_tracker_follows_a_homing_cycle() {
    let mut m = build(mill_with_x_trigger(149.9));
    assert_eq!(m.homing_phase(0), HomingPhase::Idle);
    let mut time = 0;
    step_x(&mut m, false, 32, 25, &mut time);
    assert_eq!(m.homing_phase(0), HomingPhase::Approaching);
    step_x(&mut m, false, 32, 25, &mut time); // past 149.9
    assert_eq!(m.homing_phase(0), HomingPhase::Triggered);
    step_x(&mut m, true, 32, 25, &mut time); // back-off
    assert_eq!(m.homing_phase(0), HomingPhase::BackOff);
    // The firmware sets X = 0 at the trigger and reports its position after the back-off steps: a jump with
    // steps since the last check, absorbed as homing (not a mismatch).
    let totals = vec![
        ActuatorTotals { actuator: ActuatorId(0), position: 32, up: 32, down: 64 },
        ActuatorTotals { actuator: ActuatorId(1), position: 0, up: 0, down: 0 },
        ActuatorTotals { actuator: ActuatorId(2), position: 0, up: 0, down: 0 },
    ];
    let full = BoardFullState { actuators: totals, pins: vec![0; 22], channels: Vec::new(), pwm: None };
    let event = BenchEvent {
        ordinal: 0,
        board: 0,
        generation: 1,
        time: SimTime(time + 1),
        kind: BenchEventKind::FullState(Box::new(full)),
    };
    let before = m.state().axis_positions.clone();
    let out = m.apply(&board0(), &event).to_vec();
    assert_eq!(warning_codes(&out), [warning::MACHINE_HOMING_DETECTED.to_owned()]);
    assert_eq!(m.state().axis_positions, before, "homing does not move the machine");
    assert!(m.state().homed[0]);
    assert_eq!(m.homing_phase(0), HomingPhase::Done);
}

#[test]
fn firmware_backoff_can_home_an_initially_pressed_switch() {
    let mut m = build(mill_with_x_trigger(150.0));
    let mut time = 0;
    assert!(m.state().endstops[0].triggered);
    let event = BenchEvent {
        ordinal: 1,
        board: 0,
        generation: 1,
        time: SimTime(time),
        kind: BenchEventKind::HomingCycle {
            token: 1,
            motion: Some(HomingMotion { axes: 1, feed_milli_units_s: 10_000, backing_off: true }),
        },
    };
    m.apply(&board0(), &event);
    assert_eq!(m.homing_phase(0), HomingPhase::BackOff);
    assert_eq!(m.homing_phase(1), HomingPhase::Idle);
    step_x(&mut m, true, 160, 25, &mut time);
    assert!(!m.state().endstops[0].triggered);
    step_x(&mut m, false, 161, 25, &mut time);
    assert!(m.state().homed[0]);
    assert!(!m.state().homed[1]);
}

#[test]
fn homing_completes_when_the_endstop_triggers_again_after_the_back_off() {
    // The real firmware's full-state positions are pulse counts (spec 02 2.7.2), so no position jump ever shows:
    // the second trigger (slow approach after the back-off) is what completes homing.
    let mut m = build(mill_with_x_trigger(149.9));
    let mut time = 0;
    step_x(&mut m, false, 32, 25, &mut time);
    step_x(&mut m, false, 32, 25, &mut time); // past 149.9
    assert_eq!(m.homing_phase(0), HomingPhase::Triggered);
    assert!(!m.state().homed[0]);
    step_x(&mut m, true, 160, 25, &mut time); // back-off, well past the hysteresis
    assert_eq!(m.homing_phase(0), HomingPhase::BackOff);
    let out = step_x(&mut m, false, 160, 25, &mut time); // slow approach to the trigger again
    assert!(
        warning_codes(&out).contains(&warning::MACHINE_HOMING_DETECTED.to_owned()),
        "{:?}",
        warning_codes(&out)
    );
    assert!(m.state().homed[0]);
    assert_eq!(m.homing_phase(0), HomingPhase::Done);
    // The firmware sets its position to the home value where the slow approach stops, a few steps past the
    // trigger, and later moves count from there.
    let home = m.definition().axes[0].home_position;
    step_x(&mut m, false, 8, 25, &mut time);
    let at_trigger = m.state().firmware_position(0);
    assert!((at_trigger - home).abs() < 1e-9, "{at_trigger} vs home {home}");
    let before = m.state().axis_positions[0];
    step_x(&mut m, true, 160, 25, &mut time);
    let moved = m.state().axis_positions[0] - before;
    assert!((m.state().firmware_position(0) - at_trigger - moved).abs() < 1e-9);
    // A recording's baseline carries the shift.
    m.refresh_pose(); // The pose is recomputed in batches of steps; bring it up to the last one.
    let mut replayed = build(mill_with_x_trigger(149.9));
    replayed.restore_baseline(&board0(), &m.baseline());
    assert!((replayed.state().firmware_position(0) - m.state().firmware_position(0)).abs() < 1e-9);
}

#[test]
fn resting_on_a_triggered_endstop_within_its_hysteresis_is_not_out_of_travel() {
    // The axis limit coincides with the endstop trigger, as in the bundled mill (M2 leftover: `$H` left three
    // `machine.out_of_travel` warnings because the slow approach stops a few steps beyond the trigger).
    let mut def = mill_with_x_trigger(149.9);
    def.axes[0].min = 149.9;
    let mut m = build(def);
    let mut time = 0;
    let travel = |out: &[MachineOutput]| {
        warning_codes(out).iter().filter(|c| c.as_str() == warning::MACHINE_OUT_OF_TRAVEL).count()
    };
    step_x(&mut m, false, 64, 25, &mut time); // fast approach past the trigger (unhomed: never out of travel)
    assert_eq!(m.homing_phase(0), HomingPhase::Triggered, "x = {}", m.state().axis_positions[0]);
    step_x(&mut m, true, 160, 25, &mut time); // back-off above the trigger and its hysteresis
    assert_eq!(m.homing_phase(0), HomingPhase::BackOff, "x = {}", m.state().axis_positions[0]);
    // Slow approach (one step per 600 us, so every step refreshes the pose: the kinematics grid is 0.5 ms):
    // step until the endstop triggers again (homing completes), then 8 more steps (0.02 mm), as the firmware's
    // deceleration does.
    let mut out = Vec::new();
    for _ in 0..400 {
        if m.state().homed[0] {
            break;
        }
        out.extend(step_x(&mut m, false, 1, 600, &mut time));
    }
    assert!(m.state().homed[0], "phase {:?}, x = {}", m.homing_phase(0), m.state().axis_positions[0]);
    out.extend(step_x(&mut m, false, 8, 600, &mut time));
    assert_eq!(travel(&out), 0, "x = {}, {:?}", m.state().axis_positions[0], warning_codes(&out));
    // 0.075 mm further is still within what a late endstop poll produces (0.05 mm hysteresis + 0.1 mm).
    let out = step_x(&mut m, false, 30, 600, &mut time);
    assert_eq!(travel(&out), 0, "x = {}, {:?}", m.state().axis_positions[0], warning_codes(&out));
    let out = step_x(&mut m, false, 30, 600, &mut time); // 0.075 mm more: beyond the allowance
    assert_eq!(travel(&out), 1, "{:?}", warning_codes(&out));
}

#[test]
fn a_restored_baseline_continues_a_generation_without_a_mismatch_warning() {
    let mut first = build(mill_with_x_trigger(0.0));
    first.on_generation(&board0(), 1, &Declarations::default());
    let mut time = 0;
    step_x(&mut first, true, 40, 1000, &mut time);
    let baseline = first.baseline();
    let json = serde_json::to_string(&baseline).expect("serializes");

    let mut second = build(mill_with_x_trigger(0.0));
    second.on_generation(&board0(), 1, &Declarations::default());
    second.restore_baseline(&board0(), &serde_json::from_str(&json).expect("parses"));
    assert_eq!(second.state().axis_positions, first.state().axis_positions);

    // Three steps were lost between the baseline and the first record.
    let event =
        BenchEvent { ordinal: 0, board: 0, generation: 1, time: SimTime(time + 1000), kind: full_state(43) };
    let out = second.apply(&board0(), &event);
    assert!(!out
        .iter()
        .any(|o| matches!(o, MachineOutput::Warning(w) if w.code == warning::MACHINE_KINEMATICS_MISMATCH)));
    assert_eq!(second.state().actuators[0].steps, 43);
}

#[test]
fn a_switch_resting_triggered_at_a_restored_baseline_is_written_active_and_later_releases() {
    let mut first = build(mill_with_x_trigger(149.9));
    first.on_generation(&board0(), 1, &Declarations::default());
    let mut time = 0;
    step_x(&mut first, false, 48, 1000, &mut time); // 0.12 mm down: resting beyond the trigger
    first.refresh_pose();
    let x_min = first.definition().inputs.iter().position(|i| i.input_id.as_str() == "x_min").expect("x_min");
    let pin = first.state().inputs[x_min].pin.expect("bound");
    let active = first.state().inputs[x_min].level;

    let mut second = build(mill_with_x_trigger(149.9));
    let start =
        second.on_generation_restored(&board0(), 1, &Declarations::default(), &first.baseline()).to_vec();
    let written: Vec<_> =
        overrides(&start).into_iter().filter(|(_, o)| o.pin == pin).map(|(_, o)| o.level).collect();
    assert_eq!(written, [active]);

    let out = step_x(&mut second, true, 160, 1000, &mut time);
    second.refresh_pose();
    assert!(overrides(&out).iter().any(|(_, o)| o.pin == pin && o.level != active), "no release written");
}

#[test]
fn an_input_pin_the_firmware_does_not_read_is_warned_once_when_the_board_moves() {
    use bench_ingest::event::{PinDeclaration, PinDirection};
    let mut m = build(template("mill_3axis_300"));
    // Only x_min is declared as read.
    let declare = BenchEventKind::PinDeclared(Box::new(PinDeclaration {
        pin: PD0,
        name: "PD0".into(),
        direction: PinDirection::In,
    }));
    let event =
        |kind, micros| BenchEvent { ordinal: 0, board: 0, generation: 1, time: SimTime(micros), kind };
    let quiet = m.apply(&board0(), &event(declare, 0)).to_vec();
    assert!(warning_codes(&quiet).is_empty(), "{quiet:?}");
    let step = BenchEventKind::Step { actuator: ActuatorId(0), positive: true };
    let moved = warning_codes(m.apply(&board0(), &event(step.clone(), 1000)));
    assert_eq!(moved.iter().filter(|code| *code == "INPUT_PIN_NOT_READ").count(), 3, "{moved:?}");
    let again = warning_codes(m.apply(&board0(), &event(step, 2000)));
    assert!(!again.iter().any(|code| code == "INPUT_PIN_NOT_READ"), "{again:?}");
}

#[test]
fn a_probe_level_the_bench_did_not_write_is_reported() {
    use bench_ingest::event::InputObservation;
    let mut m = build(template("mill_3axis_300"));
    let event =
        |kind, micros| BenchEvent { ordinal: 0, board: 0, generation: 1, time: SimTime(micros), kind };
    m.apply(&board0(), &event(BenchEventKind::Step { actuator: ActuatorId(0), positive: true }, 1000));
    let probe = m.definition().probes[0].input.clone();
    let input = m.state().inputs.iter().find(|input| input.input_id == probe).unwrap().clone();
    let (pin, level, written) = (input.pin.unwrap(), u8::from(input.level), input.written_at.unwrap());
    let read = |level, requested_at| {
        BenchEventKind::InputObservation(InputObservation {
            pin,
            level,
            first_read: true,
            command_id: 1,
            requested_at,
            observed_at: SimTime(2000),
        })
    };
    let matching = warning_codes(m.apply(&board0(), &event(read(level, written), 2000)));
    assert!(!matching.iter().any(|code| code == "PROBE_FALSE_TRIGGER"), "{matching:?}");
    let stale = warning_codes(m.apply(&board0(), &event(read(1 - level, SimTime(written.0 + 1)), 2001)));
    assert!(!stale.iter().any(|code| code == "PROBE_FALSE_TRIGGER"), "{stale:?}");
    let wrong = warning_codes(m.apply(&board0(), &event(read(1 - level, written), 2002)));
    assert!(wrong.iter().any(|code| code == "PROBE_FALSE_TRIGGER"), "{wrong:?}");
}
