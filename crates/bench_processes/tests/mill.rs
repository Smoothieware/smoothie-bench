//! Milling process (spec 05 5.4): segments become sweeps, the spindle gates cutting, warnings follow 5.4.7.
use bench_machine::{SegmentKind, ToolMotionSegment};
use bench_processes::warnings::{self, MILL_CODES};
use bench_processes::{Dispatcher, MillParams, MillProcess, ToolLibrary, ToolShape};
use bench_types::{Isometry3, SimTime, ToolId};
use bench_workpiece::ops::{InitialShape, WorkpieceConfig};
use bench_workpiece::types::MaterialId;
use bench_workpiece::TriDexelWorkpiece;
use glam::{DQuat, DVec3};

fn block() -> TriDexelWorkpiece {
    let cfg = WorkpieceConfig::new(
        "mill",
        DVec3::ZERO,
        DVec3::new(40.0, 40.0, 20.0),
        0.1,
        InitialShape::Block { material: MaterialId(1) },
    );
    TriDexelWorkpiece::create(cfg, 1).expect("workpiece")
}

fn at(p: DVec3) -> Isometry3 {
    Isometry3 { rotation: DQuat::IDENTITY, translation: p }
}

struct Run {
    next_id: u64,
    time_us: u64,
}

impl Run {
    fn segment(
        &mut self,
        from: DVec3,
        to: DVec3,
        rpm: f32,
        tool: Option<&str>,
        kind: SegmentKind,
        micros: u64,
    ) -> ToolMotionSegment {
        let t0 = SimTime(self.time_us);
        self.time_us += micros;
        self.next_id += 1;
        ToolMotionSegment {
            id: self.next_id,
            t0,
            t1: SimTime(self.time_us),
            from: at(from),
            to: at(to),
            from_machine: at(from),
            to_machine: at(to),
            kind,
            tool: tool.map(ToolId::new),
            assembly_id: None,
            spindle_rpm: rpm,
            spindle_target_rpm: rpm,
            spindle_turns: [0.0; 2],
            spindle_command_time: t0,
            spindle_counterclockwise: false,
            extruder_rate_mm_s: smallvec_none(),
            laser_power: 0.0,
            pen_down: None,
            extruder_delta_mm: smallvec_none(),
            hotend_c: smallvec_none(),
            bed_c: None,
            max_deviation_mm: 0.0,
        }
    }
}

fn smallvec_none<T: Default>() -> T {
    T::default()
}

fn mill(spin_up_s: f64) -> Dispatcher {
    let mut d = Dispatcher::default();
    let params = MillParams { spindle_spin_up_s: spin_up_s, ..MillParams::default() };
    d.add(Box::new(MillProcess::new(ToolLibrary::builtin(), params)));
    d
}

fn codes(w: &[bench_types::Warning]) -> Vec<String> {
    w.iter().map(|w| w.code.clone()).collect()
}

#[test]
fn builtin_library_parses_and_maps_every_cutter_to_a_valid_profile() {
    let lib = ToolLibrary::builtin();
    assert!(lib.len() >= 7, "{}", lib.len());
    let endmill = lib.get(&ToolId::new("endmill_6mm_2f")).expect("default tool of mill_3axis_300");
    assert!((endmill.diameter_mm - 6.0).abs() < 1e-9);
    for tool in lib.iter().filter(|t| t.is_cutter()) {
        let profile = tool.profile(0.005).expect("cutter");
        profile.validate().expect("valid profile");
        assert!(
            (profile.max_radius_mm - tool.diameter_mm / 2.0).abs() < 1e-6 || tool.shank_diameter_mm.is_some(),
            "{}",
            tool.id.as_str()
        );
    }
    assert!(ToolLibrary::parse("[[tool]]\nid = \"x\"\nkind = \"endmill\"\ndiameter_mm = 0\nlength_mm = 1\n")
        .is_err());
    assert!(MILL_CODES.iter().all(|c| c.code.starts_with("MILL_")));
}

