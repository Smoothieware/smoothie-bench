//! The screen-space level table of plan 12 AR-22: 50 camera and box inputs with the server's raw and integer
//! levels (`resolution::view`), committed as `ui/src/test/data/screen_level_table.json`. The UI's port of the
//! function (`ui/src/three/tile_decimation.ts`) is tested against the same file, so client decimation and the
//! server planner agree.
//!
//! To regenerate after an intended change: `UPDATE_GOLDEN=1` writes the file when the test runs in the source
//! tree; a remote build cannot write into the tree, so run the ignored test `emit_level_table` there
//! (`-- --ignored --nocapture emit_level_table`) and copy the line after `level_table ` into the file.
use bench_types::resolution::{ViewCamera, ViewportPx};
use bench_workpiece::resolution::view::{level_of_raw, ViewState};
use bench_workpiece::types::Aabb;
use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// One row: the inputs and the expected outputs (`null` when the camera is degenerate or does not see the box).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Case {
    camera: ViewCamera,
    viewport_px: ViewportPx,
    min: [f64; 3],
    max: [f64; 3],
    full_pitch_mm: f64,
    target_pixels_per_cell: f64,
    raw: Option<f64>,
    level: Option<i8>,
}

fn table_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/test/data/screen_level_table.json")
}

/// A small deterministic generator (64-bit LCG), so the table never depends on a crate's RNG.
struct Lcg(u64);

impl Lcg {
    #[allow(clippy::cast_precision_loss)] // 53-bit values: exact in f64.
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1_u64 << 53) as f64
    }

    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        // Rounded to 1 µm so the JSON stays short and exact.
        ((lo + (hi - lo) * self.next()) * 1000.0).round() / 1000.0
    }
}

/// Equal JSON values, numbers within 1e-9.
fn close(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    use serde_json::Value;
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => match (x.as_f64(), y.as_f64()) {
            (Some(x), Some(y)) => (x - y).abs() <= 1e-9,
            _ => x == y,
        },
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| close(p, q)),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, p)| y.get(k).is_some_and(|q| close(p, q)))
        }
        _ => a == b,
    }
}

/// The outputs of the server functions for one input.
fn evaluate(case: &Case) -> (Option<f64>, Option<i8>) {
    let Some(view) = ViewState::new(&case.camera, case.viewport_px) else { return (None, None) };
    let bbox = Aabb { min: DVec3::from_array(case.min), max: DVec3::from_array(case.max) };
    match view.raw_level(&bbox, case.full_pitch_mm, case.target_pixels_per_cell) {
        Some((raw, _)) => (Some(raw), Some(level_of_raw(raw, 6))),
        None => (None, None),
    }
}

/// The 50 inputs: perspective and orthographic cameras near and far, boxes in and out of view, one degenerate
/// camera.
fn cases() -> Vec<Case> {
    let mut rng = Lcg(0x5EED_0022);
    let mut out = Vec::new();
    for n in 0..50 {
        let target = [rng.range(0.0, 300.0), rng.range(0.0, 300.0), rng.range(0.0, 50.0)];
        let distance = [2.0, 10.0, 40.0, 150.0, 600.0, 2500.0][n % 6];
        let dir = [rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(0.2, 1.0)];
        let norm = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        let position = [
            target[0] + dir[0] / norm * distance,
            target[1] + dir[1] / norm * distance,
            target[2] + dir[2] / norm * distance,
        ];
        let camera = match n {
            7 => ViewCamera::Perspective { position: target, target, up: [0.0, 0.0, 1.0], fov_y_deg: 45.0 },
            _ if n % 5 == 4 => ViewCamera::Orthographic {
                position,
                target,
                up: [0.0, 0.0, 1.0],
                height_mm: rng.range(5.0, 500.0),
            },
            _ => ViewCamera::Perspective {
                position,
                target,
                up: if n % 3 == 0 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] },
                fov_y_deg: rng.range(20.0, 75.0),
            },
        };
        // Mostly boxes around the target, some anywhere on the 300 x 300 mm table (often out of view).
        let centre = if n % 4 == 3 {
            [rng.range(0.0, 300.0), rng.range(0.0, 300.0), rng.range(0.0, 50.0)]
        } else {
            [target[0] + rng.range(-20.0, 20.0), target[1] + rng.range(-20.0, 20.0), target[2]]
        };
        let edge = [3.2, 6.4, 25.6, 51.2][n % 4];
        let case = Case {
            camera,
            viewport_px: ViewportPx {
                width: [1600, 1280, 800, 390][n % 4],
                height: [900, 800, 600, 844][n % 4],
            },
            min: [centre[0], centre[1], centre[2] - 5.0],
            max: [centre[0] + edge, centre[1] + edge, centre[2]],
            full_pitch_mm: [0.1, 0.05, 0.25, 0.02][n % 4],
            target_pixels_per_cell: [1.5, 0.75, 3.0, 6.0, 1.0][n % 5],
            raw: None,
            level: None,
        };
        let (raw, level) = evaluate(&case);
        out.push(Case { raw, level, ..case });
    }
    out
}

#[test]
fn level_table_matches_committed() {
    let expected = cases();
    let path = table_path();
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("table dir");
        std::fs::write(&path, serde_json::to_string_pretty(&expected).expect("json")).expect("table write");
        return;
    }
    let text =
        std::fs::read_to_string(&path).expect("the committed table (see the module doc to regenerate)");
    let committed: Vec<Case> = serde_json::from_str(&text).expect("table json");
    assert_eq!(committed.len(), 50, "50 rows");
    assert!(committed.iter().any(|c| c.raw.is_none()), "the table has unseen or degenerate rows");
    assert!(committed.iter().filter_map(|c| c.level).collect::<std::collections::BTreeSet<_>>().len() >= 4);
    for (row, (want, have)) in expected.iter().zip(&committed).enumerate() {
        // Inputs within 1e-9 mm: serde_json's default float parser may differ from the shortest printed form by
        // one unit in the last place (the UI's JSON parser is exact).
        let inputs = |c: &Case| serde_json::json!([c.camera, c.min, c.max]);
        assert!(close(&inputs(want), &inputs(have)), "row {row}: inputs changed, regenerate the table");
        let (raw, level) = evaluate(have);
        assert_eq!(level, have.level, "row {row}");
        match (raw, have.raw) {
            (Some(a), Some(b)) => assert!((a - b).abs() < 1e-12, "row {row}: {a} vs {b}"),
            (a, b) => assert_eq!(a, b, "row {row}"),
        }
    }
}

#[test]
#[ignore = "prints the table for a remote build; see the module doc"]
fn emit_level_table() {
    println!("level_table {}", serde_json::to_string(&cases()).expect("json"));
}
