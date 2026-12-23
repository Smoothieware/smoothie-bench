//! Processes sharing one workpiece (plan 05 PR-21, the subtractive and drawing scenarios).
use bench_machine::{SegmentKind, ToolMotionSegment};
use bench_processes::fdm::spool::SpoolModel;
use bench_processes::fdm::thermal_gate::ThermalGate;
use bench_processes::fdm::{ExtrusionParams, ExtrusionProcess};
use bench_processes::{
    Dispatcher, LaserParams, LaserProcess, MillParams, MillProcess, PlotProcess, ToolLibrary,
};
use bench_types::{Isometry3, SimTime, ToolId};
use bench_workpiece::materials::MaterialTable;
use bench_workpiece::ops::{InitialShape, WorkpieceConfig};
use bench_workpiece::validate::{validate, ValidationLevel};
use bench_workpiece::TriDexelWorkpiece;
use glam::{DQuat, DVec3};

fn block() -> TriDexelWorkpiece {
    let id = MaterialTable::builtin().by_name("plywood").expect("built-in material").id;
    let config = WorkpieceConfig::new(
        "mixed",
        DVec3::ZERO,
        DVec3::new(30.0, 30.0, 10.0),
        0.2,
        InitialShape::Block { material: id },
    );
    TriDexelWorkpiece::create(config, 1).expect("workpiece")
}

fn dispatcher() -> Dispatcher {
    let mut d = Dispatcher::default();
    let params = MillParams { spindle_spin_up_s: 0.0, ..MillParams::default() };
    d.add(Box::new(MillProcess::new(ToolLibrary::builtin(), params)));
    d.add(Box::new(PlotProcess::new(ToolLibrary::builtin())));
    d.add(Box::new(LaserProcess::new(
        LaserParams {
            peripheral_id: "laser".to_owned(),
            max_power_w: 10.0,
            spot_diameter_mm: 0.2,
            wavelength_nm: 450.0,
            focus_distance_mm: Some(5.0),
        },
        MaterialTable::builtin(),
    )));
    d
}

fn segment(
    id: u64,
    tool: Option<&str>,
    from: [f64; 3],
    to: [f64; 3],
    rpm: f32,
    power: f32,
) -> ToolMotionSegment {
    let at = |p: [f64; 3]| Isometry3 { rotation: DQuat::IDENTITY, translation: DVec3::from_array(p) };
    let (t0, t1) = (id * 10_000_000, id * 10_000_000 + 2_000_000);
    ToolMotionSegment {
        id,
        t0: SimTime(t0),
        t1: SimTime(t1),
        from: at(from),
        to: at(to),
        from_machine: at(from),
        to_machine: at(to),
        kind: SegmentKind::Feed,
        tool: tool.map(ToolId::new),
        assembly_id: None,
        spindle_rpm: rpm,
        spindle_target_rpm: rpm,
        spindle_turns: [0.0; 2],
        spindle_command_time: SimTime(0),
        spindle_counterclockwise: false,
        extruder_rate_mm_s: empty(),
        laser_power: power,
        pen_down: None,
        extruder_delta_mm: empty(),
        hotend_c: empty(),
        bed_c: None,
        max_deviation_mm: 0.0,
    }
}

#[test]
fn mill_then_draw_then_engrave_on_the_same_part() {
    let (mut d, mut wp) = (dispatcher(), block());
    let top = |wp: &TriDexelWorkpiece, y: f64| wp.top_exact(15.0, y).expect("query").expect("material").0;
    // A 1 mm deep slot with the 6 mm end mill along y = 8.
    let slot = segment(1, Some("endmill_6mm_2f"), [-5.0, 8.0, 9.0], [35.0, 8.0, 9.0], 12_000.0, 0.0);
    d.on_segment(&slot, Some(&mut wp));
    assert!((top(&wp, 8.0) - 9.0).abs() < 0.01);
    // The sheet is the highest face, so a line at its height draws without cutting.
    let line = segment(2, Some("pen_black_05"), [5.0, 20.0, 10.0], [25.0, 20.0, 10.0], 0.0, 0.0);
    d.on_segment(&line, Some(&mut wp));
    assert_eq!(wp.layers().plotter.sheets[&0].all_strokes().count(), 1);
    assert!((top(&wp, 20.0) - 10.0).abs() < 1e-3);
    // Engraving in the slot, 6 mm above its floor, and on the untouched face.
    d.on_segment(&segment(3, None, [5.0, 8.0, 15.0], [25.0, 8.0, 15.0], 0.0, 10.0), Some(&mut wp));
    d.on_segment(&segment(4, None, [5.0, 25.0, 15.0], [25.0, 25.0, 15.0], 0.0, 10.0), Some(&mut wp));
    assert!(top(&wp, 8.0) < 9.0 - 0.05);
    assert!(top(&wp, 25.0) < 10.0 - 0.05);
    let report = validate(&wp, ValidationLevel::Full);
    assert!(report.ray_errors.is_empty() && report.disagreements == 0, "{report:?}");
}

/// One head swap in the middle of a job: a nozzle prints a wall, a spindle faces it down, the nozzle returns.
#[test]
fn print_then_mill_then_print_again_on_the_same_part() {
    let (mut d, mut wp) = (dispatcher(), block());
    let pla = MaterialTable::builtin().by_name("pla").expect("built-in material").id;
    let mut params = ExtrusionParams::new("extruder", 0, pla);
    params.bed_min_c = Some(50.0);
    let spool = SpoolModel::new(330_000.0, 0.0, 1.75, "pla", 1.24);
    d.add(Box::new(ExtrusionProcess::new(params, ThermalGate::new(170.0, 190.0, 260.0), spool)));
    let print = |id: u64, z: f64| {
        let mut s = segment(id, Some("nozzle_0_4"), [10.0, 15.0, z], [20.0, 15.0, z], 0.0, 0.0);
        s.t1 = SimTime(s.t0.0 + 200_000);
        s.extruder_delta_mm = vec![10.0 * 0.033_857].into();
        s.extruder_rate_mm_s = vec![1.7_f32].into();
        s.hotend_c = vec![Some(205.0)].into();
        s.bed_c = Some(60.0);
        s
    };
    let top = |wp: &TriDexelWorkpiece, x: f64| wp.top_exact(x, 15.0).expect("query").expect("material").0;
    for (id, z) in [(1, 10.2), (2, 10.4), (3, 10.6)] {
        d.on_segment(&print(id, z), Some(&mut wp));
    }
    assert!((top(&wp, 15.0) - 10.6).abs() < 0.01, "printed top {}", top(&wp, 15.0));
    // The end mill faces the wall down to 10.3, over half of its length.
    let face = segment(4, Some("endmill_6mm_2f"), [2.0, 15.0, 10.3], [12.0, 15.0, 10.3], 12_000.0, 0.0);
    d.on_segment(&face, Some(&mut wp));
    assert!((top(&wp, 12.0) - 10.3).abs() < 0.01, "faced top {}", top(&wp, 12.0));
    assert!((top(&wp, 19.0) - 10.6).abs() < 0.01, "untouched top {}", top(&wp, 19.0));
    d.on_segment(&print(5, 10.8), Some(&mut wp));
    assert!((top(&wp, 19.0) - 10.8).abs() < 0.01, "resumed top {}", top(&wp, 19.0));
    let report = validate(&wp, ValidationLevel::Full);
    assert!(report.ray_errors.is_empty() && report.disagreements == 0, "{report:?}");
}

fn empty<T: Default>() -> T {
    T::default()
}
