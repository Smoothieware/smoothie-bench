//! Tests of the flow control decisions.
use super::*;

#[test]
fn pace_settings_change_the_windows_and_lag_marks_and_refuse_nonsense() {
    use bench_types::resolution::FlowSettingsPatch;
    let base = FlowConfig::default();
    let patch = FlowSettingsPatch {
        window_us: Some(2000),
        probe_window_us: Some(100),
        is_auto_resume: Some(false),
        lag_engage_us: Some(300_000),
        lag_release_us: Some(120_000),
    };
    let cfg = apply_pace_patch(base, &patch).unwrap();
    assert_eq!((cfg.window_nominal_us, cfg.window_min_us, cfg.probe_window_us), (2000, 500, 100));
    assert!(!cfg.resume_automatically);
    assert!((cfg.lag_throttle_ms - 300.0).abs() < 1e-9 && (cfg.lag_release_ms - 120.0).abs() < 1e-9);
    let refused = |patch| apply_pace_patch(base, &patch).is_err();
    assert!(refused(FlowSettingsPatch { window_us: Some(10), ..FlowSettingsPatch::default() }));
    assert!(refused(FlowSettingsPatch { probe_window_us: Some(5000), ..FlowSettingsPatch::default() }));
    assert!(refused(FlowSettingsPatch { lag_release_us: Some(300_000), ..FlowSettingsPatch::default() }));
    assert!(refused(FlowSettingsPatch { lag_engage_us: Some(600_000), ..FlowSettingsPatch::default() }));
}

#[test]
fn held_time_distinguishes_overlapping_wall_clock_causes() {
    let mut controller = FlowControl::new(FlowConfig::default());
    controller.on_sample(&LoadSample::default(), 0, 0);
    controller.on_sample(&LoadSample { user_paused: true, ..LoadSample::default() }, 100, 0);
    controller.on_sample(
        &LoadSample { user_paused: true, compatibility_blocked: true, ..LoadSample::default() },
        300,
        0,
    );
    assert_eq!(
        controller.held_totals(401).into_iter().collect::<BTreeMap<_, _>>(),
        BTreeMap::from([(FlowCause::UserPause, 301), (FlowCause::CompatibilityBlocked, 101)]),
    );
    controller.on_sample(&LoadSample { compatibility_blocked: true, ..LoadSample::default() }, 500, 0);
    controller.on_sample(&LoadSample::default(), 700, 0);
    assert_eq!(
        controller.held_totals(1200).into_iter().collect::<BTreeMap<_, _>>(),
        BTreeMap::from([(FlowCause::UserPause, 400), (FlowCause::CompatibilityBlocked, 400)]),
    );
}
