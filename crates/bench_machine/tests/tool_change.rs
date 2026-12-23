//! Tool changes (spec 05 5.8): immediate ones from `M6 T<n>` records and the drawbar release and pick cycle.
mod support;

use bench_config::definition::{
    InputDefinition, InputId, InputKind, PeripheralDefinition, PinRef, ToolChangeSequence,
    ToolChangerDefinition, ToolChangerKind, ToolSlot,
};
use bench_ingest::event::{BenchEvent, BenchEventKind, PinDeclaration, PinDirection, PwmChannel};
use bench_machine::state::InputAuthority;
use bench_machine::state::PeripheralData;
use bench_machine::{Machine, MachineOutput};
use bench_types::{ActuatorId, BoardId, NullLogger, PinIndex, SimTime, ToolId};
use std::sync::Arc;
use support::template;

fn machine() -> Machine {
    build(ToolChangeSequence::default(), [0.0; 3])
}

/// A mill with a two-slot rack: slot 1 at the power-on tool position, slot 2 at `second`.
fn build(sequence: ToolChangeSequence, second: [f64; 3]) -> Machine {
    let mut def = template("mill_3axis_300");
    let spindle = def
        .peripherals
        .iter()
        .find(|p| matches!(p, PeripheralDefinition::Spindle(_)))
        .expect("spindle")
        .peripheral_id()
        .to_owned();
    def.tools.iter_mut().for_each(|t| t.default_tool = None);
    let home = Machine::new(Arc::new(def.clone()), &[], Arc::new(NullLogger)).expect("machine");
    let first = home.state().tool_pose.translation.to_array();
    let slot = |id: &str, tool: Option<&str>, position_mm: [f64; 3]| ToolSlot {
        assembly_id: None,
        workshop_item_id: None,
        slot_id: id.to_owned(),
        position_mm,
        tool_id: tool.map(ToolId::new),
        occupied: tool.is_some(),
    };
    def.peripherals.push(PeripheralDefinition::ToolChanger(ToolChangerDefinition {
        peripheral_id: "atc".to_owned(),
        name: String::new(),
        attached_to: None,
        kind: ToolChangerKind::RackLinear,
        slots: vec![slot("1", Some("endmill_3mm_2f"), first), slot("2", None, second)],
        drawbar_pin: Some(PinRef::new("PE9")),
        drawbar_motor: None,
        tool_present_input: None,
        spindle,
        sequence_hint: sequence,
        selection: None,
        fork: None,
        slot_tolerance_mm: None,
        release_move_tolerance_mm: None,
        tool_present_timeout_s: None,
    }));
    def.inputs.push(InputDefinition {
        input_id: InputId::new("tool_present"),
        pin: PinRef::new("PE10"),
        active_level: true,
        latency_us: None,
        kind: InputKind::ToolPresent { changer_id: "atc".to_owned() },
    });
    Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).expect("machine")
}