#[test]
fn a_slot_at_speed_removes_the_swept_volume() {
    // On the lattice (y 20.0: the slot walls fall on lattice rays, which the half-open lateral rule assigns to
    // one side only, spec 04 4.8) and off it (y 20.05).
    for y in [20.0, 20.05] {
        let mut wp = block();
        let mut d = mill(0.0);
        let mut run = Run { next_id: 0, time_us: 0 };
        let (a, b, c) = (DVec3::new(10.0, y, 25.0), DVec3::new(10.0, y, 18.0), DVec3::new(30.0, y, 18.0));
        let before = wp.volume().total_mm3;
        let mut removed = 0.0;
        for seg in [
            run.segment(a, b, 24_000.0, Some("endmill_6mm_2f"), SegmentKind::Feed, 2_000_000),
            run.segment(b, c, 24_000.0, Some("endmill_6mm_2f"), SegmentKind::Feed, 2_000_000),
        ] {
            let result = d.on_segment(&seg, Some(&mut wp));
            removed += result.reports.iter().map(|r| r.removed_volume_mm3).sum::<f64>();
            assert!(!codes(&result.warnings).contains(&warnings::MILL_NO_TOOL.to_owned()));
        }
        // Plunge 2 mm deep (a 6 mm disc) plus a 20 mm slot 6 mm wide, 2 mm deep.
        let expected = std::f64::consts::PI * 9.0 * 2.0 + 20.0 * 6.0 * 2.0;
        let measured = before - wp.volume().total_mm3;
        assert!(
            (measured - expected).abs() / expected < 0.01,
            "y {y}: measured {measured}, expected {expected}"
        );
        assert!((removed - measured).abs() < 1e-6);
        let stats = d.stats_json();
        assert!(stats["mill"]["removed_mm3"].as_f64().unwrap_or(0.0) > 0.0, "{stats}");
    }
}

#[test]
fn a_radial_cut_keeps_its_tip_when_the_centreline_is_outside_stock() {
    let mut wp = block();
    let mut dispatcher = mill(0.0);
    let mut run = Run { next_id: 0, time_us: 0 };
    let start = DVec3::new(-1.0, 10.0, 18.0);
    let end = DVec3::new(-1.0, 30.0, 18.0);
    assert!(wp.material_at_exact(end).ok().flatten().is_none());
    let cut = run.segment(start, end, 24_000.0, Some("endmill_6mm_2f"), SegmentKind::Feed, 2_000_000);
    dispatcher.on_segment(&cut, Some(&mut wp));
    let (_, reading) = dispatcher.milling_readings().next().unwrap();
    assert!(reading.removed_mm3 > 0.0);
    assert_eq!(reading.tip_part_mm, Some(end.to_array()));

    let air = run.segment(
        end,
        end - 20.0 * DVec3::X,
        24_000.0,
        Some("endmill_6mm_2f"),
        SegmentKind::Feed,
        2_000_000,
    );
    dispatcher.on_segment(&air, Some(&mut wp));
    let (_, later) = dispatcher.milling_readings().next().unwrap();
    assert_eq!(later.removed_mm3.to_bits(), reading.removed_mm3.to_bits());
    assert_eq!(later.tip_part_mm, reading.tip_part_mm);
}

