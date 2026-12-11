//! A machine restored from a checkpoint behaves like the one that kept running.
mod support;

use bench_ingest::event::{BenchEvent, BenchEventKind};
use bench_ingest::rawrec;
use bench_ingest::replay::{replay, ReplayMode};
use bench_ingest::sbrec::{self, Meta};
use bench_machine::Machine;
use bench_types::{ActuatorId, BoardId, NullLogger, SimTime};
use std::sync::Arc;
use support::template;

fn machine(id: &str) -> Machine {
    Machine::new(Arc::new(template(id)), &[], Arc::new(NullLogger)).expect("machine builds")
}

fn step(m: &mut Machine, index: u64) -> String {
    let actuator = ActuatorId(u8::try_from(index / 7 % 3).expect("small"));
    let event = BenchEvent {
        ordinal: 0,
        board: 0,
        generation: 1,
        time: SimTime(10 + index * 37),
        kind: BenchEventKind::Step { actuator, positive: (index / 400).is_multiple_of(2) },
    };
    format!("{:?}", m.apply(&BoardId::from_index(0), &event))
}

#[test]
fn a_restored_machine_continues_exactly_like_the_original() {
    for id in ["mill_3axis_300", "corexy_printer_250", "delta_printer_r120"] {
        for split in [0_u64, 1, 333, 1500] {
            let mut original = machine(id);
            for index in 0..split {
                step(&mut original, index);
            }
            let saved = original.save_state().expect("saves");
            let mut restored = machine(id);
            assert!(restored.load_state(&saved), "{id} at {split}");
            assert_eq!(restored.save_state().expect("saves again"), saved, "{id} at {split}: bytes");
            for index in split..split + 900 {
                assert_eq!(
                    step(&mut restored, index),
                    step(&mut original, index),
                    "{id} at {split}, {index}"
                );
            }
            original.refresh_pose();
            restored.refresh_pose();
            assert_eq!(restored.state(), original.state(), "{id} at {split}");
        }
    }
}

#[test]
fn bytes_of_another_machine_are_refused() {
    let saved = machine("mill_3axis_300").save_state().expect("saves");
    assert!(!machine("mill_3axis_300").load_state(&saved[..saved.len() / 2]));
    assert!(!machine("mill_3axis_300").load_state(&[1, 2, 3]));
}

fn recorded(name: &str) -> Vec<BenchEvent> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../fixtures/streams/{name}.rawrec.fixture"));
    let raw = std::fs::read(path).expect("fixture");
    let meta = Meta { machine_id: "fixture".into(), ..Meta::default() };
    let converted = rawrec::convert(&raw, Vec::new(), &meta).expect("converts");
    replay(&sbrec::parse(&converted).expect("parses"), ReplayMode::AsFastAsPossible).events
}

/// What a user does between events, so overrides, probe contact and spool state are part of what is saved.
fn meddle(m: &mut Machine, index: usize, total: usize) {
    if index == total / 3 {
        let def = m.definition().clone();
        for input in &def.inputs {
            m.set_input(&input.input_id.0, true);
        }
        let at = m.state().time;
        for peripheral in &def.peripherals {
            m.set_probe_contact(peripheral.peripheral_id(), true, at);
            m.set_filament_runout(peripheral.peripheral_id(), true, at);
            m.replace_spool(peripheral.peripheral_id(), Some(1234.0));
        }
    }
}

/// Recorded firmware streams (declarations, homing, probing, heaters, laser duty, tool changes) split at
/// about fifty places each: the restored machine gives the same outputs and the same saved bytes.
#[test]
fn restoring_inside_recorded_firmware_streams_changes_nothing() {
    let templates =
        ["mill_3axis_300", "corexy_printer_250", "laser_corexy_400", "router_1300", "hybrid_mill_extruder"];
    for name in ["fw_heater", "fw_homing", "fw_laser_duty", "fw_probe", "fw_square_full", "fw_tool_change"] {
        let events = recorded(name);
        let every = (events.len() / 50).max(1);
        for id in templates {
            let mut original = machine(id);
            let mut shadow: Option<Machine> = None;
            for (index, event) in events.iter().enumerate() {
                if index.is_multiple_of(every) {
                    if let Some(restored) = &shadow {
                        assert_eq!(
                            restored.save_state(),
                            original.save_state(),
                            "{id} {name} before {index}"
                        );
                    }
                    let saved = original.save_state().expect("saves");
                    let mut restored = machine(id);
                    assert!(restored.load_state(&saved), "{id} {name} at {index}");
                    assert_eq!(restored.save_state().expect("saves"), saved, "{id} {name} at {index}: bytes");
                    shadow = Some(restored);
                }
                meddle(&mut original, index, events.len());
                let board = BoardId::from_index(event.board);
                let out = format!("{:?}", original.apply(&board, event));
                if let Some(restored) = &mut shadow {
                    meddle(restored, index, events.len());
                    let again = format!("{:?}", restored.apply(&board, event));
                    assert_eq!(again, out, "{id} {name} event {index}");
                }
            }
        }
    }
}