fn select(machine: &mut Machine, tool: i16) -> Vec<String> {
    let kind = BenchEventKind::ToolSelected { tool };
    machine
        .apply(
            &BoardId::from_index(0),
            &BenchEvent { ordinal: 0, board: 0, generation: 1, time: SimTime(1_000), kind },
        )
        .iter()
        .filter_map(|o| match o {
            MachineOutput::Warning(w) if w.code.starts_with("ATC_") => Some(w.code.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_selected_slot_becomes_the_active_tool() {
    let mut machine = machine();
    assert!(select(&mut machine, 1).is_empty());
    assert_eq!(machine.state().active_tool, Some(ToolId::new("endmill_3mm_2f")));
    assert_eq!(select(&mut machine, 2), ["ATC_TOOL_NOT_FOUND"]);
    assert_eq!(machine.state().active_tool, Some(ToolId::new("endmill_3mm_2f")));
    assert!(select(&mut machine, 0).is_empty());
    assert_eq!(machine.state().active_tool, None);
}

fn apply(machine: &mut Machine, time: u64, kind: BenchEventKind) -> Vec<String> {
    machine
        .apply(
            &BoardId::from_index(0),
            &BenchEvent { ordinal: 0, board: 0, generation: 1, time: SimTime(time), kind },
        )
        .iter()
        .filter_map(|o| match o {
            MachineOutput::Warning(w) if w.code.starts_with("ATC_") => Some(w.code.clone()),
            _ => None,
        })
        .collect()
}

fn drawbar(machine: &mut Machine, time: u64, open: bool) -> Vec<String> {
    apply(machine, time, BenchEventKind::PinLevel { pin: PinIndex(4 * 16 + 9), level: open })
}

/// Steps the first actuator, then lets a pin event refresh the pose.
fn travel(machine: &mut Machine, time: &mut u64, steps: u32, positive: bool) -> Vec<String> {
    let mut warnings = Vec::new();
    for _ in 0..steps {
        *time += 100;
        warnings.extend(apply(machine, *time, BenchEventKind::Step { actuator: ActuatorId(0), positive }));
    }
    *time += 100;
    warnings.extend(apply(machine, *time, BenchEventKind::PinLevel { pin: PinIndex(5), level: true }));
    warnings
}

const STEPS: u32 = 4_000;

fn rack() -> Machine {
    let mut probe = build(ToolChangeSequence::DrawbarCycle, [0.0; 3]);
    travel(&mut probe, &mut 0, STEPS, true);
    let second = probe.state().tool_pose.translation.to_array();
    build(ToolChangeSequence::DrawbarCycle, second)
}

#[test]
fn a_drawbar_cycle_picks_moves_and_stores_a_tool() {
    let mut machine = rack();
    let endmill = Some(ToolId::new("endmill_3mm_2f"));
    let mut time = 1_000;
    assert!(select(&mut machine, 1).is_empty());
    assert_eq!(machine.state().active_tool, None, "the record alone moves nothing");
    assert!(drawbar(&mut machine, time + 1, true).is_empty());
    assert!(drawbar(&mut machine, time + 2, false).is_empty());
    assert_eq!(machine.state().active_tool, endmill);
    assert!(machine.state().inputs.iter().any(|i| i.input_id.as_str() == "tool_present" && i.active));
    assert!(travel(&mut machine, &mut time, STEPS, true).is_empty());
    // Slot 2 is free but is not this tool's slot: the tool stays in the open spindle.
    assert_eq!(drawbar(&mut machine, time + 1, true), ["ATC_WRONG_SLOT"]);
    assert_eq!(machine.state().active_tool, endmill);
    assert!(drawbar(&mut machine, time + 2, false).is_empty());
    time += 10;
    assert!(travel(&mut machine, &mut time, STEPS, false).is_empty());
    assert!(drawbar(&mut machine, time + 1, true).is_empty());
    assert_eq!(machine.state().active_tool, None);
    assert!(!machine.state().inputs.iter().any(|i| i.input_id.as_str() == "tool_present" && i.active));
}

#[test]
fn the_changer_state_keeps_the_loaded_tool_while_time_passes() {
    let mut machine = rack();
    let mut time = 1_000;
    drawbar(&mut machine, time + 1, true);
    drawbar(&mut machine, time + 2, false);
    time += 10;
    travel(&mut machine, &mut time, STEPS, true);
    let wanted = machine.state().active_tool.clone();
    let shown = machine.state().peripherals.iter().find_map(|p| match &p.data {
        PeripheralData::ToolChanger { loaded_tool, .. } => Some(loaded_tool.clone()),
        _ => None,
    });
    assert_eq!(shown, Some(wanted));
}

#[test]
fn unsafe_drawbar_steps_warn() {
    let mut machine = rack();
    let mut time = 1_000;
    drawbar(&mut machine, time, true);
    travel(&mut machine, &mut time, STEPS, true);
    assert_eq!(drawbar(&mut machine, time + 1, false), ["ATC_TOOL_NOT_FOUND"]);
    travel(&mut machine, &mut time, STEPS / 2, true);
    drawbar(&mut machine, time + 1, true);
    assert_eq!(drawbar(&mut machine, time + 2, false), ["ATC_CLAMP_WITHOUT_TOOL"]);
    time += 10;
    travel(&mut machine, &mut time, STEPS + STEPS / 2, false);
    drawbar(&mut machine, time + 1, true);
    drawbar(&mut machine, time + 2, false);
    time += 10;
    travel(&mut machine, &mut time, STEPS / 2, true);
    assert_eq!(drawbar(&mut machine, time + 1, true), ["ATC_WRONG_SLOT"]);
    time += 10;
    assert_eq!(travel(&mut machine, &mut time, STEPS / 2, true), ["ATC_MOVE_WHILE_RELEASED"]);
    assert_eq!(machine.state().active_tool, None);
    let lost: usize = machine
        .state()
        .peripherals
        .iter()
        .map(|p| match &p.data {
            PeripheralData::ToolChanger { dropped, .. } => dropped.len(),
            _ => 0,
        })
        .sum();
    assert_eq!(lost, 1, "the lost tool stays listed after later updates");
}

fn rebuilt(machine: &Machine, change: impl FnOnce(&mut ToolChangerDefinition)) -> Machine {
    let mut def = machine.definition().clone();
    let changer = def.peripherals.iter_mut().find_map(|p| match p {
        PeripheralDefinition::ToolChanger(changer) => Some(changer),
        _ => None,
    });
    change(changer.expect("changer"));
    Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).expect("machine")
}

#[test]
fn carousel_coordinates_alone_cannot_present_a_holder_to_the_drawbar() {
    let mut mill = rebuilt(&rack(), |changer| changer.kind = ToolChangerKind::Carousel);
    assert!(select(&mut mill, 1).is_empty());
    assert!(drawbar(&mut mill, 2_000, true).is_empty());
    assert_eq!(drawbar(&mut mill, 3_000, false), ["ATC_INDEX_UNAVAILABLE"]);
    assert!(mill.state().active_tool.is_none());
    assert!(mill.state().loaded_slot.is_none());
    assert!(select(&mut mill, 1).is_empty(), "the original pocket still owns the holder");

    let mut logical = rebuilt(&machine(), |changer| changer.kind = ToolChangerKind::Carousel);
    assert!(select(&mut logical, 1).is_empty());
    assert_eq!(logical.state().active_tool, Some(ToolId::new("endmill_3mm_2f")));
}

#[test]
fn a_manual_changer_waits_for_the_clamp() {
    let mut machine = rebuilt(&machine(), |changer| changer.kind = ToolChangerKind::ManualPause);
    assert_eq!(select(&mut machine, 1), ["ATC_MANUAL_CHANGE_WAIT"]);
    assert_eq!(machine.state().active_tool, None);
    assert!(drawbar(&mut machine, 2_000, true).is_empty());
    assert!(drawbar(&mut machine, 2_100, false).is_empty());
    assert_eq!(machine.state().active_tool, Some(ToolId::new("endmill_3mm_2f")), "the clamp ends the wait");
}

#[test]
fn a_selection_with_the_spindle_running_is_reported() {
    let mut machine = machine();
    // PI4 is inverted, so low enables the spindle.
    apply(&mut machine, 1, BenchEventKind::PinLevel { pin: PinIndex(8 * 16 + 4), level: false });
    apply(&mut machine, 2, BenchEventKind::Duty { channel: PwmChannel(1), duty: 0.5, frequency_hz: 1_000 });
    assert_eq!(select(&mut machine, 1), ["ATC_SPINDLE_RUNNING"]);
}

#[test]
fn releasing_into_an_occupied_slot_is_reported() {
    let mut machine = rebuilt(&rack(), |changer| {
        changer.slots[1].tool_id = Some(ToolId::new("endmill_6mm_2f"));
        changer.slots[1].occupied = true;
    });
    let mut time = 1_000;
    select(&mut machine, 1);
    drawbar(&mut machine, time + 1, true);
    drawbar(&mut machine, time + 2, false);
    travel(&mut machine, &mut time, STEPS, true);
    assert_eq!(drawbar(&mut machine, time + 1, true), ["ATC_SLOT_OCCUPIED"]);
}

#[test]
fn a_tool_present_input_held_low_after_the_clamp_is_reported() {
    let mut machine = build(ToolChangeSequence::DrawbarCycle, [0.0; 3]);
    let pin = PinIndex(4 * 16 + 10);
    let declare = BenchEventKind::PinDeclared(Box::new(PinDeclaration {
        pin,
        name: "PE10".into(),
        direction: PinDirection::In,
    }));
    apply(&mut machine, 1, declare);
    machine
        .set_input_authority(&BoardId::from_index(0), pin, InputAuthority::User(false))
        .expect("the firmware reads the pin");
    select(&mut machine, 1);
    drawbar(&mut machine, 1_000, true);
    assert!(drawbar(&mut machine, 2_000, false).is_empty());
    let later = apply(&mut machine, 60_000_000, BenchEventKind::PinLevel { pin: PinIndex(5), level: true });
    assert_eq!(later, ["ATC_NO_TOOL_PRESENT_SIGNAL"]);
}

#[test]
fn makera_sensors_settle_before_the_first_step() {
    let mut def = template("makera_carvera");
    for input in &mut def.inputs {
        if let InputKind::MotorSwitch { at_or_above, .. } = &mut input.kind {
            *at_or_above = 0.0;
        }
    }
    let machine = Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).unwrap();
    let level = |name| machine.state().inputs.iter().find(|i| i.input_id.as_str() == name).unwrap().level;
    assert!(level("clamp_home"));
    assert!(!level("rack_sensor"));
    assert!(level("cover_1"));
    assert!(!level("main_button"));
    assert!(level("e_stop"));
}

#[test]
fn drawbar_requires_axial_alignment_on_both_sides_of_the_seat() {
    let source = rack();
    for offset in [-1.51, -1.5, 1.5, 1.51] {
        let mut machine = rebuilt(&source, |changer| {
            changer.slot_tolerance_mm = Some(1.5);
            changer.slots[0].position_mm[2] += offset;
        });
        assert!(select(&mut machine, 1).is_empty());
        assert!(drawbar(&mut machine, 2_000, true).is_empty());
        let warnings = drawbar(&mut machine, 3_000, false);
        if offset.abs() > 1.5 {
            assert_eq!(warnings, ["ATC_DEPTH"], "offset {offset}");
            assert!(machine.state().active_tool.is_none());
        } else {
            assert!(warnings.is_empty());
            assert_eq!(machine.state().active_tool, Some(ToolId::new("endmill_3mm_2f")));
        }
    }
}

fn fork_mill(n: u8, z: f64) -> Machine {
    let mut def = template("mill_atc_300");
    let rack = def.peripherals.iter_mut().find_map(|device| match device {
        PeripheralDefinition::ToolChanger(rack) => Some(rack),
        _ => None,
    }).expect("six-fork rack");
    let slot = &mut rack.slots[usize::from(n - 1)];
    slot.occupied = true;
    slot.tool_id = Some(ToolId::new("endmill_3mm_2f"));
    def.power_on.actuator_positions = vec![
        (ActuatorId(0), 40.0 + 44.0 * f64::from(n - 1)),
        (ActuatorId(1), 285.0),
        (ActuatorId(2), z),
    ];
    Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).expect("mill")
}

fn fork_pin(machine: &mut Machine, time: u64, open: bool) -> Vec<String> {
    apply(machine, time, BenchEventKind::PinLevel { pin: PinIndex(4 * 16 + 1), level: open })
}

fn tick(machine: &mut Machine, time: u64) -> Vec<String> {
    apply(machine, time, BenchEventKind::PaceReport { limit: SimTime(time), held: false, ring: None })
}

fn fork_output(machine: &mut Machine, time: u64, open: bool) -> Vec<String> {
    assert!(time >= machine.state().time.0);
    let mut warnings = fork_pin(machine, time, open);
    warnings.extend(tick(machine, time + 50_000));
    warnings
}

#[test]
fn fast_motion_before_the_clamp_limit_cannot_collect_a_holder() {
    use bench_ingest::event::MovePiece;
    for parts in [1, 2] {
        let mut mill = fork_mill(1, -52.0);
        fork_output(&mut mill, 1_000, true);
        fork_pin(&mut mill, 60_000, false);
        let mut warnings = Vec::new();
        for index in 0..parts {
            let piece = MovePiece {
                continuing_feed: 0,
                duration_us: 200 / parts,
                shape: 1.0,
                deltas: [80 / parts as i32, 0, 0, 0, 0, 0],
            };
            let time = 109_900 + u64::from(index * piece.duration_us);
            warnings.extend(apply(&mut mill, time, BenchEventKind::Move(piece)));
        }
        assert!(warnings.iter().any(|code| code == "ATC_INTERFERENCE"), "{warnings:?}");
        assert_eq!(mill.state().loaded_slot, None);
        assert!(mill.state().active_tool.is_none());
    }
}

#[test]
fn interrupted_stroke_reverses_without_taking_a_tool() {
    let mut mill = fork_mill(3, -52.0);
    fork_pin(&mut mill, 1_000, true);
    tick(&mut mill, 21_000);
    assert_eq!(mill.state().drawbar_fraction, 0.4);
    assert!(!mill.load_tool(None));
    fork_pin(&mut mill, 21_000, false);
    tick(&mut mill, 31_000);
    assert_eq!(mill.state().drawbar_fraction, 0.2);
    tick(&mut mill, 41_000);
    assert_eq!(mill.state().drawbar_fraction, 0.0);
    assert!(mill.state().active_tool.is_none());
}

#[test]
fn partial_drawbar_checkpoint_and_grant_splits_agree_at_clamp() {
    let mut mill = fork_mill(2, -52.0);
    fork_output(&mut mill, 1_000, true);
    fork_pin(&mut mill, 60_000, false);
    tick(&mut mill, 85_000);
    assert_eq!(mill.state().drawbar_fraction, 0.5);
    assert!(mill.state().active_tool.is_none());
    let saved = mill.save_state().unwrap();
    for split in [true, false] {
        assert!(mill.load_state(&saved));
        assert_eq!(mill.state().drawbar_fraction, 0.5);
        if split {
            for time in [90_000, 95_000, 109_999] {
                assert!(tick(&mut mill, time).is_empty());
                assert!(mill.state().loaded_slot.is_none());
            }
        }
        assert!(tick(&mut mill, 110_000).is_empty());
        assert_eq!(mill.state().loaded_slot, Some(2));
        assert_eq!(mill.state().drawbar_fraction, 0.0);
    }
}

#[test]
fn six_forks_follow_the_table_and_require_a_physical_clamp() {
    for n in 1..=6 {
        let mut mill = fork_mill(n, -52.0);
        assert!(select(&mut mill, i16::from(n)).is_empty());
        assert!(mill.state().active_tool.is_none());
        assert!(fork_output(&mut mill, 200_000, true).is_empty());
        let checkpoint = mill.save_state().expect("open drawbar");
        for _ in 0..2 {
            assert!(mill.load_state(&checkpoint));
            let warnings = fork_output(&mut mill, 300_000, false);
            assert!(warnings.is_empty(), "fork {n}: {warnings:?}");
            assert_eq!(mill.state().active_tool, Some(ToolId::new("endmill_3mm_2f")));
            assert_eq!(mill.state().loaded_slot, Some(u16::from(n)));
            assert!(fork_output(&mut mill, 400_000, true).is_empty());
            assert_eq!(mill.state().loaded_slot, None);
            assert!(mill.state().active_tool.is_none());
        }
    }
}

#[test]
fn historical_slide_height_cannot_pick_up_a_fork_holder() {
    let mut mill = fork_mill(3, -12.0);
    assert!(select(&mut mill, 3).is_empty());
    assert!(fork_output(&mut mill, 200_000, true).is_empty());
    assert_eq!(fork_output(&mut mill, 300_000, false), ["ATC_DEPTH"]);
    assert!(mill.state().active_tool.is_none());
}

#[test]
fn a_running_spindle_cannot_acquire_a_tool() {
    let mut mill = rack();
    assert!(select(&mut mill, 1).is_empty());
    assert!(drawbar(&mut mill, 200_000, true).is_empty());
    apply(&mut mill, 300_000, BenchEventKind::PinLevel { pin: PinIndex(8 * 16 + 4), level: false });
    apply(&mut mill, 400_000, BenchEventKind::Duty { channel: PwmChannel(1), duty: 0.5, frequency_hz: 100_000 });
    assert_eq!(drawbar(&mut mill, 5_000, false), ["ATC_SPINDLE_RUNNING"]);
    assert!(mill.state().active_tool.is_none());
}

#[test]
fn a_default_spindle_cutter_does_not_empty_matching_forks() {
    for n in 1..=2 {
        let rack = rebuilt(&fork_mill(n, -52.0), |rack| {
            for slot in &mut rack.slots[..2] {
                slot.occupied = true;
                slot.tool_id = Some(ToolId::new("endmill_3mm_2f"));
            }
        });
        let mut def = rack.definition().clone();
        def.tools[0].default_tool = Some(ToolId::new("endmill_3mm_2f"));
        let mut mill = Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).expect("mill");
        assert_eq!(mill.state().loaded_slot, None);
        assert!(fork_output(&mut mill, 100_000, true).iter().any(|code| code == "ATC_SLOT_OCCUPIED"));
        assert_eq!(mill.state().active_tool, Some(ToolId::new("endmill_3mm_2f")));
    }
}

