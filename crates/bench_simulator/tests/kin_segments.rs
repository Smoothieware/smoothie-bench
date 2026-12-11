//! Plan 03 step 3.17 on real-firmware recordings: segments of a tilted pocket carry the programmed tool tilt, and
//! on curved kinematics (five-axis table, linear delta) every true tool position stays on its segment's path.
use bench_config::{machine_template, SimulatorSetup};
use bench_ingest::event::BenchEvent;
use bench_ingest::pipeline::PipelineItem;
use bench_ingest::replay::{replay, ReplayMode};
use bench_ingest::sbrec;
use bench_machine::segmenter::ToolMotionSegment;
use bench_machine::{Machine, MachineOutput};
use bench_processes::ToolLibrary;
use bench_simulator::run::Simulation;
use bench_types::snapshot::ControlCommand;
use bench_types::{BoardId, Isometry3, LogEvent, NullLogger, RecordingLogger, SimTime};
use glam::{DQuat, DVec3};
use std::sync::Arc;

fn events(fixture: &str) -> Vec<BenchEvent> {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../fixtures/streams/{fixture}"));
    let raw = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    replay(&sbrec::read(raw.as_slice()).expect("fixture parses"), ReplayMode::AsFastAsPossible).events
}

/// The segments of a replay and the true tool pose after every event.
fn run(template: &str, fixture: &str) -> (Vec<ToolMotionSegment>, Vec<(SimTime, Isometry3)>) {
    let events = events(fixture);
    let def = Arc::new(machine_template(template).unwrap().definition().unwrap());
    let build = || Machine::new(def.clone(), &[], Arc::new(NullLogger)).expect("machine builds");
    let (mut segmented, mut truth) = (build(), build());
    let board = BoardId::from_index(0);
    let (mut segments, mut poses) = (Vec::new(), Vec::new());
    for event in &events {
        for output in segmented.apply(&board, event) {
            if let MachineOutput::Segment(s) = output {
                segments.push((**s).clone());
            }
        }
        let _ = truth.apply(&board, event);
        truth.refresh_pose();
        poses.push((event.time, truth.state().tool_in_part));
    }
    (segments, poses)
}

/// Every true position inside a segment's time span lies within `tolerance` mm of one of the paths spanning it.
fn assert_on_path(segments: &[ToolMotionSegment], poses: &[(SimTime, Isometry3)], tolerance: f64) -> f64 {
    let (mut first, mut worst) = (0, 0.0_f64);
    for (time, pose) in poses {
        while first < segments.len() && segments[first].t1 < *time {
            first += 1;
        }
        let mut best = f64::INFINITY;
        for s in segments[first..].iter().take_while(|s| s.t0 <= *time) {
            let chord = s.to.translation - s.from.translation;
            let along =
                (pose.translation - s.from.translation).dot(chord) / chord.length_squared().max(1e-18);
            let nearest = s.from.translation + chord * along.clamp(0.0, 1.0);
            best = best.min((pose.translation - nearest).length());
        }
        if best.is_finite() {
            worst = worst.max(best);
        }
    }
    assert!(worst <= tolerance, "a true position is {worst} mm off its segment");
    worst
}

fn tool_axis(a: f64, c: f64) -> DVec3 {
    (DQuat::from_rotation_x(a.to_radians()) * DQuat::from_rotation_z(c.to_radians())).inverse() * DVec3::NEG_Z
}

fn degrees_from(pose: &Isometry3, axis: DVec3) -> f64 {
    pose.transform_vector(DVec3::NEG_Z).angle_between(axis).to_degrees()
}

