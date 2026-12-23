//! Plan improve-6 acceptance: a probe touching stock gives the same input writes, trigger state and
//! checkpoint whether or not inspection queries run between the motion steps.
use super::*;
use bench_wire::ipc::InspectQuery;

#[allow(clippy::cast_possible_truncation)] // millimetres of a small test part fit in i64 nanometres
fn nm(mm: f64) -> i64 {
    (mm * 1e6).round() as i64
}

struct Outcome {
    writes: Vec<(u8, ReturnOp)>,
    triggered: bool,
    state: Vec<u8>,
    answered: usize,
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a few hundred motor steps
fn touch(inspect: bool) -> Outcome {
    let mut sim = simulation(mill(), vec![]);
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(boot(0, 1))]), &mut sink);
    let tip = sim.machine_state().unwrap().tool_in_part.translation;
    let origin = [tip.x - 4.0, tip.y - 4.0, tip.z - 4.5];
    let stock = serde_json::json!({
        "id": "touched", "name": "Touched stock", "shape": { "kind": "box", "size_mm": [8.0, 8.0, 4.0] },
        "origin_in_machine_mm": origin, "material": "aluminium_6061", "pitch_mm": 0.1, "resolution_mode": "full",
    });
    sim.command(&ControlCommand::CreateWorkpiece(stock.to_string()), 0).unwrap();
    let origin_nm = origin.map(nm);
    let scale = sim.machine_state().unwrap().actuators[2].steps_per_unit;
    let steps_per_chunk = (0.05 * scale).round() as u64;
    let mut now = boot_time();
    let mut answered = 0;
    for _ in 0..20 {
        let steps = (1..=steps_per_chunk)
            .map(|index| {
                let kind = BenchEventKind::Step { actuator: bench_types::ActuatorId(2), positive: false };
                event(0, 1, now + index * 1_000, kind)
            })
            .collect();
        sim.on_item(PipelineItem::Events(steps));
        now += (steps_per_chunk + 1) * 1_000;
        sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, now)]));
        if !inspect {
            continue;
        }
        let epoch = sim.host_mut().epoch();
        let section = |axis, at_mm: f64, settled| InspectQuery::Section {
            workpiece: "touched".into(),
            epoch,
            origin_nm,
            axis,
            position_nm: nm(at_mm),
            baseline: false,
            settled,
        };
        for query in [
            section(2, 3.9, true),
            section(0, 4.0, false),
            InspectQuery::Baseline { workpiece: "touched".into(), epoch, origin_nm },
            InspectQuery::Trace { after: None, before: None, limit: 4096 },
        ] {
            sim.answer_inspection(query).expect("inspection answers");
            answered += 1;
        }
    }
    sim.flush(&mut sink);
    sim.flush_motion();
    let triggered = sim.machine_state().unwrap().probes[0].triggered;
    let state = sim.save_state().expect("checkpoint");
    Outcome { writes: sink.0, triggered, state, answered }
}

#[test]
fn a_probe_contact_is_the_same_with_inspection_on_and_off() {
    let off = touch(false);
    let on = touch(true);
    assert_eq!(on.answered, 80);
    assert!(off.triggered, "the probe reached the stock 0.5 mm below the tip");
    assert!(off.writes.iter().any(|(_, op)| matches!(op, ReturnOp::SetInput { level: true, .. })));
    assert_eq!(on.triggered, off.triggered);
    assert_eq!(on.writes, off.writes, "input writes and grants to the board");
    assert!(on.state == off.state, "the simulation checkpoint differs");
}
