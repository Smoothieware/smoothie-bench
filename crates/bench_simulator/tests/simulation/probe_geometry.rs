//! Normal machine, workpiece and board event paths for non-spherical probes.
#![allow(clippy::float_cmp)] // tests assert exact values of a deterministic computation
use super::*;
use bench_config::definition::{
    Attachment, CollisionShape, PeripheralDefinition, PinRef, ProbeKind, ProbeTip, Shape, SpindleSpeedSource,
    ToolChangeSequence, ToolChangerDefinition, ToolChangerKind, ToolKind, ToolSlot, Transform,
};
use bench_simulator::process_setup::Libraries;
use bench_types::api::ProbePacing;
use bench_types::resolution::{PinRequest, ResolutionCommand};
use bench_types::{ActuatorId, PinIndex, ToolId};
use glam::DVec3;
#[path = "probe_geometry/part.rs"]
mod part;

fn booted(definition: MachineDefinition) -> (Simulation, Recorder) {
    let mut sim = simulation(definition, vec![]);
    sim.attach("board0", 1);
    let mut sink = Recorder::default();
    run(&mut sim, &mut VecDeque::from([PipelineItem::Events(boot(0, 1))]), &mut sink);
    sink.0.clear();
    (sim, sink)
}

fn advance(sim: &mut Simulation, actuator: u8, positive: bool, distance_mm: f64, from: u64) -> u64 {
    let scale = sim.machine_state().unwrap().actuators[usize::from(actuator)].steps_per_unit;
    let steps = (distance_mm * scale).round() as u64;
    let step_events = (1..=steps)
        .map(|index| {
            event(
                0,
                1,
                from + index * 1_000,
                BenchEventKind::Step { actuator: ActuatorId(actuator), positive },
            )
        })
        .collect();
    sim.on_item(PipelineItem::Events(step_events));
    let end = from + (steps + 1) * 1_000;
    sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, end)]));
    end
}

fn active(sim: &Simulation) -> bool {
    sim.machine_state().unwrap().probes[0].triggered
}

fn block(sim: &mut Simulation, clearance_mm: f64, material: &str) {
    let tip = sim.machine_state().unwrap().tool_in_part.translation;
    let stock = serde_json::json!({
        "id": "geometry_stock", "name": "Geometry stock",
        "shape": { "kind": "box", "size_mm": [8.0, 8.0, 4.0] },
        "origin_in_machine_mm": [tip.x - 4.0, tip.y - 4.0, tip.z - 4.0 - clearance_mm],
        "material": material, "pitch_mm": 0.1,
    });
    sim.command(&ControlCommand::CreateWorkpiece(stock.to_string()), 0).unwrap();
}

