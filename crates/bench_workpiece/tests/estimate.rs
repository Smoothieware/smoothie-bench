//! Memory estimator accuracy (plan 12 AR-13): `estimate_workpiece_bytes` of the cells as they are is within
//! 20 % of the bytes the tiles really hold, over three fixtures (untouched block, two slots, a faced pocket).
mod common;

use bench_workpiece::resolution::budget::estimate_workpiece_bytes;
use bench_workpiece::TriDexelWorkpiece;
use common::{apply, block, cut, flat};
use glam::DVec3;

const PITCH: f64 = 0.1;

/// Prints one result line and returns the estimate over the measured bytes.
fn ratio(name: &str, wp: &TriDexelWorkpiece) -> f64 {
    let cells = wp.cell_measures();
    let levels: Vec<i8> = cells.iter().map(|c| c.level).collect();
    let estimate = estimate_workpiece_bytes(&cells, &levels);
    let measured = wp.stats().memory_bytes;
    #[allow(clippy::cast_precision_loss)]
    let ratio = estimate as f64 / measured.max(1) as f64;
    println!(
        r#"{{"type":"result","fixture":"{name}","estimate_bytes":{estimate},"measured_bytes":{measured},"ratio":{ratio:.3}}}"#
    );
    ratio
}

#[test]
fn the_estimate_is_within_20_percent_of_the_measured_size() {
    let size = DVec3::new(40.0, 40.0, 20.0);
    let untouched = block("untouched", size, PITCH);
    let mut ratios = vec![("untouched", ratio("untouched", &untouched))];

    let mut slots = block("slots", size, PITCH);
    let tool = flat(4.0);
    apply(&mut slots, &cut(&tool, DVec3::new(-5.0, 10.0, 15.0), DVec3::new(45.0, 10.0, 15.0), PITCH));
    apply(&mut slots, &cut(&tool, DVec3::new(-5.0, 30.0, 12.0), DVec3::new(45.0, 30.0, 12.0), PITCH));
    ratios.push(("slots", ratio("slots", &slots)));

    let mut pocket = block("pocket", size, PITCH);
    let face = flat(6.0);
    let mut y = -2.0;
    while y <= 42.0 {
        apply(&mut pocket, &cut(&face, DVec3::new(-5.0, y, 19.0), DVec3::new(45.0, y, 19.0), PITCH));
        y += 4.5;
    }
    let mut x = 10.0;
    while x <= 30.0 {
        apply(&mut pocket, &cut(&tool, DVec3::new(x, 10.0, 14.0), DVec3::new(x, 30.0, 14.0), PITCH));
        x += 3.0;
    }
    ratios.push(("pocket", ratio("pocket", &pocket)));
    for (name, r) in ratios {
        assert!((0.8..=1.2).contains(&r), "{name}: estimate over measured is {r:.3}");
    }
}