#[test]
fn selecting_an_identical_cutter_does_not_move_it() {
    let mut mill = rebuilt(&fork_mill(1, -52.0), |rack| {
        rack.slots[1].occupied = true;
        rack.slots[1].tool_id = rack.slots[0].tool_id.clone();
    });
    fork_output(&mut mill, 100_000, true);
    fork_output(&mut mill, 200_000, false);
    apply(&mut mill, 300_000, BenchEventKind::ToolSelected { tool: 2 });
    assert_eq!(mill.state().selected_tool_number, Some(2));
    assert_eq!(mill.state().loaded_slot, Some(1));
    let checkpoint = mill.save_state().expect("loaded");
    assert!(mill.load_state(&checkpoint));
    assert_eq!(mill.state().loaded_slot, Some(1));
}

/// Replay physical motor edges, including the moving table, without issuing any
/// direct tool loads. Distances are integral millimetres on the 400 step/mm mill.
fn fork_travel(mill: &mut Machine, time: &mut u64, axis: u8, distance: i32) {
    for _ in 0..distance.unsigned_abs() * 400 {
        *time += 100;
        let step = BenchEventKind::Step { actuator: ActuatorId(axis), positive: distance > 0 };
        let warnings = apply(mill, *time, step);
        assert!(warnings.is_empty(), "{warnings:?}");
    }
    mill.refresh_pose();
}

