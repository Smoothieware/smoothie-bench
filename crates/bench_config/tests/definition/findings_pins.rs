//! Pin and board finding codes of spec 03 3.14 (3.2.0 boards, 3.8 pin ownership).
use super::findings::only;
use super::support::{board, codes, mill};
use bench_config::definition::{PeripheralDefinition, PinBinding, PinOwner, PinRef, SpindleSpeedSource};
use bench_config::finding::*;
use bench_config::{validate, MachineDefinition};
use bench_types::BoardId;

/// Puts every pin and actuator of the mill on `board0`.
fn mill_on_board0() -> MachineDefinition {
    let mut d = mill();
    let b0 = BoardId::from_index(0);
    for actuator in &mut d.actuators {
        actuator.board = Some(b0.clone());
    }
    for input in &mut d.inputs {
        input.pin.board = Some(b0.clone());
    }
    let PeripheralDefinition::Spindle(s) = &mut d.peripherals[0] else { unreachable!() };
    if let Some(pin) = &mut s.enable_pin {
        pin.board = Some(b0.clone());
    }
    if let SpindleSpeedSource::Pwm { pin, .. } = &mut s.speed_source {
        pin.board = Some(b0);
    }
    d
}

#[test]
fn pin_conflict() {
    let mut d = mill();
    d.inputs[1].pin = PinRef::new("pd_0");
    assert_eq!(only(&d, DEF_PIN_CONFLICT), 1, "PD0 and pd_0 are the same pin");
    // A shared binding allows it.
    d.pin_bindings.push(PinBinding {
        pin: PinRef::new("PD0"),
        owner: PinOwner::Unused,
        inverted: false,
        shared: true,
    });
    assert!(validate(&d, &[]).is_empty());
    // `nc` never conflicts, and one element may repeat its own pin.
    let mut d = mill();
    d.inputs[0].pin = PinRef::new("nc");
    d.inputs[1].pin = PinRef::new("nc");
    let PeripheralDefinition::Spindle(s) = &mut d.peripherals[0] else { unreachable!() };
    s.direction_pin = s.enable_pin.clone();
    assert!(validate(&d, &[]).is_empty());
}

#[test]
fn pin_syntax() {
    let mut d = mill();
    d.inputs[0].pin = PinRef::new("2.4");
    d.pin_bindings.push(PinBinding {
        pin: PinRef::new("PZ9"),
        owner: PinOwner::Unused,
        inverted: false,
        shared: false,
    });
    let findings = validate(&d, &[]);
    assert_eq!(codes(&findings), [DEF_PIN_SYNTAX]);
    let paths: Vec<&str> = findings.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["/inputs/0/pin", "/pin_bindings/0/pin"]);
}

#[test]
fn unknown_board() {
    let mut d = mill();
    d.inputs[0].pin = PinRef::on_board(BoardId::from_index(5), "PD0");
    d.actuators[0].board = Some(BoardId::from_index(1));
    let boards = [board(0, "mill_3axis_300"), board(1, "another_machine")];
    let findings = validate(&d, &boards);
    assert_eq!(codes(&findings), [DEF_UNKNOWN_BOARD], "{findings:#?}");
    assert_eq!(findings.len(), 2, "board5 does not exist and board1 drives another machine");
}

#[test]
fn board_ambiguous() {
    let boards = [board(0, "mill_3axis_300"), board(1, "mill_3axis_300")];
    let findings = validate(&mill(), &boards);
    assert_eq!(codes(&findings), [DEF_BOARD_AMBIGUOUS]);
    assert_eq!(findings.len(), 3 + 4 + 2, "three actuators, four inputs, two spindle pins");
    assert!(validate(&mill_on_board0(), &boards).is_empty());
}

#[test]
fn pin_board_split() {
    let boards = [board(0, "mill_3axis_300"), board(1, "mill_3axis_300")];
    let mut d = mill_on_board0();
    let PeripheralDefinition::Spindle(s) = &mut d.peripherals[0] else { unreachable!() };
    if let SpindleSpeedSource::Pwm { pin, .. } = &mut s.speed_source {
        pin.board = Some(BoardId::from_index(1));
    }
    let findings = validate(&d, &boards);
    assert_eq!(codes(&findings), [DEF_PIN_BOARD_SPLIT]);
    assert_eq!(findings[0].path, "/peripherals/0");
    // The same pin on another board is a different pin: no conflict.
    let mut d = mill_on_board0();
    d.inputs[1].pin = PinRef::on_board(BoardId::from_index(1), "PD0");
    assert!(validate(&d, &boards).is_empty());
}
