//! Laser process behaviour (plan 05 PR-13) on a real tri-dexel workpiece.
use bench_machine::{SegmentKind, ToolMotionSegment};
use bench_processes::{Dispatcher, LaserParams, LaserProcess, LaserResponse};
use bench_types::{Isometry3, SimTime};
use bench_workpiece::materials::{MaterialCategory, MaterialTable};
use bench_workpiece::ops::{InitialShape, WorkpieceConfig};
use bench_workpiece::TriDexelWorkpiece;
use glam::{DQuat, DVec3};

fn block(material: &str) -> TriDexelWorkpiece {
    let id = MaterialTable::builtin().by_name(material).expect("built-in material").id;
    let config = WorkpieceConfig::new(
        "laser",
        DVec3::ZERO,
        DVec3::new(20.0, 10.0, 3.0),
        0.1,
        InitialShape::Block { material: id },
    );
    TriDexelWorkpiece::create(config, 1).expect("workpiece")
}

fn laser() -> Dispatcher {
    let mut dispatcher = Dispatcher::default();
    let params = LaserParams {
        peripheral_id: "laser".to_owned(),
        max_power_w: 10.0,
        spot_diameter_mm: 0.2,
        wavelength_nm: 450.0,
        focus_distance_mm: Some(5.0),
    };
    dispatcher.add(Box::new(LaserProcess::new(params, MaterialTable::builtin())));
    dispatcher
}

