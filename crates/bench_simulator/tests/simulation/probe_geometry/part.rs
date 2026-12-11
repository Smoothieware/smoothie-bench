//! Part of `probe_geometry`, split out to keep each file readable.
#![allow(clippy::wildcard_imports)] // A child of one logical module: it shares the parent's names.

use super::*;

#[test]
pub(super) fn armed_probe_publishes_a_moving_window_and_retires_it_after_the_delay() {
    let (mut sim, _) = booted(mill());
    let origin = sim.machine_state().unwrap().tool_in_part.translation - DVec3::new(4.0, 4.0, 5.0);
    let stock = serde_json::json!({
        "id": "precision_stock", "name": "Precision stock",
        "shape": { "kind": "box", "size_mm": [8.0, 8.0, 4.0] },
        "origin_in_machine_mm": origin.to_array(), "material": "aluminium_6061", "pitch_mm": 0.1,
        "resolution_mode": "optimized",
    });
    sim.command(&ControlCommand::CreateWorkpiece(stock.to_string()), 0).unwrap();
    let time = boot_time() + 1_000;
    let cycle = |time, feed_um_s| {
        event(0, 1, time, BenchEventKind::ProbeCycle { pin: PinIndex(26), token: 7, feed_um_s })
    };
    let now = std::time::Instant::now;
    let snap = sim.snapshot(now());
    let original = snap.workpiece.unwrap();
    assert!(snap.resolution.unwrap().precision_window.is_none());
    sim.on_item(PipelineItem::Events(vec![cycle(time, Some(5_000))]));
    let mut wall_us = 100_000;
    let mut await_window = |sim: &mut Simulation, after: u64| {
        let deadline = now() + std::time::Duration::from_secs(8);
        loop {
            sim.pace(wall_us);
            wall_us += 10_000;
            let snap = sim.snapshot(now());
            if let Some(window) = snap.resolution.and_then(|resolution| resolution.precision_window) {
                let workpiece = snap.workpiece.unwrap();
                if workpiece.version > after {
                    break (window, workpiece);
                }
            }
            assert!(now() < deadline, "armed probe worker did not commit a new precision window");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    };
    let (first, workpiece) = await_window(&mut sim, original.version);
    assert_eq!((first.level, first.pitch_mm), (-4, 0.00625));
    assert!(first.ray_capacity > 0 && first.ray_capacity <= 8_000_000);
    assert!(first.tile_bytes > 0 && first.tile_bytes <= 100_000_000);
    assert_eq!(workpiece.checksum, original.checksum);
    assert_eq!(workpiece.volume_mm3, original.volume_mm3);

    let time = advance(&mut sim, 0, true, 1.0, time);
    let (moved, _) = await_window(&mut sim, workpiece.version);
    assert_ne!(moved.bounds_min_mm, first.bounds_min_mm);
    sim.on_item(PipelineItem::Events(vec![cycle(time + 1_000, None)]));
    sim.pace(wall_us);
    assert!(sim.snapshot(now()).resolution.unwrap().precision_window.is_some());
    sim.pace(wall_us + 5_000_000);
    let retired = sim.snapshot(now());
    assert!(retired.resolution.unwrap().precision_window.is_none());
    assert_eq!(retired.workpiece.unwrap().volume_mm3, original.volume_mm3);
}

#[test]
pub(super) fn signed_pin_replacement_at_the_same_level_updates_the_committed_bounds() {
    let (mut sim, _) = booted(mill());
    let stock = serde_json::json!({
        "id": "precision_stock", "name": "Precision stock",
        "shape": { "kind": "box", "size_mm": [8.0, 8.0, 35.0] },
        "material": "aluminium_6061", "pitch_mm": 0.1, "resolution_mode": "optimized",
    });
    sim.command(&ControlCommand::CreateWorkpiece(stock.to_string()), 0).unwrap();
    let mut wall_us = 100_000;
    let now = std::time::Instant::now;
    for x in [2.0, 2.2] {
        let min = [x, 2.0, 34.0];
        let max = [x + 0.2, 2.2, 34.2];
        let command =
            ResolutionCommand::Pin { pin_id: "upper".into(), request: PinRequest { min, max, level: -2 } };
        sim.command(&ControlCommand::Resolution(serde_json::to_string(&command).unwrap()), wall_us).unwrap();
        let deadline = now() + std::time::Duration::from_secs(8);
        loop {
            sim.pace(wall_us);
            wall_us += 10_000;
            let resolution = sim.snapshot(now()).resolution.unwrap();
            if resolution.precision_window.as_ref().is_some_and(|window| {
                window.regions.iter().any(|region| region.bounds_min_mm == min && region.bounds_max_mm == max)
            }) {
                assert_eq!(resolution.interests.get("user_pin"), Some(&1));
                assert!(!resolution.interests.contains_key("probe_window"));
                break;
            }
            assert!(now() < deadline, "updated signed pin did not commit");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

/// Spec 05 5.10.3: a contact in the same batch as a cut sees the part from before that cut.
#[test]
pub(super) fn a_probe_beside_the_cutting_edge_sees_the_part_from_before_the_cut_of_the_same_event() {
    let probe_mill = |probe_z: f64| {
        let mut definition = mill();
        for peripheral in &mut definition.peripherals {
            if let PeripheralDefinition::Spindle(spindle) = peripheral {
                spindle.speed_source = SpindleSpeedSource::Fixed { rpm: 1200.0 };
            }
        }
        let link = definition.tree.links.iter_mut().find(|link| link.link_id.as_str() == "z_slide").unwrap();
        let probe_id = definition.probes[0].probe_id.clone();
        link.attachments.push(Attachment::ProbeTip {
            probe_id: probe_id.clone(),
            offset: Transform { translation: [0.0, 0.0, probe_z], ..Default::default() },
        });
        definition.probes[0].attached_to = probe_id;
        definition
    };
    // How far below the cutter tip a probe at -40 mm sits, found by touching with the spindle stopped.
    let (mut sim, _) = booted(probe_mill(-40.0));
    block(&mut sim, 2.0, "aluminium_6061");
    let (mut travelled, mut now) = (0.0, boot_time());
    while !active(&sim) {
        assert!(travelled < 4.0, "the probe never touched");
        now = advance(&mut sim, 2, false, 0.01, now);
        travelled += 0.01;
    }
    let below_tip = 2.0 - travelled;
    // The same probe raised to the cutter tip: only the cut itself stands between it and the part.
    let (mut sim, mut sink) = booted(probe_mill(-40.0 + below_tip));
    block(&mut sim, 0.5, "aluminium_6061");
    sim.on_item(PipelineItem::Events(vec![event(
        0,
        1,
        boot_time() + 1,
        BenchEventKind::PinLevel { pin: PinIndex::from_name("PI4").unwrap(), level: false },
    )]));
    advance(&mut sim, 2, false, 0.8, boot_time() + 5_000_000);
    sim.flush(&mut sink);
    assert!(
        sim.host_mut().workpiece().expect("stock").volume().total_mm3 < 8.0 * 8.0 * 4.0 - 1.0,
        "nothing cut"
    );
    assert!(active(&sim), "the probe looked after the cutter had removed what it touched");
}