#[test]
fn a_cutter_in_the_probe_mount_opens_the_input_until_spindle_stop_or_probe_arm() {
    for (fixed_probe, probe_tool) in [(false, false), (true, false), (false, true)] {
        let mut definition = mill();
        let spindle = definition
            .peripherals
            .iter_mut()
            .find_map(|peripheral| match peripheral {
                PeripheralDefinition::Spindle(spindle) => Some(spindle),
                _ => None,
            })
            .unwrap();
        spindle.speed_source = SpindleSpeedSource::Fixed { rpm: 1200.0 };
        if fixed_probe {
            let link =
                definition.tree.links.iter_mut().find(|link| link.link_id.as_str() == "z_slide").unwrap();
            let probe_id = definition.probes[0].probe_id.clone();
            link.attachments.push(Attachment::ProbeTip {
                probe_id: probe_id.clone(),
                offset: Transform { translation: [0.0, 0.0, -40.0], ..Default::default() },
            });
            definition.probes[0].attached_to = probe_id;
        }
        let mut libraries = Libraries::default();
        if probe_tool {
            let mount = &mut definition.tools[0];
            let mut tool = libraries.tools.get(mount.default_tool.as_ref().unwrap()).unwrap().clone();
            tool.id = ToolId::new("test_probe_tip");
            tool.kind = ToolKind::ProbeTip;
            mount.default_tool = Some(tool.id.clone());
            libraries.tools.insert(tool).unwrap();
        }
        let (mut sim, mut sink) = booted(definition);
        sim.host_mut().set_libraries(libraries);
        sim.command(&ControlCommand::SetProbePacing(ProbePacing::Lookahead), 0).unwrap();
        block(&mut sim, 1.05, "aluminium_6061");
        let mut now = advance(&mut sim, 2, false, 0.06, boot_time());
        assert!(active(&sim), "contact with the spindle stopped");
        let set_spindle = |sim: &mut Simulation, time, enabled: bool| {
            sim.on_item(PipelineItem::Events(vec![event(
                0,
                1,
                time,
                BenchEventKind::PinLevel { pin: PinIndex::from_name("PI4").unwrap(), level: !enabled },
            )]));
            assert!(matches!(sim.machine_state().unwrap().peripheral("spindle"),
                Some(bench_machine::PeripheralData::Spindle { on, .. }) if *on == enabled));
        };
        sim.flush(&mut sink);
        sink.0.clear();
        now += 1_000;
        set_spindle(&mut sim, now, true);
        let senses_while_spinning = fixed_probe || probe_tool;
        assert_eq!(active(&sim), senses_while_spinning, "only the occupied mount loses contact");
        sim.flush(&mut sink);
        let wrote_release = sink
            .0
            .iter()
            .any(|(_, op)| matches!(op, ReturnOp::SetInput { pin: PinIndex(26), level: false, .. }));
        assert_eq!(wrote_release, !senses_while_spinning);
        now += 1_000;
        set_spindle(&mut sim, now, false);
        assert!(active(&sim), "spindle stop rechecks the current pose without motion");
        now += 1_000;
        set_spindle(&mut sim, now, true);
        now += 1_000;
        sim.on_item(PipelineItem::Events(vec![event(
            0,
            1,
            now,
            BenchEventKind::ProbeCycle { pin: PinIndex(26), token: 123, feed_um_s: Some(5_000) },
        )]));
        assert!(active(&sim), "an explicit firmware arm observes the current pose");
        sim.on_item(PipelineItem::Events(vec![event(
            0,
            1,
            now + 1_000,
            BenchEventKind::ProbeCycle { pin: PinIndex(26), token: 123, feed_um_s: None },
        )]));
        assert_eq!(active(&sim), senses_while_spinning, "disarming restores the occupied mount's idle level");
    }
}

#[test]
fn point_cylinder_and_directional_probes_drive_the_stock_input() {
    let cases = [
        (ProbeKind::Mechanical, ProbeTip::Point, "aluminium_6061", 0.0, true),
        (
            ProbeKind::Mechanical,
            ProbeTip::Cylinder { radius: 0.35, height: 0.6 },
            "aluminium_6061",
            0.3,
            true,
        ),
        (ProbeKind::Optical { threshold_mm: 0.4 }, ProbeTip::Point, "pla", 0.4, true),
        (ProbeKind::Inductive { threshold_mm: 0.4 }, ProbeTip::Point, "aluminium_6061", 0.4, true),
        (ProbeKind::Inductive { threshold_mm: 0.4 }, ProbeTip::Point, "pla", 0.4, false),
    ];
    for (kind, tip, material, reach, expected) in cases {
        let mut definition = mill();
        definition.probes[0].kind = kind;
        definition.probes[0].tip = tip;
        let (mut sim, mut sink) = booted(definition);
        block(&mut sim, reach + 0.05, material);
        let mut now = advance(&mut sim, 2, false, 0.03, boot_time());
        assert!(!active(&sim), "{kind:?} must remain open before contact");
        now = advance(&mut sim, 2, false, 0.0325, now);
        sim.flush(&mut sink);
        assert_eq!(active(&sim), expected, "{kind:?} on {material}");
        assert_eq!(
            sink.0
                .iter()
                .any(|(_, op)| matches!(op, ReturnOp::SetInput { pin: PinIndex(26), level: true, .. })),
            expected
        );
        if expected {
            let now = advance(&mut sim, 2, true, 0.04, now);
            assert!(active(&sim), "{kind:?} holds through 0.05 mm release clearance");
            advance(&mut sim, 2, true, 0.04, now);
            assert!(
                !active(&sim),
                "{kind:?} on {material} must release after clearance: {:?}",
                sim.snapshot(Instant::now()).warnings
            );
        }
    }
}

