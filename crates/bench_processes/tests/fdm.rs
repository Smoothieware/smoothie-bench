//! FDM extrusion (spec 05 5.5, plan 05 PR-09 to PR-12) on synthetic segments: deposited volume against the
//! filament fed, layer heights, material tags, deposition over a milled surface (dexel union), the thermal gate,
//! retraction, the spool and the support and first-layer checks.
use bench_machine::{SegmentKind, ToolMotionSegment};
use bench_processes::fdm::spool::SpoolModel;
use bench_processes::fdm::thermal_gate::ThermalGate;
use bench_processes::fdm::{ExtrusionParams, ExtrusionProcess};
use bench_processes::warnings::{self, FDM_CODES};
use bench_processes::{Dispatcher, SegmentResult};
use bench_types::{Isometry3, SimTime, ToolId};
use bench_workpiece::journal::ChangeSource;
use bench_workpiece::ops::{EditOp, InitialShape, WorkpieceConfig};
use bench_workpiece::types::{flags, MaterialId};
use bench_workpiece::TriDexelWorkpiece;
use glam::{DQuat, DVec3};

const PLA: MaterialId = MaterialId(9);
const E_PER_MM: f64 = 0.033_857;
const FILAMENT_AREA: f64 = std::f64::consts::PI * 0.875 * 0.875;

fn at(p: DVec3) -> Isometry3 {
    Isometry3 { rotation: DQuat::IDENTITY, translation: p }
}

fn plate(pitch: f64, initial: InitialShape) -> TriDexelWorkpiece {
    let cfg = WorkpieceConfig::new("print", DVec3::ZERO, DVec3::new(10.0, 10.0, 8.0), pitch, initial);
    TriDexelWorkpiece::create(cfg, 1).expect("workpiece")
}

fn printer(spool_mm: f64) -> Dispatcher {
    printer_with(spool_mm, |_| {})
}

fn printer_with(spool_mm: f64, adjust: impl FnOnce(&mut ExtrusionParams)) -> Dispatcher {
    let mut params = ExtrusionParams::new("extruder", 0, PLA);
    params.bed_min_c = Some(50.0);
    adjust(&mut params);
    let mut d = Dispatcher::default();
    let spool = SpoolModel::new(spool_mm, 0.0, 1.75, "pla", 1.24);
    d.add(Box::new(ExtrusionProcess::new(params, ThermalGate::new(170.0, 190.0, 260.0), spool)));
    d
}

struct Run {
    id: u64,
    us: u64,
    at: DVec3,
    hotend: Option<f32>,
    bed: Option<f32>,
}

impl Run {
    fn new(at: DVec3) -> Self {
        Self { id: 0, us: 0, at, hotend: Some(205.0), bed: Some(60.0) }
    }

    fn segment(&mut self, to: DVec3, e: f64, micros: u64) -> ToolMotionSegment {
        let t0 = SimTime(self.us);
        self.us += micros;
        self.id += 1;
        let from = self.at;
        self.at = to;
        let kind = if from == to {
            SegmentKind::Dwell
        } else if e > 0.0 {
            SegmentKind::Feed
        } else {
            SegmentKind::Rapid
        };
        ToolMotionSegment {
            id: self.id,
            t0,
            t1: SimTime(self.us),
            from: at(from),
            to: at(to),
            from_machine: at(from),
            to_machine: at(to),
            kind,
            tool: Some(ToolId::new("nozzle_0_4")),
            assembly_id: None,
            spindle_rpm: 0.0,
            spindle_target_rpm: 0.0,
            spindle_turns: [0.0; 2],
            spindle_command_time: t0,
            spindle_counterclockwise: false,
            extruder_rate_mm_s: vec![0.0_f32].into(),
            laser_power: 0.0,
            pen_down: None,
            extruder_delta_mm: vec![e].into(),
            hotend_c: vec![self.hotend].into(),
            bed_c: self.bed,
            max_deviation_mm: 0.0,
        }
    }

