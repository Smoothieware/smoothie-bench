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
        tool_present_input: None,
        spindle,
        sequence_hint: sequence,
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