fn fixture_definition(kind: ProbeKind, tip: ProbeTip, shape: Shape, conductive: bool) -> MachineDefinition {
    let (base, _) = booted(mill());
    let anchor = base.machine_state().unwrap().tool_in_part.translation;
    let mut definition = mill();
    definition.probes[0].kind = kind;
    definition.probes[0].tip = tip;
    let table = definition.tree.links.iter_mut().find(|link| link.link_id.as_str() == "y_carriage").unwrap();
    let local = anchor + DVec3::new(1.2, 0.0, -100.0);
    table.collision.push(CollisionShape {
        shape,
        offset: Transform { translation: local.to_array(), ..Default::default() },
        conductive,
    });
    definition
}

#[test]
fn a_side_approach_hits_the_rigid_fixture_and_respects_conductivity() {
    for (shape, conductive) in [
        (Shape::Box { size: [1.0, 0.6, 0.8] }, true),
        (Shape::Cylinder { radius: 0.5, height: 1.0 }, true),
        (Shape::Cylinder { radius: 0.5, height: 1.0 }, false),
    ] {
        let def =
            fixture_definition(ProbeKind::Conductive, ProbeTip::Sphere { radius: 0.2 }, shape, conductive);
        let (mut sim, mut sink) = booted(def);
        let now = advance(&mut sim, 0, true, 0.475, boot_time());
        assert!(!active(&sim));
        advance(&mut sim, 0, true, 0.0625, now);
        sim.flush(&mut sink);
        assert_eq!(active(&sim), conductive);
        assert_eq!(sink.inputs(0) != 0, conductive);
    }
}

#[test]
fn the_moving_tool_triggers_a_fixed_setter_without_stock() {
    fixed_setter(None, 0.0);
    fixed_setter(Some(-40.0), 0.0);
    fixed_setter(Some(-35.0), 5.0);
}

fn fixed_setter(gauge_offset_mm: Option<f64>, tip_shift_mm: f64) {
    let (base, _) = booted(mill());
    let anchor = base.machine_state().unwrap().tool_in_part.translation;
    let mut definition = mill();
    definition.probes[0].kind = ProbeKind::ToolSetter;
    definition.probes[0].tool_length_gauge_offset_mm = gauge_offset_mm;
    definition.probes[0].attached_to = "fixed_setter".into();
    definition.probes[0].tip = ProbeTip::Cylinder { radius: 1.0, height: 0.2 };
    let table = definition.tree.links.iter_mut().find(|link| link.link_id.as_str() == "y_carriage").unwrap();
    table.attachments.push(Attachment::Marker {
        name: "fixed_setter".into(),
        offset: Transform {
            translation: (anchor + DVec3::new(0.0, 0.0, -100.18 - tip_shift_mm)).to_array(),
            ..Default::default()
        },
    });
    let (mut sim, mut sink) = booted(definition);
    let now = advance(&mut sim, 2, false, 0.06, boot_time());
    assert!(!active(&sim));
    advance(&mut sim, 2, false, 0.04, now);
    sim.flush(&mut sink);
    assert!(active(&sim));
    assert_eq!(sink.inputs(0), 1);
}