    /// Moves to `to` feeding `e` mm of filament; returns the result.
    fn go(&mut self, d: &mut Dispatcher, wp: &mut TriDexelWorkpiece, to: DVec3, e: f64) -> SegmentResult {
        let seg = self.segment(to, e, 100_000);
        d.on_segment(&seg, Some(wp))
    }
}

fn codes(r: &SegmentResult) -> Vec<String> {
    r.warnings.iter().map(|w| w.code.clone()).collect()
}

/// `layers` layers of a `side` mm square perimeter at 0.2 mm from `corner`; returns the filament fed and every
/// warning code.
fn print_square(
    d: &mut Dispatcher,
    wp: &mut TriDexelWorkpiece,
    corner: DVec3,
    side: f64,
    layers: usize,
) -> (f64, Vec<String>) {
    let mut run = Run::new(corner);
    let mut fed = 0.0;
    let mut seen = Vec::new();
    for layer in 0..layers {
        #[allow(clippy::cast_precision_loss)]
        let z = corner.z + 0.2 * layer as f64;
        seen.extend(codes(&run.go(d, wp, DVec3::new(corner.x, corner.y, z), 0.0)));
        for (dx, dy) in [(side, 0.0), (side, side), (0.0, side), (0.0, 0.0)] {
            let e = side * E_PER_MM;
            fed += e;
            seen.extend(codes(&run.go(d, wp, DVec3::new(corner.x + dx, corner.y + dy, z), e)));
        }
    }
    (fed, seen)
}

/// Like [`print_square`] with the feed of a real extruder: whole motor steps (one every `per_step` segments of
/// 0.1 mm), no feed in between.
fn print_square_stepped(
    d: &mut Dispatcher,
    wp: &mut TriDexelWorkpiece,
    corner: DVec3,
    layers: usize,
    per_step: usize,
) -> (f64, Vec<String>) {
    let mut run = Run::new(corner);
    let (mut fed, mut seen, mut n) = (0.0, Vec::new(), 0_usize);
    #[allow(clippy::cast_precision_loss)]
    let step = 0.1 * per_step as f64 * E_PER_MM;
    for layer in 0..layers {
        #[allow(clippy::cast_precision_loss)]
        let z = corner.z + 0.2 * layer as f64;
        seen.extend(codes(&run.go(d, wp, DVec3::new(corner.x, corner.y, z), 0.0)));
        for (dx, dy) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
            for _ in 0..30 {
                n += 1;
                let e = if n % per_step == 0 { step } else { 0.0 };
                fed += e;
                let to = run.at + DVec3::new(0.1 * dx, 0.1 * dy, 0.0);
                seen.extend(codes(&run.go(d, wp, to, e)));
            }
        }
    }
    (fed, seen)
}

#[test]
fn a_step_quantised_feed_spreads_each_step_over_the_path_since_the_previous_one() {
    let mut wp = plate(0.05, InitialShape::Empty);
    let mut d = printer(330_000.0);
    let (fed, seen) = print_square_stepped(&mut d, &mut wp, DVec3::new(3.0, 3.0, 0.2), 5, 3);
    let fed_mm3 = fed * FILAMENT_AREA;
    let volume = wp.volume().total_mm3;
    let error = (volume - fed_mm3).abs() / fed_mm3;
    assert!(error < 0.03, "deposited {volume:.3} mm³ for {fed_mm3:.3} mm³ fed ({:.2}%)", error * 100.0);
    for code in ["FDM_FLOW_CLAMPED", "FDM_TRAVEL_THROUGH_PART", "FDM_NOZZLE_DRAGGING"] {
        assert!(!seen.iter().any(|c| c == code), "{code}: {seen:?}");
    }
    // The middle of the first side: the five layers fuse into one interval from the plate to 1.0 mm.
    let ray = wp.z_ray_exact(90, 60).expect("ray");
    assert_eq!(ray.len(), 1, "{ray:?}");
    assert!(f64::from(ray[0].lo).abs() < 1e-6 && (f64::from(ray[0].hi) - 1.0).abs() < 1e-4, "{ray:?}");
    // The wall is one bead wide (0.45 mm, nine or ten rays at 0.05 mm), not widened by the steps.
    let wide = (50..70).filter(|row| !wp.z_ray_exact(90, *row).expect("ray").is_empty()).count();
    assert!((8..=11).contains(&wide), "{wide} rays wide");
}

