//! Synthetic pulses through the normal ingest path, including steps between pose samples.
mod support;
use bench_config::MACHINE_TEMPLATES;
use bench_ingest::event::{BenchEvent, BenchEventKind};
use bench_machine::{Machine, MachineOutput};
use bench_types::{ActuatorId, BoardId, NullLogger, SimTime};
use std::sync::Arc;

fn pulse(m: &mut Machine, id: u8, positive: bool) -> &[MachineOutput] {
    let time = SimTime(m.state().time.0 + 100);
    m.apply(
        &BoardId::from_index(0),
        &BenchEvent {
            ordinal: time.0,
            board: 0,
            generation: 1,
            time,
            kind: BenchEventKind::Step { actuator: ActuatorId(id), positive },
        },
    )
}

#[test]
fn every_template_stops_on_a_frame_and_preserves_commanded_steps() {
    for template in MACHINE_TEMPLATES {
        let mut def = template.definition().unwrap();
        let name = template.template_id;
        // A short stroke makes it inexpensive to cross the frame on every architecture.
        let initial = Machine::new(Arc::new(def.clone()), &[], Arc::new(NullLogger)).unwrap();
        for (axis, position) in def.axes.iter_mut().zip(&initial.state().axis_positions) {
            axis.min = position - 0.1;
            axis.max = position + 0.1;
            axis.home_position = *position;
        }
        let mut m = Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).unwrap();
        for _ in 0..500 {
            pulse(&mut m, 0, true);
        }
        m.refresh_pose();
        assert!(m.state().frame_impact.is_some(), "{name}");
        assert_eq!(m.state().actuators[0].steps, 500, "{name}");
        for (a, v) in m.definition().axes.iter().zip(&m.state().axis_positions) {
            assert!(*v <= a.max + 1e-8 && *v >= a.min - 1e-8, "{name}: {v}");
        }
    }
}

#[test]
fn mill_reverses_immediately_and_only_servos_raise_the_fault_line() {
    for (name, servo) in [("mill_3axis_300", false), ("haas_vf2", true)] {
        let mut def = support::template(name);
        let y = def.axes[1].max;
        let scale = def.actuators[1].steps_per_unit.unwrap();
        def.power_on.actuator_positions[1].1 = y;
        let mut m = Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).unwrap();
        for _ in 0..100 {
            pulse(&mut m, 1, true);
        }
        pulse(&mut m, 1, false);
        m.refresh_pose();
        assert!((m.state().axis_positions[1] - (y - 1.0 / scale)).abs() < 1e-8);
        assert_eq!(m.state().actuators[1].steps, 99);
        let hit = m.state().frame_impact.unwrap();
        assert_eq!(hit.servo, servo);
        let joint = &m.definition().tree.joints[hit.joint.unwrap()];
        assert_eq!(hit.positive, joint.scale > 0.0);
        assert!(joint.axis_in_parent[1].abs() > 0.9);
        assert_eq!(
            m.state().inputs.iter().any(|i| i.input_id.as_str() == "servo_alarm" && i.active && i.level),
            servo
        );
    }
}

#[test]
fn delta_stalls_one_tower_and_keeps_the_skew_when_reversing() {
    let mut def = support::template("delta_printer_r120");
    let start = def.power_on.actuator_positions[0].1;
    def.endstops[0].trigger_position = start;
    let mut m = Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).unwrap();
    for positive in [true, false] {
        for _ in 0..160 {
            for id in 0..3 {
                pulse(&mut m, id, positive);
            }
        }
    }
    m.refresh_pose();
    assert_eq!(m.state().actuators[0].steps, 0);
    assert!((m.state().actuators[0].position - start + 1.0).abs() < 1e-8);
    assert!(m.state().axis_positions[0].hypot(m.state().axis_positions[1]) > 0.1);
}

#[test]
fn restored_round_trip_cuts_at_the_displaced_position() {
    let mut def = support::template("mill_3axis_300");
    def.power_on.actuator_positions[1].1 = 300.0;
    let build = || Machine::new(Arc::new(def.clone()), &[], Arc::new(NullLogger)).unwrap();
    let mut live = build();
    let initial = live.state().tool_in_part.translation;
    for _ in 0..400 {
        pulse(&mut live, 1, true);
    }
    let mut restored = build();
    assert!(restored.load_state(&live.save_state().unwrap()));
    for m in [&mut live, &mut restored] {
        let mut last = None;
        for _ in 0..400 {
            for event in pulse(m, 1, false) {
                if let MachineOutput::Segment(segment) = event {
                    last = Some(segment.to.translation);
                }
            }
        }
        for event in m.flush_motion() {
            if let MachineOutput::Segment(segment) = event {
                last = Some(segment.to.translation);
            }
        }
        assert_eq!(m.state().actuators[1].steps, 0);
        assert!(((last.expect("tool segment") - initial).length() - 1.0).abs() < 1e-8);
    }
    assert_eq!(live.state(), restored.state());
}

#[test]
fn delta_extrusion_follows_the_displaced_nozzle() {
    let mut def = support::template("delta_printer_r120");
    def.endstops[0].trigger_position = def.power_on.actuator_positions[0].1;
    let mut m = Machine::new(Arc::new(def), &[], Arc::new(NullLogger)).unwrap();
    let initial = m.state().tool_in_part.translation;
    for positive in [true, false] {
        for _ in 0..160 {
            pulse(&mut m, 0, positive);
        }
    }
    m.flush_motion();
    let mut deposited = false;
    for _ in 0..100 {
        pulse(&mut m, 3, true);
        for event in pulse(&mut m, 2, true) {
            if let MachineOutput::Segment(segment) = event {
                if segment.extruder_delta_mm.first().is_some_and(|v| *v > 0.0) {
                    let offset = segment.to.translation - initial;
                    assert!(offset.x.hypot(offset.y) > 0.1);
                    deposited = true;
                }
            }
        }
    }
    assert!(deposited, "no extruding segment received");
}