/// Plan 05 PR-21: a tool setter probed after a tool change measures the new tool's length.
#[test]
fn a_tool_setter_probed_after_a_tool_change_measures_the_new_length() {
    let (base, _) = booted(mill());
    let anchor = base.machine_state().unwrap().tool_in_part.translation;
    let mut definition = mill();
    definition.probes[0].kind = ProbeKind::ToolSetter;
    definition.probes[0].tool_length_gauge_offset_mm = Some(-40.0);
    definition.probes[0].attached_to = "fixed_setter".into();
    definition.probes[0].tip = ProbeTip::Cylinder { radius: 1.0, height: 0.2 };
    definition.peripherals.push(PeripheralDefinition::ToolChanger(rack(&definition, "endmill_3mm_2f")));
    let table = definition.tree.links.iter_mut().find(|link| link.link_id.as_str() == "y_carriage").unwrap();
    table.attachments.push(Attachment::Marker {
        name: "fixed_setter".into(),
        offset: Transform {
            translation: (anchor + DVec3::new(0.0, 0.0, -100.18)).to_array(),
            ..Default::default()
        },
    });
    let (mut sim, _) = booted(definition);
    sim.on_item(PipelineItem::Events(vec![event(
        0,
        1,
        boot_time() + 1,
        BenchEventKind::ToolSelected { tool: 1 },
    )]));
    assert_eq!(sim.machine_state().unwrap().active_tool, Some(ToolId::new("endmill_3mm_2f")));
    // The 6 mm cutter would touch after 0.1 mm; the new cutter is 10 mm shorter.
    let now = advance(&mut sim, 2, false, 0.1, boot_time() + 2);
    assert!(!active(&sim));
    advance(&mut sim, 2, false, 10.0, now);
    assert!(active(&sim));
}

#[test]
fn moving_a_tool_the_library_does_not_hold_says_its_length_is_unknown() {
    let mut definition = mill();
    definition.tools.iter_mut().for_each(|mount| mount.default_tool = None);
    let changer = rack(&definition, "no_such_tool");
    definition.peripherals.push(PeripheralDefinition::ToolChanger(changer));
    let (mut sim, mut sink) = booted(definition);
    sim.on_item(PipelineItem::Events(vec![event(
        0,
        1,
        boot_time() + 1,
        BenchEventKind::ToolSelected { tool: 1 },
    )]));
    advance(&mut sim, 0, true, 0.5, boot_time() + 2);
    sim.flush(&mut sink);
    let warnings = sim.snapshot(Instant::now()).warnings;
    assert!(warnings.iter().any(|w| w.code == "ATC_TOOL_LENGTH_UNKNOWN"), "{warnings:?}");
}

fn rack(definition: &MachineDefinition, tool: &str) -> ToolChangerDefinition {
    let spindle = definition
        .peripherals
        .iter()
        .find(|p| matches!(p, PeripheralDefinition::Spindle(_)))
        .expect("spindle")
        .peripheral_id()
        .to_owned();
    ToolChangerDefinition {
        peripheral_id: "atc".to_owned(),
        name: String::new(),
        attached_to: None,
        kind: ToolChangerKind::RackLinear,
        slots: vec![ToolSlot {
            assembly_id: None,
            workshop_item_id: None,
            slot_id: "1".to_owned(),
            position_mm: [0.0; 3],
            tool_id: Some(ToolId::new(tool)),
            occupied: true,
        }],
        drawbar_pin: Some(PinRef::new("PE9")),
        drawbar_motor: None,
        tool_present_input: None,
        spindle,
        sequence_hint: ToolChangeSequence::default(),
        selection: None,
        fork: None,
        slot_tolerance_mm: None,
        release_move_tolerance_mm: None,
        tool_present_timeout_s: None,
    }
}