#[test]
fn moving_table_exchanges_probe_flat_and_ball_and_returns_each() {
    let ids = ["probe_tip_2mm", "ball_5mm_2f", "endmill_3mm_2f"];
    let mut mill = rebuilt(&fork_mill(1, 0.0), |rack| {
        for (slot, tool) in rack.slots.iter_mut().zip(ids) {
            slot.tool_id = Some(ToolId::new(tool));
            slot.occupied = true;
        }
    });
    let mut time = 100_000;
    assert!(fork_output(&mut mill, time, true).is_empty());
    let mut previous = 1;
    for n in [1, 3, 2, 1] {
        time += 500_000;
        assert!(apply(&mut mill, time, BenchEventKind::ToolSelected { tool: n }).is_empty());
        assert!(mill.state().active_tool.is_none());
        fork_travel(&mut mill, &mut time, 0, i32::from(n - previous) * 44);
        fork_travel(&mut mill, &mut time, 2, -52);
        time += 1;
        assert!(fork_output(&mut mill, time, false).is_empty());
        let index = usize::try_from(n - 1).unwrap();
        assert_eq!(mill.state().active_tool, Some(ToolId::new(ids[index])));
        time += 500_000;
        fork_travel(&mut mill, &mut time, 1, -45);
        fork_travel(&mut mill, &mut time, 2, 52);
        fork_travel(&mut mill, &mut time, 2, -52);
        fork_travel(&mut mill, &mut time, 1, 45);
        time += 1;
        assert!(fork_output(&mut mill, time, true).is_empty());
        assert!(mill.state().active_tool.is_none());
        time += 500_000;
        fork_travel(&mut mill, &mut time, 2, 52);
        previous = n;
    }
}

