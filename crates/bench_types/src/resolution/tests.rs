//! Unit tests of the resolution contracts.
use super::*;

#[test]
fn default_policy_is_valid_and_bad_values_are_all_reported() {
    assert!(ResolutionPolicy::default().validate().is_empty());
    let bad = ResolutionPolicy {
        full_pitch_mm: 2.0,
        k_max: 3,
        background_level: 4,
        memory_budget_mb: 10,
        hysteresis_levels: 3.0,
        ..ResolutionPolicy::default()
    };
    let codes: Vec<String> = bad.validate().into_iter().map(|p| p.code).collect();
    for code in ["RES_POLICY_PITCH", "RES_POLICY_BACKGROUND", "RES_POLICY_BUDGET", "RES_POLICY_HYSTERESIS"] {
        assert!(codes.iter().any(|c| c == code), "{code} missing from {codes:?}");
    }
    assert!(BenchSettings::default().validate().is_empty());
}

#[test]
fn json_shapes_match_plan_12_appendix_b() {
    let flow = FlowState {
        state: FlowStateKind::Held,
        primary: Some(FlowCause::SimulationLag),
        others: vec![FlowCause::QueueHighWater],
        window_us: 0,
    };
    let json = serde_json::to_value(&flow).expect("json");
    assert_eq!(json["state"], "held");
    assert_eq!(json["primary"], "simulation_lag");
    let text = r#"{ "client_id": "ui-7f3a", "seq": 412, "frame": "machine", "viewport_px": { "width": 1600, "height": 900 },
        "camera": { "kind": "perspective", "position": [120.0, -180.0, 140.0], "target": [60.0, 50.0, 0.0], "up": [0, 0, 1], "fov_y_deg": 45.0 },
        "focus_point": [60.0, 50.0, 2.0] }"#;
    let hint: ViewHint = serde_json::from_str(text).expect("hint");
    assert!(hint.check().is_ok());
    let mut bad = hint.clone();
    bad.viewport_px.height = 0;
    assert!(bad.check().is_err());
    let back: ViewHint = serde_json::from_value(serde_json::to_value(&hint).expect("v")).expect("back");
    assert_eq!(back, hint);
    let command = ResolutionCommand::Pin {
        pin_id: "pin_1".into(),
        request: PinRequest { min: [0.0; 3], max: [1.0; 3], level: 0 },
    };
    let text = serde_json::to_string(&command).expect("json");
    assert_eq!(serde_json::from_str::<ResolutionCommand>(&text).expect("back"), command);
}

#[test]
fn stats_and_flow_cross_postcard() {
    let stats = ResolutionStats {
        workpiece_id: "wp".into(),
        level_histogram: [("0".to_owned(), 3), ("4".to_owned(), 10)].into_iter().collect(),
        flow: FlowStatus {
            flow: FlowState {
                state: FlowStateKind::Throttled,
                primary: Some(FlowCause::SimulationLag),
                others: vec![],
                window_us: 500,
            },
            ..FlowStatus::default()
        },
        ..ResolutionStats::default()
    };
    let bytes = postcard::to_allocvec(&stats).expect("encode");
    assert_eq!(postcard::from_bytes::<ResolutionStats>(&bytes).expect("decode"), stats);
}

#[test]
fn cause_priority_is_spec_order() {
    assert_eq!(FlowCause::UserPause.rank(), 0);
    assert_eq!(FlowCause::QueueHighWater.rank(), 7);
    assert!(FlowCause::SimulationLag.is_load());
    assert!(!FlowCause::UserPause.is_load());
}