#[test]
fn spindle_off_in_material_does_not_cut_and_warns_once() {
    let mut wp = block();
    let mut d = mill(0.0);
    let mut run = Run { next_id: 0, time_us: 0 };
    let checksum = wp.checksum();
    let first = d.on_segment(
        &run.segment(
            DVec3::new(5.0, 5.0, 25.0),
            DVec3::new(5.0, 5.0, 18.0),
            0.0,
            Some("endmill_6mm_2f"),
            SegmentKind::Rapid,
            100_000,
        ),
        Some(&mut wp),
    );
    let second = d.on_segment(
        &run.segment(
            DVec3::new(5.0, 5.0, 18.0),
            DVec3::new(15.0, 5.0, 18.0),
            0.0,
            Some("endmill_6mm_2f"),
            SegmentKind::Rapid,
            100_000,
        ),
        Some(&mut wp),
    );
    assert_eq!(wp.checksum(), checksum, "no edit with the spindle off");
    assert_eq!(codes(&first.warnings), vec![warnings::MILL_CUT_WITHOUT_SPINDLE.to_owned()]);
    assert!(second.warnings.is_empty(), "latched: {:?}", second.warnings);
    let air = d.on_segment(
        &run.segment(
            DVec3::new(5.0, 5.0, 30.0),
            DVec3::new(35.0, 35.0, 30.0),
            0.0,
            Some("endmill_6mm_2f"),
            SegmentKind::Rapid,
            100_000,
        ),
        Some(&mut wp),
    );
    assert!(air.warnings.is_empty());
}

#[test]
fn cutting_before_spin_up_is_a_collision_check_only() {
    let mut wp = block();
    let mut d = mill(2.0);
    let mut run = Run { next_id: 0, time_us: 0 };
    let checksum = wp.checksum();
    let early = d.on_segment(
        &run.segment(
            DVec3::new(5.0, 5.0, 25.0),
            DVec3::new(5.0, 5.0, 19.0),
            24_000.0,
            Some("endmill_6mm_2f"),
            SegmentKind::Feed,
            500_000,
        ),
        Some(&mut wp),
    );
    assert_eq!(wp.checksum(), checksum);
    assert_eq!(codes(&early.warnings), vec![warnings::MILL_SPINDLE_NOT_AT_SPEED.to_owned()]);
    run.time_us += 2_000_000;
    let later = d.on_segment(
        &run.segment(
            DVec3::new(5.0, 5.0, 25.0),
            DVec3::new(5.0, 5.0, 19.0),
            24_000.0,
            Some("endmill_6mm_2f"),
            SegmentKind::Feed,
            500_000,
        ),
        Some(&mut wp),
    );
    assert!(later.reports.iter().any(|r| r.removed_volume_mm3 > 0.0));
}

/// Regression (M3 face/pocket fixture): the ramp starts at the spindle command, not at the next motion, and a
/// segment speed that follows the machine model's own lag must not restart it on every segment.
#[test]
fn spin_up_is_timed_from_the_command_and_ignores_the_lagged_segment_speed() {
    let mut wp = block();
    let mut d = mill(2.0);
    // Commanded at 0 s; the dwell lets 3 s pass with no segment.
    let mut run = Run { next_id: 0, time_us: 3_000_000 };
    let checksum = wp.checksum();
    for (i, lagged) in [15_000.0_f32, 20_000.0, 23_000.0].into_iter().enumerate() {
        let x = 5.0 + 3.0 * f64::from(u8::try_from(i).unwrap());
        let mut seg = run.segment(
            DVec3::new(x, 5.0, 19.0),
            DVec3::new(x + 3.0, 5.0, 19.0),
            lagged,
            Some("endmill_6mm_2f"),
            SegmentKind::Feed,
            200_000,
        );
        seg.spindle_target_rpm = 24_000.0;
        seg.spindle_command_time = SimTime(0);
        let result = d.on_segment(&seg, Some(&mut wp));
        assert!(
            !codes(&result.warnings).contains(&warnings::MILL_SPINDLE_NOT_AT_SPEED.to_owned()),
            "segment {i}: {:?}",
            result.warnings
        );
        assert!(result.reports.iter().any(|r| r.removed_volume_mm3 > 0.0), "segment {i} cuts");
    }
    assert_ne!(wp.checksum(), checksum);
}

