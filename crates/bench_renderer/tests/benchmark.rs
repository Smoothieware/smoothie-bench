//! Software adapter timing gates through the production renderer child and socket transport.
use std::path::Path;

#[test]
#[ignore = "needs Mesa lavapipe and an isolated eight-core benchmark window"]
fn camera_renderer_meets_software_render_time_budgets() {
    let binary = Path::new(env!("CARGO_BIN_EXE_smoothie-bench-render"));
    let measurements = bench_cli::render_benchmark::run(binary, "software", 100).unwrap();
    assert_eq!(measurements.len(), 3);
    for (measurement, limit_ms) in measurements.iter().zip([120.0, 450.0, 1_400.0]) {
        assert!(measurement.p95_ms <= limit_ms, "render p95 {measurement:?} exceeds {limit_ms} ms");
    }
}
