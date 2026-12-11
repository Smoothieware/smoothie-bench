//! Tube, extruded and turned stock through the simulator's create path.
use bench_simulator::workpiece_host::WorkpieceHost;
use serde_json::{json, Value};

fn made(shape: &Value, rotation: [f64; 3]) -> (Vec<f64>, f64) {
    let request = json!({
        "id": "wp_main", "shape": shape, "pitch_mm": 0.1, "resolution_mode": "full", "rotation_deg": rotation,
    });
    let mut host = WorkpieceHost::default();
    host.create(&request.to_string()).unwrap();
    let workpiece = host.workpiece().unwrap();
    (workpiece.dims().extent.to_array().to_vec(), workpiece.volume().total_mm3)
}

#[test]
fn a_tube_an_extrusion_and_turned_stock_are_built() {
    let tube = json!({"kind": "tube", "outer_diameter_mm": 10.0, "inner_diameter_mm": 6.0, "length_mm": 5.0, "axis": "z"});
    let (_, volume) = made(&tube, [0.0; 3]);
    assert!((volume - std::f64::consts::PI * 16.0 * 5.0).abs() < 3.0, "{volume}");
    let wedge =
        json!({"kind": "extrusion", "points_mm": [[2.0, 3.0], [12.0, 3.0], [2.0, 9.0]], "height_mm": 4.0});
    let (_, volume) = made(&wedge, [0.0; 3]);
    assert!((volume - 120.0).abs() < 3.0, "{volume}");
    let block = json!({"kind": "box", "size_mm": [10.0, 4.0, 2.0]});
    let (extent, volume) = made(&block, [90.0, 0.0, 0.0]);
    assert!((extent[1] - 2.0).abs() < 0.11 && (extent[2] - 4.0).abs() < 0.11, "{extent:?}");
    assert!((volume - 80.0).abs() < 1e-3, "{volume}");
    let rod = json!({"kind": "cylinder", "diameter_mm": 6.0, "length_mm": 10.0, "axis": "z"});
    let (_, volume) = made(&rod, [0.0, 90.0, 0.0]);
    assert!((volume - std::f64::consts::PI * 9.0 * 10.0).abs() < 4.0, "{volume}");
}
