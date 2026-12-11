//! Plan 03 step 3.4 item 3: the record fixtures captured from the real firmware on the generated cards of the
//! `mill_3axis_300` (cartesian) and `corexy_printer_250` (corexy) templates replay through the simulator to the
//! firmware's own full state, and the model draws the commanded square in axis space (for CoreXY that is the
//! kinematics check: each leg moves both motors, the model must move one axis).
use bench_config::{machine_template, parse_definition, MachineDefinition, SimulatorSetup};
use bench_ingest::pipeline::PipelineItem;
use bench_ingest::rawrec;
use bench_ingest::replay::{replay, ReplayMode};
use bench_ingest::sbrec::{self, Meta};
use bench_simulator::run::Simulation;
use bench_types::NullLogger;
use std::sync::Arc;

/// What a replay produced.
struct Replayed {
    /// Per-axis (min, max) excursion from the start.
    range: Vec<(f64, f64)>,
    /// Final offset from the start.
    end: Vec<f64>,
    /// The last full-state check matched.
    matched: bool,
    /// Its largest axis error, mm.
    error: f64,
    /// Warning codes raised.
    codes: Vec<String>,
    /// The expected-state golden form: excursions, end position and the step totals of every actuator.
    golden: serde_json::Value,
}

/// The bundled template `id`, or the fixture machine `fixtures/machines/<id>.toml`.
fn definition(id: &str) -> MachineDefinition {
    if let Some(template) = machine_template(id) {
        return template.definition().unwrap();
    }
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../fixtures/machines/{id}.toml"));
    parse_definition(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

/// The first array named `key` anywhere in `value`.
fn find(value: &serde_json::Value, key: &str) -> Option<Vec<serde_json::Value>> {
    let object = value.as_object()?;
    match object.get(key).and_then(|v| v.as_array()) {
        Some(found) => Some(found.clone()),
        None => object.values().find_map(|v| find(v, key)),
    }
}

/// Millimetres (or degrees) as whole thousandths.
fn um(value: f64) -> i64 {
    #[allow(clippy::cast_possible_truncation)]
    let rounded = (value * 1000.0).round() as i64;
    rounded
}

/// Compares with `fixtures/expected/<name>.state.json`; a missing golden prints the one to write and fails.
fn assert_golden(fixture: &str, got: &serde_json::Value) {
    let name = fixture.split('.').next().unwrap();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../fixtures/expected/{name}.state.json"));
    let Ok(text) = std::fs::read_to_string(&path) else {
        println!("GOLDEN {name} {got}");
        panic!("{}: missing golden", path.display());
    };
    let want: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(*got, want, "{name}: expected state");
}

/// Replays `fixture` on `template`.
fn replay_fixture(template: &str, fixture: &str) -> Replayed {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../fixtures/streams/{fixture}"));
    let raw = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let compressed = std::path::Path::new(fixture).extension().is_some_and(|e| e == "zst");
    let recording = if compressed {
        sbrec::read(raw.as_slice()).expect("fixture parses")
    } else {
        let meta = Meta {
            created: String::new(),
            bench_version: "t".into(),
            machine_id: template.into(),
            note: String::new(),
            ..Default::default()
        };
        sbrec::parse(&rawrec::convert(&raw, Vec::new(), &meta).unwrap()).unwrap()
    };
    let events = replay(&recording, ReplayMode::AsFastAsPossible).events;
    let def = definition(template);
    let json =
        SimulatorSetup { machine_revision: None, definition: def, boards: Vec::new() }.to_json().unwrap();
    let mut sim = Simulation::new(template, 1, Arc::new(NullLogger));
    sim.configure(template, 1, &json);
    assert!(sim.attach("board0", events[0].generation).is_some());
    let start = sim.machine_state().unwrap().axis_positions.clone();
    let mut range: Vec<(f64, f64)> = vec![(0.0, 0.0); start.len()];
    for chunk in events.chunks(16) {
        sim.on_item(PipelineItem::Events(chunk.to_vec()));
        for (axis, value) in sim.machine_state().unwrap().axis_positions.iter().enumerate() {
            let d = value - start[axis];
            range[axis] = (range[axis].0.min(d), range[axis].1.max(d));
        }
    }
    sim.on_idle();
    let snapshot = sim.snapshot(std::time::Instant::now());
    let codes = snapshot.warnings.iter().map(|w| w.code.clone()).collect();
    let steps: Vec<serde_json::Value> = serde_json::to_value(&snapshot).unwrap()["actuators"]
        .as_array()
        .cloned()
        .or_else(|| find(&serde_json::to_value(&snapshot).unwrap(), "actuators"))
        .expect("the snapshot lists actuators")
        .iter()
        .map(|a| serde_json::json!([a["actuator"], a["steps"], a["forward_total"], a["backward_total"]]))
        .collect();
    let state = sim.machine_state().unwrap();
    let end: Vec<f64> = state.axis_positions.iter().zip(&start).map(|(a, b)| a - b).collect();
    let check = state.last_snapshot_check.as_ref().expect("the fixture has full-state records");
    let golden = serde_json::json!({
        "range_um": range.iter().map(|(lo, hi)| [um(*lo), um(*hi)]).collect::<Vec<_>>(),
        "end_um": end.iter().map(|v| um(*v)).collect::<Vec<_>>(),
        "actuator_steps_forward_backward": steps,
    });
    Replayed { range, end, matched: check.positions_match, error: check.max_axis_error, codes, golden }
}

/// `slack` is how far an axis may pass the square's sides between full states: zero on a Cartesian machine; on
/// CoreXY the two motors of a diagonal-free leg step alternately, so the axis wobbles by half a motor step.
fn assert_square(template: &str, fixture: &str, side: f64, slack: f64) {
    let Replayed { range, end, matched, error, codes, golden } = replay_fixture(template, fixture);
    assert_golden(fixture, &golden);
    println!("KIN {fixture} range={range:?} end={end:?} positions_match={matched} max_axis_error={error} warnings={codes:?}");
    assert!(matched && error <= 1e-6, "{fixture}: the firmware's full state matches the model ({error})");
    for axis in 0..2 {
        assert!(
            (range[axis].0).abs() <= slack + 1e-6,
            "{fixture}: axis {axis} never goes below the start: {range:?}"
        );
        assert!(
            (range[axis].1 - side).abs() <= slack + 1e-6,
            "{fixture}: axis {axis} reaches {side} mm: {range:?}"
        );
        assert!(end[axis].abs() < 1e-6, "{fixture}: axis {axis} ends at the start: {end:?}");
    }
    assert!(range[2].0.abs() < 1e-9 && range[2].1.abs() < 1e-9, "{fixture}: Z stays put: {range:?}");
    assert!(!codes.iter().any(|c| c.contains("mismatch")), "{fixture}: no mismatch warning: {codes:?}");
}

#[test]
fn kin_cartesian_fixture_draws_a_2_mm_square() {
    assert_square("mill_3axis_300", "kin_cartesian.rawrec.fixture", 2.0, 0.0);
}

#[test]
fn kin_corexy_fixture_draws_a_5_mm_square() {
    assert_square("corexy_printer_250", "kin_corexy.rawrec.fixture", 5.0, 0.5 / 80.0);
}

/// A rectangle of `±x`, `±y` mm around the start, then `z` mm in Z (`kin_live.rs`). `slack` covers the motor
/// steps of the coupled solution seen in axis space; the firmware's endpoints are matched within 0.01 mm plus it.
fn assert_rectangle(machine: &str, fixture: &str, (x, y, z): (f64, f64, f64), slack: f64) {
    let Replayed { range, end, matched, error, codes, golden } = replay_fixture(machine, fixture);
    assert_golden(fixture, &golden);
    println!("KIN {fixture} range={range:?} end={end:?} positions_match={matched} max_axis_error={error} warnings={codes:?}");
    assert!(matched && error <= 0.01, "{fixture}: the firmware's full state matches the model ({error})");
    let want = [(-x, x), (-y, y), (z.min(0.0), z.max(0.0))];
    for (axis, (lo, hi)) in want.into_iter().enumerate() {
        let (got_lo, got_hi) = range[axis];
        assert!(
            (got_lo - lo).abs() <= 0.01 + slack && (got_hi - hi).abs() <= 0.01 + slack,
            "{fixture}: axis {axis} spans {lo}..{hi}: {range:?}"
        );
    }
    for (axis, want) in [0.0, 0.0, z].into_iter().enumerate() {
        assert!((end[axis] - want).abs() <= 0.01 + slack, "{fixture}: axis {axis} ends at {want}: {end:?}");
    }
    assert!(!codes.iter().any(|c| c.contains("mismatch")), "{fixture}: no mismatch warning: {codes:?}");
}

#[test]
fn kin_linear_delta_fixture_draws_the_rectangle() {
    assert_rectangle("delta_printer_r120", "kin_linear_delta.sbrec.zst", (15.0, 10.0, -5.0), 0.01);
}

#[test]
fn kin_rotary_delta_fixture_draws_the_rectangle() {
    assert_rectangle("kin_rotary_delta", "kin_rotary_delta.sbrec.zst", (10.0, 8.0, 5.0), 0.02);
}

#[test]
fn kin_morgan_fixture_draws_the_rectangle() {
    assert_rectangle("kin_morgan", "kin_morgan.sbrec.zst", (10.0, 8.0, 5.0), 0.04);
}

#[test]
fn kin_corexz_fixture_draws_the_rectangle() {
    assert_rectangle("kin_corexz", "kin_corexz.sbrec.zst", (5.0, 4.0, 3.0), 0.02);
}

#[test]
fn kin_five_axis_fixture_returns_to_the_start() {
    let Replayed { range, end, matched, error, golden, .. } =
        replay_fixture("mill_5axis_trunnion", "kin_five_axis.sbrec.zst");
    // The programmed extents of X, Y, Z, A and C (`kin_live.rs`: C reaches 30 + 20 degrees), within a motor step.
    let programmed = [(0.0, 6.0), (-3.0, 4.0), (-1.0, 0.0), (0.0, 15.0), (0.0, 50.0)];
    assert_eq!(range.len(), programmed.len());
    for ((low, high), (want_low, want_high)) in range.iter().zip(programmed) {
        assert!((low - want_low).abs() <= 0.02 && (high - want_high).abs() <= 0.02, "{range:?}");
    }
    assert!(matched && error <= 0.01, "the firmware's full state matches the model ({error})");
    assert!(end.iter().all(|v| v.abs() <= 0.02), "{end:?}");
    assert_golden("kin_five_axis", &golden);
}