#[test]
fn tilted_pocket_segments_carry_the_programmed_tilt() {
    let (segments, poses) = run("mill_5axis_trunnion", "kin_five_axis.sbrec.zst");
    // The tool starts about 290 mm from the C axis, where one 0.01125 degree motor step moves the part 0.058 mm.
    let worst = assert_on_path(&segments, &poses, 0.065);
    let tilt = tool_axis(15.0, 30.0);
    // The pocket moves: translation without rotation near the programmed tilt (14 mm plunge and outline).
    let (mut length, mut error) = (0.0, 0.0_f64);
    for s in &segments {
        if s.from.rotation.angle_between(s.to.rotation) < 1e-7 && degrees_from(&s.from, tilt) < 1.0 {
            length += (s.to.translation - s.from.translation).length();
            error = error.max(degrees_from(&s.from, tilt)).max(degrees_from(&s.to, tilt));
        }
    }
    println!(
        "FIVE segments={} off_path={worst} pocket_length={length} axis_error_deg={error}",
        segments.len()
    );
    assert!(length >= 20.0, "the outline is 20 mm plus the plunge: {length}");
    assert!(error <= 0.01, "tool axis error {error} degrees");
    // The combined move reaches A10 C50, and the program ends flat.
    let turned = segments.iter().map(|s| degrees_from(&s.to, tool_axis(10.0, 50.0))).fold(180.0, f64::min);
    assert!(turned <= 0.02, "{turned}");
    assert!(degrees_from(&segments.last().unwrap().to, DVec3::NEG_Z) <= 0.01);
    assert!(segments.iter().all(|s| s.from.rotation.angle_between(s.to.rotation).to_degrees() <= 1.0 + 1e-6));
}

#[test]
fn delta_segments_follow_the_curved_path() {
    let (segments, poses) = run("delta_printer_r120", "kin_linear_delta.sbrec.zst");
    let worst = assert_on_path(&segments, &poses, 0.015);
    println!("DELTA segments={} off_path={worst}", segments.len());
}

/// A flat end mill at one instant: tip and unit axis (from the tip into the tool) in the part frame.
fn cutter(pose: &Isometry3) -> (DVec3, DVec3) {
    (pose.translation, -pose.transform_vector(DVec3::NEG_Z))
}

/// Whether any recorded cutter pose, grown by `grow` mm, contains `point`.
fn swept(poses: &[(DVec3, DVec3)], point: DVec3, radius: f64, length: f64, grow: f64) -> bool {
    poses.iter().any(|(tip, axis)| {
        let d = point - *tip;
        let along = d.dot(*axis);
        along >= -grow && along <= length + grow && (d - *axis * along).length() <= radius + grow
    })
}