#[test]
fn catalogue_lists_every_fdm_code() {
    assert_eq!(FDM_CODES.len(), 14);
    assert!(FDM_CODES.iter().all(|c| c.code.starts_with("FDM_") && c.raised));
    assert!(warnings::lookup("FDM_COLD_EXTRUSION").is_some());
}

/// Exit criteria: volume within 3% of the filament fed, PLA tags with the deposited flag, exact layer tops.
#[test]
fn a_twenty_layer_square_deposits_the_fed_volume_with_exact_layers() {
    let mut wp = plate(0.05, InitialShape::Empty);
    let mut d = printer(330_000.0);
    let (fed, seen) = print_square(&mut d, &mut wp, DVec3::new(3.0, 3.0, 0.2), 3.0, 20);
    let fed_mm3 = fed * FILAMENT_AREA;
    let volume = wp.volume();
    let error = (volume.total_mm3 - fed_mm3).abs() / fed_mm3;
    assert!(
        error < 0.03,
        "deposited {:.3} mm³ for {fed_mm3:.3} mm³ fed ({:.2}%)",
        volume.total_mm3,
        error * 100.0
    );
    assert!(!seen.iter().any(|c| c == "FDM_FIRST_LAYER_FLOATING" || c == "FDM_UNSUPPORTED_BEAD"), "{seen:?}");
    // The middle of the first side: one interval from the plate to 4.0 mm, PLA, deposited.
    let ray = wp.z_ray_exact(90, 60).expect("ray");
    assert_eq!(ray.len(), 1, "layers fuse into one interval: {ray:?}");
    assert_eq!(ray[0].material, PLA.0);
    assert!(ray[0].flags & flags::DEPOSITED != 0);
    assert!(f64::from(ray[0].lo).abs() < 1e-6, "on the plate: {}", ray[0].lo);
    assert!((f64::from(ray[0].hi) - 4.0).abs() < 1e-4, "20 layers of 0.2 mm: top {}", ray[0].hi);
    // The inside of the square stays empty.
    assert!(wp.z_ray_exact(90, 90).expect("ray").is_empty());
    let stats = d.stats_json();
    assert!((stats["extrusion"]["filament_used_mm"].as_f64().unwrap() - fed).abs() < 1e-9);
}

/// Exit criterion: extrusion over a milled surface fuses with it (dexel union), tags stay per material.
#[test]
fn extrusion_into_a_milled_pocket_fuses_with_the_stock() {
    let mut wp = plate(0.05, InitialShape::Block { material: MaterialId(1) });
    // A 4 x 4 pocket 0.4 mm deep in the 8 mm block.
    let pocket = EditOp::SubtractBox { min: DVec3::new(3.0, 3.0, 7.6), max: DVec3::new(7.0, 7.0, 9.0) };
    wp.apply(&pocket, SimTime(0), &ChangeSource::User).expect("pocket");
    let mut d = printer(330_000.0);
    let mut run = Run::new(DVec3::new(3.5, 3.5, 7.8));
    let mut seen = Vec::new();
    for layer in 0..2 {
        let z = 7.8 + 0.2 * f64::from(layer);
        for row in 0..7 {
            let y = 3.5 + 0.45 * f64::from(row);
            let (x0, x1) = if row % 2 == 0 { (3.5, 6.5) } else { (6.5, 3.5) };
            seen.extend(codes(&run.go(&mut d, &mut wp, DVec3::new(x0, y, z), 0.0)));
            seen.extend(codes(&run.go(&mut d, &mut wp, DVec3::new(x1, y, z), 3.0 * E_PER_MM)));
        }
    }
    assert!(
        !seen.iter().any(|c| c.starts_with("FDM_UNSUPPORTED") || c == "FDM_FIRST_LAYER_FLOATING"),
        "{seen:?}"
    );
    // Under a line: stock from 0 to 7.6, then PLA from 7.6 to 8.0 with no gap.
    let ray = wp.z_ray_exact(100, 70).expect("ray");
    let top = ray.last().expect("material");
    assert_eq!(top.material, PLA.0, "{ray:?}");
    assert!((f64::from(top.hi) - 8.0).abs() < 1e-4, "{ray:?}");
    let stock = ray.iter().find(|iv| iv.material == 1).expect("stock below");
    assert!(
        (f64::from(stock.hi) - f64::from(top.lo)).abs() < 1e-6,
        "the bead rests on the pocket floor: {ray:?}"
    );
    assert!(stock.lo.abs() < 1e-6);
}