#[test]
fn unknown_tool_with_the_spindle_on_warns_no_tool() {
    let mut wp = block();
    let mut d = mill(0.0);
    let mut run = Run { next_id: 0, time_us: 0 };
    let r = d.on_segment(
        &run.segment(
            DVec3::new(5.0, 5.0, 25.0),
            DVec3::new(5.0, 5.0, 19.0),
            24_000.0,
            Some("no_such_tool"),
            SegmentKind::Feed,
            500_000,
        ),
        Some(&mut wp),
    );
    assert_eq!(codes(&r.warnings), vec![warnings::MILL_NO_TOOL.to_owned()]);
    assert!(r.reports.is_empty());
}

#[test]
fn deep_cut_past_the_flutes_and_air_cutting_warn() {
    let mut wp = block();
    let mut d = mill(0.0);
    let mut run = Run { next_id: 0, time_us: 0 };
    // 3 mm drill has 25 mm flutes; the 3 mm end mill has 12 mm: plunge 15 mm.
    let deep = d.on_segment(
        &run.segment(
            DVec3::new(20.0, 20.0, 21.0),
            DVec3::new(20.0, 20.0, 5.0),
            24_000.0,
            Some("endmill_3mm_2f"),
            SegmentKind::Feed,
            4_000_000,
        ),
        Some(&mut wp),
    );
    assert!(
        codes(&deep.warnings).contains(&warnings::MILL_DEPTH_EXCEEDS_FLUTE.to_owned()),
        "{:?}",
        deep.warnings
    );
    let mut seen = Vec::new();
    for _ in 0..4 {
        let r = d.on_segment(
            &run.segment(
                DVec3::new(5.0, 5.0, 30.0),
                DVec3::new(35.0, 5.0, 30.0),
                24_000.0,
                Some("endmill_6mm_2f"),
                SegmentKind::Feed,
                1_000_000,
            ),
            Some(&mut wp),
        );
        seen.extend(codes(&r.warnings));
    }
    assert_eq!(seen.iter().filter(|c| *c == warnings::MILL_AIR_CUTTING).count(), 1, "{seen:?}");
}

#[test]
fn turning_leaves_a_concentric_core_and_respects_the_spindle_and_jaws() {
    let mut wp = block();
    let mut d = mill(0.0);
    d.set_part_origin(DVec3::new(-20.0, -20.0, 0.0));
    let mut run = Run { next_id: 0, time_us: 0 };
    let a = DVec3::new(30.0, 20.0, 20.0);
    let b = DVec3::new(30.0, 20.0, 15.0);
    let before = wp.volume().total_mm3;
    for (rpm, end, code) in [(0.0, b, warnings::MILL_CUT_WITHOUT_SPINDLE),
        (600.0, b - 2.0 * DVec3::Z, warnings::MILL_TABLE_COLLISION)] {
        let seg = run.segment(a, end, rpm, Some("turn_right"), SegmentKind::Feed, 500_000);
        let result = d.on_segment(&seg, Some(&mut wp));
        assert!(codes(&result.warnings).contains(&code.to_owned()));
        assert!((before - wp.volume().total_mm3).abs() < 1e-6);
    }
    let seg = run.segment(a, b, 600.0, Some("turn_right"), SegmentKind::Feed, 500_000);
    let result = d.on_segment(&seg, Some(&mut wp));
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    let removed = before - wp.volume().total_mm3;
    let expected = 5.4 * (1600.0 - std::f64::consts::PI * 100.0);
    assert!((removed - expected).abs() < expected * 0.02, "{removed} versus {expected}");
}

#[test]
fn thread_lead_tracks_two_revolutions_and_preserves_the_core() {
    let mut wp = block();
    let mut d = mill(0.0);
    d.set_part_origin(DVec3::new(-20.0, -20.0, 0.0));
    let mut run = Run { next_id: 0, time_us: 0 };
    let mut pass = run.segment(DVec3::new(20., 25., 19.), DVec3::new(20., 25., 16.),
        600., Some("turn_thread"), SegmentKind::Feed, 200_000);
    pass.spindle_turns = [0., 2.];
    let result = d.on_segment(&pass, Some(&mut wp));
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    for (y, z, cut) in [(26., 19., true), (26., 18.25, false), (14., 18.25, true),
                         (26., 17.5, true), (26., 16., true), (24., 17.5, false)] {
        assert_eq!(wp.material_at_exact(DVec3::new(20., y, z)).unwrap().is_none(), cut, "{y} {z}");
    }
}