/// A straight move of the head `above` mm over the top face, lasting `seconds`.
fn line(id: u64, x: (f64, f64), above: f64, power: f32, seconds: f64) -> ToolMotionSegment {
    let at = |x: f64| Isometry3 { rotation: DQuat::IDENTITY, translation: DVec3::new(x, 5.0, 3.0 + above) };
    let (t0, t1) = (id * 100_000_000, id * 100_000_000 + (seconds * 1e6) as u64);
    ToolMotionSegment {
        id,
        t0: SimTime(t0),
        t1: SimTime(t1),
        from: at(x.0),
        to: at(x.1),
        from_machine: at(x.0),
        to_machine: at(x.1),
        kind: SegmentKind::Feed,
        tool: None,
        assembly_id: None,
        spindle_rpm: 0.0,
        spindle_target_rpm: 0.0,
        spindle_turns: [0.0; 2],
        spindle_command_time: SimTime(t0),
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

fn top(workpiece: &TriDexelWorkpiece, x: f64) -> f64 {
    workpiece.top_exact(x, 5.0).expect("query").expect("material").0
}

fn codes(warnings: &[bench_types::Warning]) -> Vec<&str> {
    warnings.iter().map(|w| w.code.as_str()).collect()
}

#[test]
fn passes_accumulate_dose_and_cut_wood_deeper() {
    let mut workpiece = block("plywood");
    let mut dispatcher = laser();
    // 10 W at 10 mm/s with a 0.2 mm spot: several J/mm2 on the line, above the wood cut threshold.
    let first = dispatcher.on_segment(&line(1, (5.0, 15.0), 5.0, 10.0, 1.0), Some(&mut workpiece));
    assert!(first.warnings.is_empty(), "{:?}", first.warnings);
    let after_one = 3.0 - top(&workpiece, 10.0);
    assert!(after_one > 0.1 && after_one < 2.0, "depth {after_one}");
    let energy = workpiece.layers().dose.energy_j();
    let bytes = bench_workpiece::export::encode_dose_sbhf(&workpiece, 0);
    assert_eq!(bytes[5], 0, "top layer only");
    let map = bench_workpiece::shm::surface::Heightfield::decode(&bytes).expect("heightfield");
    let exported: f64 = map.top.iter().map(|d| f64::from(*d) * map.pitch_mm * map.pitch_mm).sum();
    assert!((exported - energy).abs() <= 1e-6 * energy.max(1.0), "{exported} {energy}");
    assert!(map.width <= 1024 && map.height <= 1024);
    assert!((energy - 10.0).abs() < 0.05, "energy {energy}");
    let half =
        bench_workpiece::export::encode_dose_sbhf_region(&workpiece, 0, Some([0.0, 0.0, 10.0, 30.0]), |d| d);
    let part = bench_workpiece::shm::surface::Heightfield::decode(&half).expect("heightfield");
    let inside: f64 = part.top.iter().map(|d| f64::from(*d) * part.pitch_mm * part.pitch_mm).sum();
    assert!((inside - 0.5 * energy).abs() < 0.05 * energy, "{inside} of {energy}");
    dispatcher.on_segment(&line(2, (5.0, 15.0), 5.0, 10.0, 1.0), Some(&mut workpiece));
    // The surface moved down, so the second pass is slightly out of focus but still removes material.
    assert!(3.0 - top(&workpiece, 10.0) > after_one * 1.5);
    assert!((top(&workpiece, 2.0) - 3.0).abs() < 1e-3, "untouched stock changed");
}

#[test]
fn metal_keeps_its_shape_and_weak_marks_remove_nothing() {
    let mut metal = block("aluminum_6061");
    laser().on_segment(&line(1, (5.0, 15.0), 5.0, 10.0, 1.0), Some(&mut metal));
    assert!((top(&metal, 10.0) - 3.0).abs() < 1e-3);
    let mut wood = block("plywood");
    laser().on_segment(&line(1, (5.0, 15.0), 5.0, 0.1, 0.1), Some(&mut wood));
    assert!((top(&wood, 10.0) - 3.0).abs() < 1e-3);
    assert!(wood.layers().dose.energy_j() > 0.0);
}

#[test]
fn warnings_for_no_material_focus_and_a_held_beam() {
    let mut workpiece = block("plywood");
    let mut dispatcher = laser();
    let off = dispatcher.on_segment(&line(1, (30.0, 40.0), 5.0, 10.0, 1.0), Some(&mut workpiece));
    assert_eq!(codes(&off.warnings), ["LASER_NO_MATERIAL"]);
    let again = dispatcher.on_segment(&line(2, (40.0, 30.0), 5.0, 10.0, 1.0), Some(&mut workpiece));
    assert!(again.warnings.is_empty(), "one warning per run");
    let defocused = dispatcher.on_segment(&line(3, (5.0, 15.0), 100.0, 1.0, 1.0), Some(&mut workpiece));
    assert_eq!(codes(&defocused.warnings), ["LASER_OUT_OF_FOCUS"]);
    let held = dispatcher.on_segment(&line(4, (10.0, 10.0), 5.0, 8.0, 2.0), Some(&mut workpiece));
    assert!(codes(&held.warnings).contains(&"LASER_OVERPOWER_STATIONARY"), "{:?}", held.warnings);
    let dark = dispatcher.on_segment(&line(5, (5.0, 15.0), 5.0, 0.0, 1.0), Some(&mut workpiece));
    assert!(dark.warnings.is_empty());
}

#[test]
fn replaying_the_same_segments_gives_the_same_workpiece() {
    let run = || {
        let mut workpiece = block("acrylic");
        let mut dispatcher = laser();
        for id in 1..4 {
            dispatcher.on_segment(&line(id, (4.0, 16.0), 5.0, 10.0, 0.5), Some(&mut workpiece));
        }
        (top(&workpiece, 10.0).to_bits(), workpiece.layers().dose.clone(), workpiece.version())
    };
    assert_eq!(run(), run());
}

#[test]
fn a_beam_left_on_during_a_rapid_is_reported_once() {
    let mut workpiece = block("plywood");
    let mut dispatcher = laser();
    let mut seen = Vec::new();
    for id in 1..=3 {
        let mut segment = line(id, (5.0, 15.0), 5.0, 5.0, 0.1);
        segment.kind = bench_machine::SegmentKind::Rapid;
        seen.extend(dispatcher.on_segment(&segment, Some(&mut workpiece)).warnings);
    }
    assert_eq!(codes(&seen).iter().filter(|code| **code == "LASER_ON_DURING_RAPID").count(), 1);
}

#[test]
fn engraving_depth_grows_with_power() {
    let depth = |power: f32| {
        let mut workpiece = block("acrylic");
        laser().on_segment(&line(1, (5.0, 15.0), 5.0, power, 1.0), Some(&mut workpiece));
        3.0 - top(&workpiece, 10.0)
    };
    let depths: Vec<f64> = [1.0, 3.0, 6.0, 10.0].map(depth).to_vec();
    assert!(depths.windows(2).all(|pair| pair[0] <= pair[1]), "{depths:?}");
    assert!(depths[3] > depths[1], "{depths:?}");
}

/// Four slow edges of a 6 mm square in thin acrylic cut right through and free the middle.
#[test]
fn a_closed_cut_through_acrylic_leaves_two_bodies() {
    let mut workpiece = block("acrylic");
    let mut dispatcher = laser();
    let corners = [(7.0, 2.0), (13.0, 2.0), (13.0, 8.0), (7.0, 8.0)];
    let mut id = 0;
    for _pass in 0..6 {
        for edge in 0..4 {
            id += 1;
            let (a, b) = (corners[edge], corners[(edge + 1) % 4]);
            let mut segment = line(id, (a.0, b.0), 5.0, 10.0, 3.0);
            segment.from.translation.y = a.1;
            segment.to.translation.y = b.1;
            segment.from_machine = segment.from;
            segment.to_machine = segment.to;
            dispatcher.on_segment(&segment, Some(&mut workpiece));
        }
    }
    assert!(workpiece.top_exact(10.0, 2.0).expect("query").is_none(), "the kerf goes through");
    assert!((workpiece.top_exact(10.0, 5.0).expect("query").expect("middle").0 - 3.0).abs() < 1e-3);
    assert_eq!(workpiece.body_count(true).expect("bodies"), 2);
}

fn empty<T: Default>() -> T {
    T::default()
}

#[test]
fn surface_darkening_rises_from_the_marking_threshold_to_the_cutting_threshold() {
    let wood = LaserResponse::of(MaterialCategory::Wood).expect("response");
    let incident = |absorbed: f64| absorbed / wood.absorptance;
    assert!(wood.mark_fraction(incident(wood.mark_threshold_j_mm2 * 0.5)) <= 0.0);
    let middle = f64::midpoint(wood.mark_threshold_j_mm2, wood.cut_threshold_j_mm2);
    assert!((wood.mark_fraction(incident(middle)) - 0.5).abs() < 1e-9);
    assert!((wood.mark_fraction(incident(wood.cut_threshold_j_mm2 * 3.0)) - 1.0).abs() < 1e-9);
    assert!(LaserResponse::of(MaterialCategory::Metal).is_none());
}

#[test]
fn a_material_s_own_response_replaces_the_category_s() {
    let own = r#"
[[material]]
name = "tough_sheet"
category = "paper"
density_g_cm3 = 1.0
color_srgb = [1, 2, 3]
laser = { absorptance = 0.5, mark_threshold_j_mm2 = 2.0, cut_threshold_j_mm2 = 9.0, specific_energy_j_mm3 = 3.0 }
"#;
    let table = bench_workpiece::materials::MaterialTable::from_toml(own).expect("parses");
    let response =
        LaserResponse::of_material(table.by_name("tough_sheet").expect("listed")).expect("response");
    assert!((response.cut_threshold_j_mm2 - 9.0).abs() < 1e-12 && response.is_usable());
}

#[test]
fn the_kerf_is_the_spot_times_the_material_factor() {
    let mut response = LaserResponse::of(MaterialCategory::Plastic).unwrap();
    assert!((response.kerf_width_mm(0.2) - 0.2).abs() < 1e-12);
    assert_eq!(LaserResponse::of(MaterialCategory::Wood).unwrap().char_color_srgb, [48, 32, 24]);
    assert_ne!(
        LaserResponse::of(MaterialCategory::Plastic).unwrap().char_color_srgb,
        LaserResponse::of(MaterialCategory::Wood).unwrap().char_color_srgb,
    );
    response.kerf_factor = 1.5;
    assert!((response.kerf_width_mm(0.2) - 0.3).abs() < 1e-12);
    response.kerf_factor = 0.0;
    assert!(!response.is_usable());
}