#[test]
fn restarting_between_the_jaws_preserves_the_single_holder_and_axis_position() {
    for reason in [bench_machine::ResetReason::PowerCycle, bench_machine::ResetReason::Requested] {
        let mut mill = fork_mill(3, -52.0);
        fork_output(&mut mill, 100_000, true);
        fork_output(&mut mill, 200_000, false);
        let mut time = 300_000;
        fork_travel(&mut mill, &mut time, 1, -12);
        let pose = mill.state().tool_pose.translation;
        let rest = mill.state().rest_tool_in_part.translation;
        mill.reset(reason);
        assert_eq!(mill.state().rest_tool_in_part.translation, rest);
        assert_eq!(mill.state().tool_pose.translation, pose);
        assert_eq!(mill.state().loaded_slot, Some(3));
        assert_eq!(mill.state().active_tool, Some(ToolId::new("endmill_3mm_2f")));
        assert!(!mill.load_tool(None));
        time = 0;
        fork_travel(&mut mill, &mut time, 1, 12);
        assert!(fork_output(&mut mill, time + 1, true).is_empty());
        assert!(mill.state().active_tool.is_none());
        mill.reset(reason);
        assert!(mill.state().active_tool.is_none());
        assert!(fork_output(&mut mill, 100_000, false).is_empty());
        assert_eq!(mill.state().loaded_slot, Some(3));
    }
}

