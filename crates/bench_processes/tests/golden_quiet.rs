//! Plan 05 PR-22: well-formed jobs raise no warning at all (the golden list of quiet scenarios).
use bench_machine::{SegmentKind, ToolMotionSegment};
use bench_processes::fdm::spool::SpoolModel;
use bench_processes::fdm::thermal_gate::ThermalGate;
use bench_processes::fdm::{ExtrusionParams, ExtrusionProcess};
use bench_processes::{Dispatcher, LaserParams, LaserProcess, MillParams, MillProcess, ToolLibrary};
use bench_types::{Isometry3, SimTime, ToolId};
use bench_workpiece::materials::MaterialTable;
use bench_workpiece::ops::{InitialShape, WorkpieceConfig};
use bench_workpiece::types::MaterialId;
use bench_workpiece::TriDexelWorkpiece;
use glam::{DQuat, DVec3};

const STEP: f64 = 0.1;
const SEGMENT_US: u64 = 10_000;

fn material(name: &str) -> MaterialId {
    MaterialTable::builtin().by_name(name).expect("built-in material").id
}

fn workpiece(size: [f64; 3], initial: InitialShape) -> TriDexelWorkpiece {
    let config = WorkpieceConfig::new("quiet", DVec3::ZERO, DVec3::from_array(size), STEP, initial);
    TriDexelWorkpiece::create(config, 1).expect("workpiece")
}

/// One straight feed of `length` mm along X in [`STEP`] pieces, finished by `set`.
fn line(
    origin: DVec3,
    length: f64,
    tool: Option<&str>,
    set: impl Fn(&mut ToolMotionSegment),
) -> Vec<ToolMotionSegment> {
    let at = |translation| Isometry3 { rotation: DQuat::IDENTITY, translation };
    (0..(length / STEP).round() as u32)
        .map(|k| {
            let id = u64::from(k) + 1;
            let from = origin + DVec3::new(f64::from(k) * STEP, 0.0, 0.0);
            let to = from + DVec3::new(STEP, 0.0, 0.0);
            let mut segment = ToolMotionSegment {
                id,
                t0: SimTime(id * SEGMENT_US),
                t1: SimTime((id + 1) * SEGMENT_US),
                from: at(from),
                to: at(to),
                from_machine: at(from),
                to_machine: at(to),
                kind: SegmentKind::Feed,
                tool: tool.map(ToolId::new),
                assembly_id: None,
                spindle_rpm: 0.0,
                spindle_target_rpm: 0.0,
                spindle_turns: [0.0; 2],
                spindle_command_time: SimTime(0),
                spindle_counterclockwise: false,
                extruder_rate_mm_s: std::iter::empty().collect(),
                laser_power: 0.0,
                pen_down: None,
                extruder_delta_mm: std::iter::empty().collect(),
                hotend_c: std::iter::empty().collect(),
                bed_c: None,
                max_deviation_mm: 0.0,
            };
            set(&mut segment);
            segment
        })
        .collect()
}

fn assert_quiet(
    name: &str,
    mut dispatcher: Dispatcher,
    mut wp: TriDexelWorkpiece,
    work: &[ToolMotionSegment],
) {
    let before = wp.volume().total_mm3;
    for segment in work {
        let warnings = dispatcher.on_segment(segment, Some(&mut wp)).warnings;
        assert!(warnings.is_empty(), "{name}, segment {}: {warnings:?}", segment.id);
    }
    assert!((wp.volume().total_mm3 - before).abs() > 0.1, "{name} did nothing");
}

#[test]
fn a_shallow_slot_at_speed_is_quiet() {
    let mut mill = Dispatcher::default();
    let params = MillParams { spindle_spin_up_s: 0.0, ..MillParams::default() };
    mill.add(Box::new(MillProcess::new(ToolLibrary::builtin(), params)));
    let work = line(DVec3::new(5.0, 10.0, 8.0), 20.0, Some("endmill_6mm_2f"), |s| {
        (s.spindle_rpm, s.spindle_target_rpm) = (12_000.0, 12_000.0);
    });
    let wp = workpiece([30.0, 20.0, 10.0], InitialShape::Block { material: material("aluminum_6061") });
    assert_quiet("slot", mill, wp, &work);
}

#[test]
fn a_first_layer_line_at_temperature_is_quiet() {
    let mut params = ExtrusionParams::new("extruder", 0, material("pla"));
    params.bed_min_c = Some(50.0);
    let mut fdm = Dispatcher::default();
    let spool = SpoolModel::new(330_000.0, 0.0, 1.75, "pla", 1.24);
    fdm.add(Box::new(ExtrusionProcess::new(params, ThermalGate::new(170.0, 190.0, 260.0), spool)));
    let work = line(DVec3::new(5.0, 5.0, 0.2), 20.0, Some("nozzle_0_4"), |s| {
        s.extruder_delta_mm = std::iter::once(STEP * 0.033_857).collect();
        s.extruder_rate_mm_s = std::iter::once(0.34_f32).collect();
        s.hotend_c = std::iter::once(Some(205.0)).collect();
        s.bed_c = Some(60.0);
    });
    assert_quiet("layer line", fdm, workpiece([30.0, 10.0, 2.0], InitialShape::Empty), &work);
}

#[test]
fn a_focused_engraving_line_on_plywood_is_quiet() {
    let mut laser = Dispatcher::default();
    let params = LaserParams {
        peripheral_id: "laser".to_owned(),
        max_power_w: 10.0,
        spot_diameter_mm: 0.2,
        wavelength_nm: 450.0,
        focus_distance_mm: Some(5.0),
    };
    laser.add(Box::new(LaserProcess::new(params, MaterialTable::builtin())));
    let work = line(DVec3::new(5.0, 5.0, 8.0), 20.0, None, |s| s.laser_power = 10.0);
    let wp = workpiece([30.0, 10.0, 3.0], InitialShape::Block { material: material("plywood") });
    assert_quiet("engraving", laser, wp, &work);
}