#[test]
fn cold_feed_deposits_nothing_and_grinds_after_two_seconds() {
    let mut wp = plate(0.1, InitialShape::Empty);
    let mut d = printer(330_000.0);
    let mut run = Run::new(DVec3::new(2.0, 2.0, 0.2));
    run.hotend = Some(120.0);
    let mut seen = Vec::new();
    for k in 0..30 {
        let x = 2.0 + 0.2 * f64::from(k);
        seen.extend(codes(&run.go(&mut d, &mut wp, DVec3::new(x, 2.0, 0.2), 0.2 * E_PER_MM)));
    }
    assert!(wp.volume().total_mm3.abs() < 1e-9, "nothing deposited cold");
    assert_eq!(seen.iter().filter(|c| *c == "FDM_COLD_EXTRUSION").count(), 1, "latched: {seen:?}");
    assert_eq!(seen.iter().filter(|c| *c == "FDM_FILAMENT_GRIND").count(), 1, "{seen:?}");
    let stats = d.stats_json();
    assert!(stats["extrusion"]["cold_fed_mm"].as_f64().unwrap() > 0.0);
    // Unknown temperature: deposited, reported once.
    let mut d = printer(330_000.0);
    run.hotend = None;
    let a = run.go(&mut d, &mut wp, DVec3::new(2.0, 4.0, 0.2), 2.0 * E_PER_MM);
    let b = run.go(&mut d, &mut wp, DVec3::new(4.0, 4.0, 0.2), 2.0 * E_PER_MM);
    assert!(codes(&a).contains(&"FDM_TEMP_UNKNOWN".to_owned()));
    assert!(!codes(&b).contains(&"FDM_TEMP_UNKNOWN".to_owned()));
    assert!(wp.volume().total_mm3 > 0.0);
}

#[test]
fn a_retraction_is_paid_back_before_material_is_deposited() {
    let mut wp = plate(0.1, InitialShape::Empty);
    let mut d = printer(330_000.0);
    let mut run = Run::new(DVec3::new(2.0, 2.0, 0.2));
    run.go(&mut d, &mut wp, DVec3::new(2.0, 2.0, 0.2), -1.0);
    run.go(&mut d, &mut wp, DVec3::new(5.0, 2.0, 0.2), 1.0);
    assert!(wp.volume().total_mm3.abs() < 1e-9, "the prime only refills the nozzle");
    run.go(&mut d, &mut wp, DVec3::new(8.0, 2.0, 0.2), 3.0 * E_PER_MM);
    assert!(wp.volume().total_mm3 > 0.0);
    assert_eq!(d.stats_json()["extrusion"]["retracts"], 1);
}

