//! Camera definition compatibility and generated wire tags.

use bench_config::definition::CameraDefinition;
use serde_json::json;

#[test]
fn camera_definitions_round_trip_legacy_and_calibrated_models() {
    let legacy: CameraDefinition = serde_json::from_value(json!({
        "camera_id": "overview", "attached_to": "base", "width": 640, "height": 480,
        "fov_deg": 50.0, "offset": {"translation": [20.0, -30.0, 40.0]}
    }))
    .expect("legacy camera loads");
    let canonical = serde_json::to_value(legacy).expect("camera serializes");
    assert_eq!(canonical["id"], "overview");
    assert_eq!(canonical["mount"]["kind"], "link");
    assert_eq!(canonical["mount"]["offset"]["translation"], json!([20.0, -30.0, 40.0]));
    assert_eq!(canonical["lens"]["fov_vertical_deg"], 50.0);
    assert_eq!(canonical["image"]["width"], 640);

    let camera: CameraDefinition = serde_json::from_value(json!({
        "id": "tool_camera",
        "mount": {"kind": "tool_carrier", "offset_mm": [0.0, 10.0, 0.0], "rotation_deg": [0.0, 0.0, 90.0]},
        "lens": {
            "kind": "pinhole",
            "intrinsics": {"fx": 480.0, "fy": 500.0, "cx": 303.0, "cy": 245.0, "skew": 2.0},
            "distortion": {"k1": -0.07, "p1": 0.001}
        },
        "image": {"width": 640, "height": 480},
        "effects": [{"kind": "noise", "seed": 123, "read": 0.01}]
    }))
    .expect("calibrated camera loads");
    let canonical = serde_json::to_value(&camera).expect("camera serializes");
    assert_eq!(canonical["lens"]["near_mm"], 1.0);
    assert_eq!(canonical["image"]["msaa"], 1);
    assert_eq!(canonical["enabled"], true);
    let toml = toml::to_string(&camera).expect("camera encodes in TOML");
    assert_eq!(toml::from_str::<CameraDefinition>(&toml).unwrap(), camera);
}

#[test]
fn camera_type_tags_match_the_wire_representation() {
    use bench_config::definition::{CameraMount, Lens, SensorEffect};
    use ts_rs::TS;
    assert!(CameraMount::decl().contains("\"kind\": \"tool_carrier\""));
    assert!(Lens::decl().contains("\"kind\": \"orthographic\""));
    assert!(SensorEffect::decl().contains("\"kind\": \"gaussian_blur\""));
}