#[test]
fn probe_deployment_polarity_pretravel_and_crash_limit_follow_motion() {
    let mut definition = mill();
    let probe = &mut definition.probes[0];
    probe.tip = ProbeTip::Point;
    probe.deploy_pin = Some(bench_config::definition::PinRef::new("PA1!"));
    probe.trigger_travel_mm = 0.05;
    probe.overtravel_mm = 0.11;
    let (mut sim, mut sink) = booted(definition);
    block(&mut sim, 0.02, "aluminium_6061");
    let now = advance(&mut sim, 2, false, 0.04, boot_time());
    assert!(!active(&sim), "an undeployed probe must remain open even inside stock");
    sim.on_item(PipelineItem::Events(vec![event(
        0,
        1,
        now + 1,
        BenchEventKind::PinLevel { pin: PinIndex(1), level: false },
    )]));
    assert!(!active(&sim), "deployment while touching still requires pretravel");
    let now = advance(&mut sim, 2, false, 0.0625, now + 1);
    assert!(active(&sim));
    let now = advance(&mut sim, 2, false, 0.075, now);
    assert!(sim.snapshot(Instant::now()).warnings.iter().any(|warning| warning.code == "PROBE_CRASH"));
    sim.on_item(PipelineItem::Events(vec![event(
        0,
        1,
        now + 1,
        BenchEventKind::PinLevel { pin: PinIndex(1), level: true },
    )]));
    sim.flush(&mut sink);
    assert!(!active(&sim));
}

#[test]
fn deploying_inside_stock_does_not_backdate_contact() {
    let mut definition = mill();
    let probe = &mut definition.probes[0];
    probe.tip = ProbeTip::Point;
    probe.deploy_pin = Some(bench_config::definition::PinRef::new("PA1!"));
    let (mut sim, mut sink) = booted(definition);
    block(&mut sim, 0.02, "aluminium_6061");
    let now = advance(&mut sim, 2, false, 0.04, boot_time());
    assert!(!active(&sim));
    let deployed = now + 200;
    sim.on_item(PipelineItem::Events(vec![event(
        0,
        1,
        deployed,
        BenchEventKind::PinLevel { pin: PinIndex(1), level: false },
    )]));
    sim.flush(&mut sink);
    assert!(active(&sim));
    let state = sim.machine_state().unwrap();
    let input = state.inputs.iter().find(|input| input.pin == Some(PinIndex(26))).unwrap();
    assert_eq!(input.written_at, Some(SimTime(deployed)));
}

#[test]
fn a_point_probe_detects_a_wall_thinner_than_one_motor_step() {
    for stock in [false, true] {
        let (base, _) = booted(mill());
        let tip = base.machine_state().unwrap().tool_in_part.translation;
        let mut definition = mill();
        definition.probes[0].tip = ProbeTip::Point;
        if !stock {
            let table =
                definition.tree.links.iter_mut().find(|link| link.link_id.as_str() == "y_carriage").unwrap();
            table.collision.push(CollisionShape {
                shape: Shape::Box { size: [0.0001, 0.6, 0.8] },
                offset: Transform {
                    translation: (tip + DVec3::new(0.0006, 0.0, -100.0)).to_array(),
                    ..Default::default()
                },
                conductive: false,
            });
        }
        let (mut sim, mut sink) = booted(definition);
        if stock {
            // Leave room for the oracle's f32 interval endpoints at the 0.0001 mm minimum width.
            let workpiece = serde_json::json!({
                "id": "thin", "name": "Thin stock",
                "shape": { "kind": "box", "size_mm": [0.0002, 1.0, 1.0] },
                "origin_in_machine_mm": [tip.x + 0.00055, tip.y - 0.5, tip.z - 0.5],
                "material": "aluminium_6061", "pitch_mm": 0.1,
            });
            sim.command(&ControlCommand::CreateWorkpiece(workpiece.to_string()), 0).unwrap();
        }
        assert!(!active(&sim));
        advance(&mut sim, 0, true, 0.00125, boot_time());
        sim.flush(&mut sink);
        assert!(active(&sim), "the open endpoints straddle the thin wall (stock: {stock})");
        assert_eq!(sink.inputs(0), 1);
        let tool = sim.machine_state().unwrap().tool_in_part.translation;
        assert!((tool.x - tip.x - 0.00125).abs() < 1e-9, "the probe has already crossed the wall");
    }
}