/// Plan 00 M5 exit criterion: the recorded five-axis cut gives the expected part. The expected part is computed
/// independently of the segmenter and the workpiece engine: stock minus the union of the cutter cylinder at every
/// true model pose of the recording. Points farther than 0.15 mm from that boundary must agree.
#[test]
fn the_five_axis_cut_leaves_the_expected_part() {
    let id = "mill_5axis_trunnion";
    let events = events("kin_five_axis.sbrec.zst");
    let def = machine_template(id).unwrap().definition().unwrap();
    let library = ToolLibrary::builtin();
    let tool = library.iter().find(|t| t.id.as_str() == "endmill_6mm_2f").expect("default tool");
    let (radius, length) = (tool.diameter_mm / 2.0, tool.flute_length_mm);
    let (_, poses) = run(id, "kin_five_axis.sbrec.zst");
    // The pocket is cut while the table holds A15 C30: centre the stock under those poses.
    let tilt = tool_axis(15.0, 30.0);
    let pocket: Vec<DVec3> =
        poses.iter().filter(|(_, p)| degrees_from(p, tilt) < 0.01).map(|(_, p)| p.translation).collect();
    let low = pocket.iter().fold(DVec3::INFINITY, |a, p| a.min(*p));
    let high = pocket.iter().fold(DVec3::NEG_INFINITY, |a, p| a.max(*p));
    let size = DVec3::new(18.0, 16.0, 8.0);
    let centre = (low + high) / 2.0;
    let corner = DVec3::new(centre.x - size.x / 2.0, centre.y - size.y / 2.0, centre.z + 1.0 - size.z);
    let json =
        SimulatorSetup { machine_revision: None, definition: def, boards: Vec::new() }.to_json().unwrap();
    let logger = Arc::new(RecordingLogger::default());
    let mut sim = Simulation::new(id, 1, logger.clone());
    sim.configure(id, 1, &json);
    assert!(sim.attach("board0", events[0].generation).is_some());
    let stock = serde_json::json!({
        "id": "block", "name": "Block", "shape": { "kind": "box", "size_mm": size.to_array() },
        "origin_in_machine_mm": corner.to_array(), "material": "aluminium_6061", "pitch_mm": 0.1,
        "resolution_mode": "full",
    });
    sim.command(&ControlCommand::CreateWorkpiece(stock.to_string()), 0).expect("stock");
    for part in events.chunks(256) {
        sim.on_item(PipelineItem::Events(part.to_vec()));
    }
    sim.on_idle();
    sim.flush_motion();
    // The cut must be a cut: only the feed and air-cutting advisories this program earns, no stopped spindle,
    // rapid through material or collision.
    let codes: Vec<String> = logger
        .events()
        .into_iter()
        .filter_map(|(_, e)| match e {
            LogEvent::ProcessWarning { code, .. } if code.starts_with("MILL_") => Some(code),
            _ => None,
        })
        .collect();
    let mut codes = codes;
    codes.sort();
    codes.dedup();
    println!("FIVEPART codes={codes:?}");
    assert_eq!(
        codes,
        ["MILL_AIR_CUTTING", "MILL_CHIP_LOAD_HIGH", "MILL_CHIP_LOAD_LOW", "MILL_PLUNGE_TOO_FAST"]
    );
    let wp = sim.host_mut().workpiece().expect("workpiece");
    let dims = wp.dims();
    // Poses near the stock only, thinned to one per 0.02 mm of tip travel.
    let mut cuts: Vec<(DVec3, DVec3)> = Vec::new();
    let reach = size.length() / 2.0 + length + radius;
    for (_, pose) in &poses {
        let (tip, axis) = cutter(pose);
        let near = (tip - (corner + size / 2.0)).length() <= reach;
        let moved =
            cuts.last().is_none_or(|(t, a)| (tip - *t).length() > 0.02 || a.angle_between(axis) > 1e-3);
        if near && moved {
            cuts.push((tip, axis));
        }
    }
    let (mut removed, mut kept) = (0, 0);
    for a in (3..dims_rays(size.x, dims.pitch)).step_by(7) {
        for b in (3..dims_rays(size.y, dims.pitch)).step_by(7) {
            let ray = wp.z_ray_exact(a, b).expect("ray");
            let (x, y) =
                (dims.origin.x + f64::from(a) * dims.pitch, dims.origin.y + f64::from(b) * dims.pitch);
            for k in 0..32 {
                let offset = 0.2 + 0.24 * f64::from(k);
                let z = dims.origin.z + offset;
                let point = corner + DVec3::new(x, y, z);
                let solid = ray.iter().any(|i| f64::from(i.lo) <= offset && offset <= f64::from(i.hi));
                if swept(&cuts, point, radius, length, -0.15) {
                    removed += 1;
                    assert!(!solid, "material left inside the cut at {point}");
                } else if !swept(&cuts, point, radius, length, 0.15) {
                    kept += 1;
                    assert!(solid, "material missing outside the cut at {point}");
                }
            }
        }
    }
    println!("FIVEPART removed_samples={removed} kept_samples={kept} poses={}", cuts.len());
    assert!(removed > 200 && kept > 200, "the samples cover both sides: {removed} {kept}");
}

fn dims_rays(size: f64, pitch: f64) -> u32 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let n = (size / pitch) as u32;
    n.saturating_sub(3)
}
