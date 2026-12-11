//! Reduced pick and place on the SCARA template (spec 05 5.9).
mod support;

use bench_config::definition::PeripheralDefinition;
use bench_ingest::event::{BenchEvent, BenchEventKind};
use bench_machine::{Machine, MachineOutput};
use bench_types::{BoardId, NullLogger, PinIndex, SimTime};
use std::sync::Arc;
use support::template;

/// A machine whose feeder sits where the nozzle starts, so no motion is needed.
fn machine(count: u32, offset_mm: f64) -> (Machine, PinIndex) {
    let mut def = template("pick_place_scara");
    let tip = {
        let probe = Machine::new(Arc::new(def.clone()), &[], Arc::new(NullLogger)).expect("machine");
        probe.state().tool_pose.translation
    };
    for peripheral in &mut def.peripherals {
        if let PeripheralDefinition::Feeder(feeder) = peripheral {
            feeder.pick_position_mm = [tip.x + offset_mm, tip.y, tip.z];
            feeder.part_count = count;
        }
    }
    // The template's vacuum output is PI4.
    (Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).expect("machine"), PinIndex(8 * 16 + 4))
}

fn vacuum(machine: &mut Machine, pin: PinIndex, level: bool, time: u64) -> Vec<String> {
    let kind = BenchEventKind::PinLevel { pin, level };
    let event = BenchEvent { ordinal: 0, board: 0, generation: 1, time: SimTime(time), kind };
    machine
        .apply(&BoardId::from_index(0), &event)
        .iter()
        .filter_map(|o| match o {
            MachineOutput::Warning(w) if w.code.starts_with("PNP_") => Some(w.code.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn pick_place_and_deplete() {
    let (mut machine, pin) = machine(1, 0.0);
    assert!(vacuum(&mut machine, pin, true, 1_000).is_empty());
    assert_eq!(machine.state().parts.held.len(), 1);
    assert!(vacuum(&mut machine, pin, false, 2_000).is_empty());
    assert_eq!(machine.state().parts.placed.len(), 1);
    assert_eq!(vacuum(&mut machine, pin, true, 3_000), ["PNP_FEEDER_EMPTY"]);
}

#[test]
fn vacuum_away_from_a_part_misses() {
    let (mut machine, pin) = machine(5, 20.0);
    assert_eq!(vacuum(&mut machine, pin, true, 1_000), ["PNP_PICK_MISSED"]);
    assert!(vacuum(&mut machine, pin, false, 2_000).is_empty());
    assert!(machine.state().parts.placed.is_empty());
}

#[test]
fn a_release_is_judged_against_the_declared_target() {
    let judged = |offset: [f64; 3]| {
        let (machine, pin) = machine(1, 0.0);
        let tip = machine.state().tool_pose.translation;
        let mut def = machine.definition().clone();
        for peripheral in &mut def.peripherals {
            if let PeripheralDefinition::Gripper(gripper) = peripheral {
                gripper.place_targets_mm = vec![[tip.x - offset[0], tip.y - offset[1], tip.z - offset[2]]];
            }
        }
        let mut machine = Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).expect("machine");
        assert!(vacuum(&mut machine, pin, true, 1_000).is_empty());
        vacuum(&mut machine, pin, false, 2_000)
    };
    assert!(judged([0.05, 0.0, 1.0]).is_empty());
    assert_eq!(judged([0.5, 0.0, 1.0]), ["PNP_PLACE_OFFSET"]);
    assert_eq!(judged([0.0, 0.0, 3.0]), ["PNP_DROP_HEIGHT"]);
    assert!(judged([20.0, 0.0, 3.0]).is_empty(), "no target nearby");
}

#[test]
fn a_release_at_the_wrong_rotation_is_reported() {
    let judged = |wanted_yaw: f64| {
        let (machine, pin) = machine(1, 0.0);
        let tip = machine.state().tool_pose.translation;
        let mut def = machine.definition().clone();
        for peripheral in &mut def.peripherals {
            if let PeripheralDefinition::Gripper(gripper) = peripheral {
                gripper.place_targets_mm = vec![tip.to_array()];
                gripper.place_target_yaws_deg = vec![wanted_yaw];
            }
        }
        let mut machine = Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).expect("machine");
        assert!(vacuum(&mut machine, pin, true, 1_000).is_empty());
        vacuum(&mut machine, pin, false, 2_000)
    };
    assert!(judged(1.0).is_empty());
    assert_eq!(judged(90.0), ["PNP_PLACE_OFFSET"]);
}

#[test]
fn a_mechanical_gripper_closing_on_nothing_it_can_hold_is_reported() {
    let closed = |offset: f64, width: f64| {
        let (machine, pin) = machine(1, offset);
        let mut def = machine.definition().clone();
        for peripheral in &mut def.peripherals {
            match peripheral {
                PeripheralDefinition::Gripper(gripper) => gripper.jaw_range_mm = Some([1.0, 4.0]),
                PeripheralDefinition::Feeder(feeder) => feeder.part_width_mm = Some(width),
                _ => {}
            }
        }
        let mut machine = Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).expect("machine");
        vacuum(&mut machine, pin, true, 1_000)
    };
    assert!(closed(0.0, 2.0).is_empty());
    assert_eq!(closed(20.0, 2.0), ["PNP_GRIPPER_EMPTY_CLOSE"]);
    assert_eq!(closed(0.0, 6.0), ["PNP_GRIPPER_EMPTY_CLOSE"]);
}

#[test]
fn picking_again_before_the_feeder_advanced_is_reported() {
    let (machine, pin) = machine(5, 0.0);
    let mut def = machine.definition().clone();
    for peripheral in &mut def.peripherals {
        if let PeripheralDefinition::Feeder(feeder) = peripheral {
            feeder.advance_pin = Some(bench_config::definition::PinRef::new("PE9"));
        }
    }
    let mut machine = Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).expect("machine");
    assert!(vacuum(&mut machine, pin, true, 1_000).is_empty());
    assert!(vacuum(&mut machine, pin, false, 2_000).is_empty());
    assert_eq!(vacuum(&mut machine, pin, true, 3_000), ["PNP_FEEDER_NOT_ADVANCED"]);
}

#[test]
fn a_held_part_moved_into_a_released_one_is_reported() {
    let (machine, pin) = machine(5, 0.0);
    let mut def = machine.definition().clone();
    for peripheral in &mut def.peripherals {
        if let PeripheralDefinition::Feeder(feeder) = peripheral {
            feeder.part_width_mm = Some(2.0);
            feeder.advance_pin = None;
        }
    }
    let mut machine = Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).expect("machine");
    assert!(vacuum(&mut machine, pin, true, 1_000).is_empty());
    assert!(vacuum(&mut machine, pin, false, 2_000).is_empty());
    // The nozzle has not moved: the next part from the feeder is picked inside the one just put down.
    assert!(vacuum(&mut machine, pin, true, 3_000).is_empty());
    let step = BenchEventKind::Step { actuator: bench_types::ActuatorId(0), positive: true };
    let mut codes = Vec::new();
    for (time, kind) in
        [(4_000, step.clone()), (4_100, BenchEventKind::PinLevel { pin: PinIndex(5), level: true })]
    {
        let event = BenchEvent { ordinal: 0, board: 0, generation: 1, time: SimTime(time), kind };
        codes.extend(machine.apply(&BoardId::from_index(0), &event).iter().filter_map(|o| match o {
            MachineOutput::Warning(w) if w.code == "PNP_BODY_COLLISION" => Some(w.code.clone()),
            _ => None,
        }));
    }
    assert_eq!(codes, ["PNP_BODY_COLLISION"]);
}
