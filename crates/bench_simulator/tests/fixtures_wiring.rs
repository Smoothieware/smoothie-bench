//! A vise in the machine definition reaches the milling process in the frame of the segments, with and without a
//! workpiece origin, and survives a process rebuild.
use bench_config::definition::{Shape, Transform, WorkholdingDefinition, WorkholdingKind};
use bench_config::{machine_template, MachineDefinition};
use bench_machine::{Machine, SegmentKind, ToolMotionSegment};
use bench_simulator::process_setup;
use bench_simulator::workpiece_host::WorkpieceHost;
use bench_types::{Isometry3, NullLogger, SimTime, ToolId};
use glam::{DQuat, DVec3};
use std::sync::Arc;

fn with_vise() -> MachineDefinition {
    let mut def = machine_template("mill_3axis_300").unwrap().definition().unwrap();
    let mut vise: WorkholdingDefinition = def.workholding[0].clone();
    vise.workholding_id = "vise".into();
    vise.kind = WorkholdingKind::Vise;
    vise.footprint = Shape::Box { size: [40.0, 40.0, 40.0] };
    vise.mount_offset = Transform::default();
    def.workholding.push(vise);
    def
}

fn segment(from: DVec3, to: DVec3) -> ToolMotionSegment {
    let at = |p: DVec3| Isometry3 { rotation: DQuat::IDENTITY, translation: p };
    ToolMotionSegment {
        id: 1,
        t0: SimTime(0),
        t1: SimTime(1_000_000),
        from: at(from),
        to: at(to),
        from_machine: at(from),
        to_machine: at(to),
        kind: SegmentKind::Feed,
        tool: Some(ToolId::new("endmill_6mm_2f")),
        assembly_id: None,
        spindle_rpm: 10_000.0,
        spindle_target_rpm: 10_000.0,
        spindle_turns: [0.0; 2],
        spindle_command_time: SimTime(0),
        spindle_counterclockwise: false,
        extruder_rate_mm_s: empty(),
        laser_power: 0.0,
        pen_down: None,
        extruder_delta_mm: empty(),
        hotend_c: empty(),
        bed_c: None,
        max_deviation_mm: 0.0,
    }
}

fn empty<T: Default>() -> T {
    T::default()
}

#[test]
fn a_vise_collision_is_found_in_the_part_frame_with_and_without_a_workpiece_origin() {
    let def = with_vise();
    let machine = Machine::new(Arc::new(def.clone()), &[], Arc::new(NullLogger)).unwrap();
    let (boxes, table) = process_setup::fixtures(&def, machine.tree());
    assert!(table);
    // The part frame is the table's mount offset, 100 mm below the carriage the vise is centred on.
    assert_eq!(boxes.len(), 1);
    assert!((boxes[0].min - DVec3::new(-20.0, -20.0, 80.0)).length() < 1e-9, "{:?}", boxes[0]);
    assert!((boxes[0].max - DVec3::new(20.0, 20.0, 120.0)).length() < 1e-9, "{:?}", boxes[0]);
    for origin in [None, Some([0.0; 3]), Some([30.0, -10.0, 0.0])] {
        let mut host = WorkpieceHost::default();
        host.set_fixtures((boxes.clone(), table));
        if let Some(origin) = origin {
            let stock = serde_json::json!({
                "id": "stock", "name": "Stock", "shape": { "kind": "box", "size_mm": [10.0, 10.0, 5.0] },
                "origin_in_machine_mm": origin, "material": "aluminium_6061", "pitch_mm": 0.2,
            });
            host.create(&stock.to_string()).expect("stock");
        }
        let hits = |host: &mut WorkpieceHost, to_x: f64| {
            let s = segment(DVec3::new(50.0, 0.0, 100.0), DVec3::new(to_x, 0.0, 100.0));
            host.on_segment(&s).0.iter().any(|w| w.code == "MILL_TABLE_COLLISION")
        };
        assert!(!hits(&mut host, 23.5), "0.5 mm clear of the vise, origin {origin:?}");
        assert!(hits(&mut host, 22.5), "0.5 mm into the vise, origin {origin:?}");
        // A rebuild of the processes keeps the fixtures.
        host.set_tool_axis([0.0, 0.0, 1.0]);
        assert!(hits(&mut host, 22.5), "after a rebuild, origin {origin:?}");
    }
}