#[test]
fn trapped_holder_and_engaged_stud_require_reseating_after_checkpoint() {
    for (withdraw, axis) in [(false, 2), (false, 0), (false, 1), (true, 0), (true, 1)] {
        let mut mill = fork_mill(1, -52.0);
        fork_output(&mut mill, 100_000, true);
        fork_output(&mut mill, 200_000, false);
        if withdraw {
            fork_output(&mut mill, 300_000, true);
        }
        let mut time = 400_000;
        let mut errors = Vec::new();
        for _ in 0..400 {
            time += 100;
            let step = BenchEventKind::Step { actuator: ActuatorId(axis), positive: true };
            errors.extend(apply(&mut mill, time, step));
        }
        assert_eq!(errors, ["ATC_INTERFERENCE"], "withdraw={withdraw}, axis={axis}");
        let checkpoint = mill.save_state().unwrap();
        let mut restored = fork_mill(1, -52.0);
        assert!(restored.load_state(&checkpoint));
        assert_eq!(restored.state().loaded_slot, (!withdraw).then_some(1));
        assert!(!restored.load_tool(None));
        fork_travel(&mut restored, &mut time, axis, -1);
        assert!(fork_output(&mut restored, time + 1, !withdraw).is_empty());
        assert_eq!(restored.state().loaded_slot, withdraw.then_some(1));
    }
}