#[test]
fn the_spool_reports_low_and_runout_once_and_facts_follow() {
    let mut wp = plate(0.1, InitialShape::Empty);
    let mut d = printer(1.0);
    let mut run = Run::new(DVec3::new(2.0, 2.0, 0.2));
    let a = run.go(&mut d, &mut wp, DVec3::new(4.0, 2.0, 0.2), 0.95);
    assert!(codes(&a).contains(&"FDM_FILAMENT_LOW".to_owned()));
    assert_eq!(a.facts.len(), 1);
    assert!((a.facts[0].remaining_mm - 0.05).abs() < 1e-9);
    let b = run.go(&mut d, &mut wp, DVec3::new(6.0, 2.0, 0.2), 0.1);
    assert!(codes(&b).contains(&"FDM_FILAMENT_RUNOUT".to_owned()));
    assert!(b.facts[0].at < SimTime(run.us), "runout crossing inside the segment");
    assert!(d.replace_spool("extruder", 1000.0));
    assert!(!d.replace_spool("other", 1000.0));
}

#[test]
fn a_first_layer_above_the_plate_and_a_bead_over_air_are_reported() {
    let mut wp = plate(0.1, InitialShape::Empty);
    let mut d = printer(330_000.0);
    // Layer height clamps to 0.9 nozzle (0.36 mm): the bead bottom is 1.14 mm above the plate.
    let mut run = Run::new(DVec3::new(2.0, 2.0, 1.5));
    let r = run.go(&mut d, &mut wp, DVec3::new(6.0, 2.0, 1.5), 4.0 * E_PER_MM);
    assert!(codes(&r).contains(&"FDM_FIRST_LAYER_FLOATING".to_owned()), "{:?}", codes(&r));
    // A bead high above the plate with nothing below it, longer than the allowed bridge.
    let mut wp = plate(0.1, InitialShape::Empty);
    let mut d = printer_with(330_000.0, |p| p.support.max_bridge_mm = 2.0);
    let mut run = Run::new(DVec3::new(2.0, 6.0, 5.0));
    let r = run.go(&mut d, &mut wp, DVec3::new(8.0, 6.0, 5.0), 6.0 * E_PER_MM);
    assert!(codes(&r).contains(&"FDM_UNSUPPORTED_BEAD".to_owned()), "{:?}", codes(&r));
}

#[test]
fn printing_a_line_twice_reports_overlap() {
    let mut wp = plate(0.1, InitialShape::Empty);
    let mut d = printer(330_000.0);
    let mut run = Run::new(DVec3::new(2.0, 2.0, 0.2));
    run.go(&mut d, &mut wp, DVec3::new(6.0, 2.0, 0.2), 4.0 * E_PER_MM);
    run.go(&mut d, &mut wp, DVec3::new(2.0, 2.0, 0.2), 0.0);
    let r = run.go(&mut d, &mut wp, DVec3::new(6.0, 2.0, 0.2), 4.0 * E_PER_MM);
    assert!(codes(&r).contains(&"FDM_OVERLAP_HIGH".to_owned()), "{:?}", codes(&r));
}

#[test]
fn cool_hot_end_cold_bed_and_overheat_are_each_reported_once() {
    for (hotend, bed, code, deposits) in [
        (180.0_f32, 60.0_f32, "FDM_TEMP_LOW", true),
        (205.0, 20.0, "FDM_BED_TEMP_LOW", true),
        (290.0, 60.0, "FDM_OVERTEMP", true),
    ] {
        let mut wp = plate(0.1, InitialShape::Empty);
        let mut d = printer(330_000.0);
        let mut run = Run::new(DVec3::new(2.0, 2.0, 0.2));
        run.hotend = Some(hotend);
        run.bed = Some(bed);
        let mut seen = Vec::new();
        for k in 1..20 {
            let x = 2.0 + 0.2 * f64::from(k);
            seen.extend(codes(&run.go(&mut d, &mut wp, DVec3::new(x, 2.0, 0.2), 0.2 * E_PER_MM)));
        }
        assert_eq!(seen.iter().filter(|c| *c == code).count(), 1, "{code}: {seen:?}");
        assert_eq!(wp.volume().total_mm3 > 0.0, deposits, "{code}");
    }
}
