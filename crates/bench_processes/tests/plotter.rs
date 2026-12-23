//! Plotter process behaviour (plan 05 PR-14) on a real tri-dexel workpiece used as the sheet.
use bench_machine::{SegmentKind, ToolMotionSegment};
use bench_processes::{Dispatcher, PlotProcess, ToolLibrary};
use bench_types::{Isometry3, SimTime, ToolId};
use bench_workpiece::materials::MaterialTable;
use bench_workpiece::ops::{InitialShape, WorkpieceConfig};
use bench_workpiece::TriDexelWorkpiece;
use glam::{DQuat, DVec3};

fn sheet() -> TriDexelWorkpiece {
    let id = MaterialTable::builtin().by_name("plywood").expect("built-in material").id;
    let config = WorkpieceConfig::new(
        "sheet",
        DVec3::ZERO,
        DVec3::new(50.0, 50.0, 1.0),
        0.5,
        InitialShape::Block { material: id },
    );
    TriDexelWorkpiece::create(config, 1).expect("workpiece")
}

fn plotter() -> Dispatcher {
    let mut dispatcher = Dispatcher::default();
    dispatcher.add(Box::new(PlotProcess::new(ToolLibrary::builtin())));
    dispatcher
}

fn segment(id: u64, pen: &str, from: [f64; 3], to: [f64; 3], seconds: f64) -> ToolMotionSegment {
    let at = |p: [f64; 3]| Isometry3 { rotation: DQuat::IDENTITY, translation: DVec3::from_array(p) };
    let (t0, t1) = (id * 100_000_000, id * 100_000_000 + (seconds * 1e6) as u64);
    ToolMotionSegment {
        id,
        t0: SimTime(t0),
        t1: SimTime(t1),
        from: at(from),
        to: at(to),
        from_machine: at(from),
        to_machine: at(to),
        kind: SegmentKind::Rapid,
        tool: Some(ToolId::new(pen)),
        assembly_id: None,
        spindle_rpm: 0.0,
        spindle_target_rpm: 0.0,
        spindle_turns: [0.0; 2],
        spindle_command_time: SimTime(t0),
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

/// A plunge, an L, a lift and travel, then one line with the second pen.
fn draw(dispatcher: &mut Dispatcher, sheet: &mut TriDexelWorkpiece) -> Vec<String> {
    let black = "pen_black_05";
    let moves = [
        segment(1, black, [5.0, 5.0, 4.0], [5.0, 5.0, 1.0], 1.0),
        segment(2, black, [5.0, 5.0, 1.0], [25.0, 5.0, 1.0], 1.0),
        segment(3, black, [25.0, 5.0, 1.0], [25.0, 25.0, 1.0], 1.0),
        segment(4, black, [25.0, 25.0, 1.0], [25.0, 25.0, 4.0], 1.0),
        segment(5, black, [25.0, 25.0, 4.0], [10.0, 30.0, 4.0], 1.0),
        segment(6, "pen_red_05", [10.0, 30.0, 1.0], [30.0, 30.0, 1.0], 1.0),
        segment(7, "pen_red_05", [30.0, 30.0, 1.0], [60.0, 30.0, 1.0], 0.1),
    ];
    moves.iter().flat_map(|m| dispatcher.on_segment(m, Some(&mut *sheet)).warnings).map(|w| w.code).collect()
}

#[test]
fn strokes_pens_and_warnings() {
    let (mut dispatcher, mut sheet) = (plotter(), sheet());
    let codes = draw(&mut dispatcher, &mut sheet);
    assert_eq!(codes, ["PLOT_OFF_SHEET", "PLOT_PEN_DOWN_RAPID", "PLOT_PAPER_TEAR"]);
    let strokes: Vec<_> = sheet.layers().plotter.sheets[&0].all_strokes().collect();
    assert_eq!(strokes.len(), 2);
    assert_eq!(strokes[0].points.len(), 3, "the corner is kept, the plunge is one point");
    assert_eq!(strokes[1].points.len(), 2);
    assert_ne!(strokes[0].pen.color_srgb, strokes[1].pen.color_srgb);
    let svg = String::from_utf8(bench_workpiece::export::encode_plotter_svg(&sheet, 0)).expect("text");
    assert_eq!(svg.matches("<polyline").count(), 2);
    assert!(svg.contains("points=\"5.000,45.000 25.000,45.000 25.000,25.000\""), "{svg}");
    let json = String::from_utf8(bench_workpiece::export::encode_plotter_json(&sheet, 0)).expect("text");
    assert_eq!(json.matches("\"pen_id\"").count(), 2);
    assert!((sheet.top_exact(15.0, 5.0).expect("query").expect("material").0 - 1.0).abs() < 1e-3);
}

#[test]
fn collinear_moves_simplify_and_replay_is_identical() {
    let run = || {
        let (mut dispatcher, mut sheet) = (plotter(), sheet());
        for i in 0..40_u32 {
            let x = |i: u32| 5.0 + f64::from(i) * 0.5;
            let step =
                segment(u64::from(i) + 1, "pen_black_05", [x(i), 10.0, 1.0], [x(i + 1), 10.0, 1.0], 0.1);
            dispatcher.on_segment(&step, Some(&mut sheet));
        }
        sheet.layers().plotter.clone()
    };
    let first = run();
    let points = first.sheets[&0].all_strokes().map(|s| s.points.len()).sum::<usize>();
    assert!(points <= 41);
    assert_eq!(first, run());
}

#[test]
fn a_pen_with_limited_ink_stops_drawing() {
    let mut library = ToolLibrary::builtin();
    let mut pen = library.get(&ToolId::new("pen_black_05")).expect("built-in pen").clone();
    pen.id = ToolId::new("short_pen");
    pen.ink_capacity_mm2 = Some(4.0);
    library.insert(pen).expect("custom pen");
    let mut dispatcher = Dispatcher::default();
    dispatcher.add(Box::new(PlotProcess::new(library)));
    let mut sheet = sheet();
    let mut codes = Vec::new();
    // 10 mm of a 0.5 mm line uses 5 mm², past the 4 mm² capacity; later lines stay blank.
    for (id, y) in [(1_u64, 5.0), (2, 10.0), (3, 15.0)] {
        let line = segment(id, "short_pen", [5.0, y, 1.0], [15.0, y, 1.0], 1.0);
        codes.extend(dispatcher.on_segment(&line, Some(&mut sheet)).warnings.into_iter().map(|w| w.code));
    }
    assert_eq!(codes, ["PLOT_PEN_DRY"]);
    assert_eq!(sheet.layers().plotter.sheets[&0].all_strokes().count(), 1);
}

#[test]
fn a_pen_actuator_overrides_the_height() {
    let (mut dispatcher, mut sheet) = (plotter(), sheet());
    let black = "pen_black_05";
    let mut lifted = segment(1, black, [5.0, 5.0, 1.0], [25.0, 5.0, 1.0], 1.0);
    lifted.pen_down = Some(false);
    let mut lowered = segment(2, black, [5.0, 10.0, 4.0], [25.0, 10.0, 4.0], 1.0);
    lowered.pen_down = Some(true);
    for step in [lifted, lowered] {
        assert!(dispatcher.on_segment(&step, Some(&mut sheet)).warnings.is_empty());
    }
    let strokes: Vec<_> = sheet.layers().plotter.sheets[&0].all_strokes().collect();
    assert_eq!(strokes.len(), 1);
    assert_eq!(strokes[0].points.len(), 2);
}

fn empty<T: Default>() -> T {
    T::default()
}

#[test]
fn a_defined_sheet_replaces_the_workpiece_s_edges() {
    let own = bench_config::definition::PlotSheet {
        origin_mm: [100.0, 100.0],
        size_mm: [20.0, 20.0],
        max_feed_mm_s: Some(10.0),
    };
    let mut dispatcher = Dispatcher::default();
    dispatcher.add(Box::new(PlotProcess::new(ToolLibrary::builtin()).with_sheet(Some(own))));
    dispatcher.set_part_origin(DVec3::new(100.0, 100.0, 0.0));
    let mut board = sheet();
    // Inside both, then past the defined sheet though still on the workpiece, drawn faster than its paper takes.
    let inside = segment(1, "pen_black_05", [5.0, 5.0, 1.0], [10.0, 5.0, 1.0], 1.0);
    assert!(dispatcher.on_segment(&inside, Some(&mut board)).warnings.is_empty());
    let outside = segment(2, "pen_black_05", [10.0, 5.0, 1.0], [30.0, 5.0, 1.0], 1.0);
    let codes: Vec<String> =
        dispatcher.on_segment(&outside, Some(&mut board)).warnings.into_iter().map(|w| w.code).collect();
    assert!(codes.iter().any(|c| c == "PLOT_OFF_SHEET"), "{codes:?}");
    assert!(codes.iter().any(|c| c == "PLOT_PAPER_TEAR"), "{codes:?}");
}