#[test]
fn fork_definition_rejects_overlapping_seats_and_impossible_clearance() {
    for overlap in [true, false] {
        let mut def = fork_mill(1, -52.0).definition().clone();
        for device in &mut def.peripherals {
            if let PeripheralDefinition::ToolChanger(rack) = device {
                if overlap {
                    rack.slots[1].position_mm = rack.slots[0].position_mm;
                } else {
                    rack.fork.as_mut().unwrap().withdraw_mm = 0.0;
                }
            }
        }
        assert!(Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).is_err());
    }
}

#[test]
fn motor_drawbar_stays_open_during_axis_motion() {
    let mut def = template("makera_carvera");
    for device in &mut def.peripherals {
        if let PeripheralDefinition::ToolChanger(rack) = device {
            rack.drawbar_motor.as_mut().unwrap().released_below = 0.1;
        }
    }
    let mut machine = Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).unwrap();
    let step = BenchEventKind::Step { actuator: ActuatorId(0), positive: false };
    assert!(apply(&mut machine, 1000, step).is_empty());
    machine.refresh_pose();
    assert!(machine.state().peripherals.iter().any(|device| {
        matches!(device.data, PeripheralData::ToolChanger { drawbar_open: true, .. })
    }));
}

#[test]
fn sideways_entry_cannot_collect_a_stored_tool_even_after_checkpoint() {
    let source = fork_mill(3, -52.0);
    let mut def = source.definition().clone();
    def.power_on.actuator_positions[1].1 = 240.0;
    let mut mill = Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).unwrap();
    let mut time = 1_000;
    assert!(fork_output(&mut mill, time, true).is_empty());
    time += 50_000;
    let mut warnings = Vec::new();
    for _ in 0..45 * 400 {
        time += 100;
        let step = BenchEventKind::Step { actuator: ActuatorId(1), positive: true };
        warnings.extend(apply(&mut mill, time, step));
    }
    assert_eq!(warnings, ["ATC_INTERFERENCE"]);
    let saved = mill.save_state().unwrap();
    assert!(mill.load_state(&saved));
    assert_eq!(fork_output(&mut mill, time + 1, false), ["ATC_INTERFERENCE"]);
    assert!(mill.state().active_tool.is_none());
    time += 50_001;
    fork_travel(&mut mill, &mut time, 1, -45);
    fork_travel(&mut mill, &mut time, 2, 52);
    assert!(fork_output(&mut mill, time + 1, true).is_empty());
    time += 50_001;
    fork_travel(&mut mill, &mut time, 1, 45);
    fork_travel(&mut mill, &mut time, 2, -52);
    assert!(fork_output(&mut mill, time + 1, false).is_empty());
    assert_eq!(mill.state().loaded_slot, Some(3));
}

#[test]
fn idle_feedback_timeout_follows_clamp_time_across_grant_sizes() {
    for split in [false, true] {
        let mut mill = fork_mill(1, -52.0);
        let pin = PinIndex(4 * 16 + 10);
        let declaration = PinDeclaration { pin, name: "PE10".into(), direction: PinDirection::In };
        apply(&mut mill, 1, BenchEventKind::PinDeclared(Box::new(declaration)));
        mill.set_input_authority(&BoardId::from_index(0), pin, InputAuthority::User(false)).unwrap();
        assert!(fork_output(&mut mill, 1_000, true).is_empty());
        assert!(fork_pin(&mut mill, 60_000, false).is_empty());
        if split {
            assert!(tick(&mut mill, 109_999).is_empty());
            assert!(mill.state().active_tool.is_none());
            assert!(tick(&mut mill, 30_109_999).is_empty());
        }
        assert_eq!(tick(&mut mill, 30_110_000), ["ATC_NO_TOOL_PRESENT_SIGNAL"]);
        assert_eq!(mill.state().active_tool, Some(ToolId::new("endmill_3mm_2f")));
        let sensor = mill.state().inputs.iter().find(|i| i.pin == Some(pin)).unwrap();
        assert!(sensor.active && !sensor.level);
        assert!(tick(&mut mill, 31_000_000).is_empty());
    }
}

#[test]
fn explicit_selection_and_unload_do_not_transfer_the_holder() {
    let mut mill = rebuilt(&fork_mill(3, -52.0), |rack| {
        let map = rack.selection.as_mut().unwrap();
        map.unload = -1;
        map.numbers.insert("t3".into(), 0);
    });
    assert!(select(&mut mill, 0).is_empty());
    assert!(mill.state().active_tool.is_none());
    assert!(fork_output(&mut mill, 10_000, true).is_empty());
    assert!(fork_output(&mut mill, 70_000, false).is_empty());
    assert_eq!(mill.state().loaded_slot, Some(3));
    assert!(apply(&mut mill, 130_000, BenchEventKind::ToolSelected { tool: -1 }).is_empty());
    assert_eq!(mill.state().loaded_slot, Some(3));
    assert!(fork_output(&mut mill, 140_000, true).is_empty());
    assert!(mill.state().active_tool.is_none());
}