#[test]
fn a_live_centre_protects_the_tailstock_end_of_the_bar() {
    let mut wp = block();
    let mut d = mill(0.);
    d.set_part_origin(DVec3::new(-20., -20., 0.));
    d.set_fixtures(&[bench_processes::mill::holder::FixtureBox {
        id: "lathe:rotary_holding_live_centre".into(),
        min: DVec3::new(12., 12., 18.), max: DVec3::new(28., 28., 32.),
    }]);
    let mut run = Run { next_id: 0, time_us: 0 };
    let pass = run.segment(DVec3::new(20., 30., 19.), DVec3::new(20., 22., 19.),
        600., Some("turn_right"), SegmentKind::Feed, 200_000);
    let result = d.on_segment(&pass, Some(&mut wp));
    assert_eq!(result.collisions[0].body, "live centre");
    assert!(result.reports.is_empty());
}

#[test]
fn every_shop_turning_tool_removes_material_in_its_working_direction() {
    for tool in ["turn_right", "turn_left", "turn_neutral", "turn_hss", "turn_holder",
        "turn_ccmt", "turn_dcmt", "turn_vcmt", "turn_groove", "turn_part",
        "turn_centre", "turn_bore", "turn_thread", "turn_knurl"] {
        let mut wp = block();
        let mut d = mill(0.);
        d.set_part_origin(DVec3::new(-20., -20., 0.));
        let mut run = Run { next_id: 0, time_us: 0 };
        let radius = match tool {
            "turn_centre" => 0.,
            "turn_bore" => 3.,
            _ => 18.,
        };
        let a = DVec3::new(20., 20. + radius, 19.5);
        let b = a - DVec3::Z;
        let mut pass = run.segment(a, b, 600., Some(tool), SegmentKind::Feed, 10_000);
        pass.spindle_turns = [0., 0.1];
        let before = wp.volume().total_mm3;
        let result = d.on_segment(&pass, Some(&mut wp));
        assert!(result.collisions.is_empty(), "{tool}");
        assert!(wp.volume().total_mm3 < before, "{tool}");
        let intact = if radius < 5. { 25. } else { 20. };
        assert!(wp.material_at_exact(DVec3::new(20., intact, 19.)).unwrap().is_some(), "{tool}");
    }
}

#[test]
fn identical_cutters_keep_their_own_wear_after_a_checkpoint() {
    let mut stock = block();
    let mut dispatcher = mill(0.0);
    let mut run = Run { next_id: 0, time_us: 0 };
    let mut expected = std::collections::BTreeMap::new();
    for (x, item) in [(10.0, "a"), (20.0, "b"), (30.0, "a")] {
        let mut segment = run.segment(
            DVec3::new(x, 20.0, 25.0),
            DVec3::new(x, 20.0, 18.0),
            24_000.0,
            Some("endmill_6mm_2f"),
            SegmentKind::Feed,
            2_000_000,
        );
        segment.assembly_id = Some(format!("assembly:{item}"));
        let result = dispatcher.on_segment(&segment, Some(&mut stock));
        let removed = result.reports.iter().map(|r| r.removed_volume_mm3).sum::<f64>();
        assert!(removed > 0.0);
        *expected.entry(format!("endmill_6mm_2f:assembly:{item}")).or_insert(0.0) += removed;
        let checkpoint = dispatcher.save_state().unwrap();
        dispatcher = mill(0.0);
        assert!(dispatcher.load_state(&checkpoint));
        let used = dispatcher.consumables();
        assert_eq!(used.len(), expected.len());
        for cutter in used {
            assert!((cutter.used - expected[&cutter.id]).abs() < 1e-6);
        }
    }
}