#[test]
fn a_completed_swept_pulse_obeys_debounce() {
    for debounce_us in [0, 10_000] {
        let mut definition = fixture_definition(
            ProbeKind::Mechanical,
            ProbeTip::Point,
            Shape::Box { size: [0.0001, 1.0, 1.0] },
            false,
        );
        definition.probes[0].debounce_us = debounce_us;
        let mut events = boot(0, 1);
        for item in &mut events {
            if let BenchEventKind::ActuatorDeclared(declared) = &mut item.kind {
                if declared.actuator == ActuatorId(0) {
                    declared.steps_per_mm = 0.5;
                }
            }
        }
        let mut sim = simulation(definition, vec![]);
        sim.attach("board0", 1);
        let mut sink = Recorder::default();
        run(&mut sim, &mut VecDeque::from([PipelineItem::Events(events)]), &mut sink);
        sink.0.clear();
        assert!(!active(&sim));
        advance(&mut sim, 0, true, 2.0, boot_time());
        sim.flush(&mut sink);
        assert!(!active(&sim), "both edges occurred within the segment");
        let levels: Vec<_> = sink
            .0
            .iter()
            .filter_map(|(_, op)| match op {
                ReturnOp::SetInput { pin: PinIndex(26), level, .. } => Some(*level),
                _ => None,
            })
            .collect();
        let expected: &[bool] = if debounce_us == 0 { &[true, false] } else { &[] };
        assert_eq!(levels, expected);
    }
}

#[test]
fn a_substep_hysteresis_gap_retriggers_in_the_same_step() {
    let (base, _) = booted(mill());
    let anchor = base.machine_state().unwrap().tool_in_part.translation;
    let gap_start = 1.234_356;
    let gap_end = gap_start + 0.0002;
    for debounce_us in [0, 10] {
        let mut definition = mill();
        definition.probes[0].tip = ProbeTip::Point;
        definition.probes[0].debounce_us = debounce_us;
        let table =
            definition.tree.links.iter_mut().find(|link| link.link_id.as_str() == "y_carriage").unwrap();
        for (lo, hi) in [(-0.6, gap_start - 0.05), (gap_end + 0.05, 2.6)] {
            table.collision.push(CollisionShape {
                shape: Shape::Box { size: [hi - lo, 1.0, 1.0] },
                offset: Transform {
                    translation: (anchor + DVec3::new((lo + hi) * 0.5, 0.0, -100.0)).to_array(),
                    ..Default::default()
                },
                conductive: false,
            });
        }
        let mut events = boot(0, 1);
        for item in &mut events {
            if let BenchEventKind::ActuatorDeclared(declared) = &mut item.kind {
                if declared.actuator == ActuatorId(0) {
                    declared.steps_per_mm = 0.5;
                }
            }
        }
        let mut sim = simulation(definition, vec![]);
        sim.attach("board0", 1);
        let mut sink = Recorder::default();
        run(&mut sim, &mut VecDeque::from([PipelineItem::Events(events)]), &mut sink);
        let start = boot_time() + 10_000;
        sim.on_item(PipelineItem::Events(vec![pace_report(0, 1, start)]));
        assert!(active(&sim));
        sink.0.clear();
        let step =
            event(0, 1, start + 1_000, BenchEventKind::Step { actuator: ActuatorId(0), positive: true });
        sim.on_item(PipelineItem::Events(vec![step]));
        sim.flush(&mut sink);
        if debounce_us == 0 {
            assert!(active(&sim));
            let levels: Vec<_> = sink
                .0
                .iter()
                .filter_map(|(_, op)| match op {
                    ReturnOp::SetInput { pin: PinIndex(26), level, at_us, .. } => Some((*level, *at_us)),
                    _ => None,
                })
                .collect();
            assert_eq!(
                levels,
                vec![
                    (false, start + (500.0 * gap_start).ceil() as u64),
                    (true, start + (500.0 * (gap_end + 0.05)).ceil() as u64),
                ]
            );
        } else {
            assert!(active(&sim));
            assert_eq!(sink.inputs(0), 0);
        }
    }
}