#[test]
fn wrong_holder_reports_presence_but_cannot_cut_until_reconciled() {
    let mut mill = rebuilt(&fork_mill(1, -52.0), |rack| {
        rack.slots[0].assembly_id = Some("actual".into());
        rack.slots[1].occupied = true;
        rack.slots[1].tool_id = rack.slots[0].tool_id.clone();
        rack.slots[1].assembly_id = Some("requested".into());
    });
    assert!(select(&mut mill, 2).is_empty());
    assert!(fork_output(&mut mill, 10_000, true).is_empty());
    assert_eq!(fork_output(&mut mill, 70_000, false), ["ATC_WRONG_SLOT"]);
    assert_eq!(mill.state().loaded_slot, Some(1));
    assert!(mill.state().inputs.iter().any(|i| i.pin == Some(PinIndex(74)) && i.active));
    let mut time = 130_000;
    fork_travel(&mut mill, &mut time, 1, -45);
    let check = |mill: &mut Machine, time: &mut u64, expected: Option<&str>| {
        mill.flush_motion();
        fork_travel(mill, time, 0, 1);
        let mut seen = false;
        for event in mill.flush_motion() {
            if let MachineOutput::Segment(segment) = event {
                assert_eq!(segment.tool.is_some(), expected.is_some());
                assert_eq!(segment.assembly_id.as_deref(), expected);
                seen = true;
            }
        }
        assert!(seen);
    };
    check(&mut mill, &mut time, None);
    let bytes = mill.save_state().unwrap();
    assert!(mill.load_state(&bytes));
    mill.reset(bench_machine::ResetReason::Requested);
    time = 1_000;
    check(&mut mill, &mut time, None);
    assert!(apply(&mut mill, time, BenchEventKind::ToolSelected { tool: 1 }).is_empty());
    check(&mut mill, &mut time, Some("actual"));
}

#[test]
fn identical_cutters_keep_distinct_owners_through_release_reset_and_checkpoint() {
    use bench_types::snapshot::AssemblyOwner;
    let mut mill = rebuilt(&fork_mill(1, -52.0), |rack| {
        for (i, slot) in rack.slots[..2].iter_mut().enumerate() {
            slot.occupied = true;
            slot.tool_id = Some(ToolId::new("endmill_3mm_2f"));
            slot.assembly_id = Some(format!("holder-{i}"));
            slot.workshop_item_id = Some(format!("item_{i}"));
        }
    });
    let check = |machine: &Machine, first: AssemblyOwner| {
        let inventory = &machine.state().assemblies;
        assert_eq!(inventory.len(), 2);
        for (i, assembly) in inventory.iter().enumerate() {
            assert_eq!(assembly.assembly_id, format!("holder-{i}"));
            assert_eq!(assembly.workshop_item_id, Some(format!("item_{i}")));
            assert_eq!(assembly.tool_id, "endmill_3mm_2f");
        }
        assert_eq!(inventory[0].owner, first);
        assert_eq!(inventory[1].owner, AssemblyOwner::Pocket);
    };
    check(&mill, AssemblyOwner::Pocket);
    fork_output(&mut mill, 1_000, true);
    fork_output(&mut mill, 60_000, false);
    check(&mill, AssemblyOwner::Spindle);
    let bytes = mill.save_state().unwrap();
    mill.reset(bench_machine::ResetReason::Requested);
    check(&mill, AssemblyOwner::Spindle);
    assert!(mill.load_state(&bytes));
    check(&mill, AssemblyOwner::Spindle);
    fork_output(&mut mill, 120_000, true);
    check(&mill, AssemblyOwner::Pocket);
}

#[test]
fn two_pockets_cannot_claim_one_holder_or_one_purchase() {
    for duplicate_item in [false, true] {
        let mut def = fork_mill(1, -52.0).definition().clone();
        for device in &mut def.peripherals {
            let PeripheralDefinition::ToolChanger(rack) = device else { continue };
            for (i, slot) in rack.slots[..2].iter_mut().enumerate() {
                slot.occupied = true;
                slot.tool_id = Some(ToolId::new("endmill_3mm_2f"));
                slot.assembly_id = Some(format!("holder-{}", if duplicate_item { i } else { 0 }));
                slot.workshop_item_id = Some(format!("item_{}", if duplicate_item { 0 } else { i }));
            }
        }
        assert!(Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).is_err());
    }
}
