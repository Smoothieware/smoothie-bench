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

/// PG23: a hold cause is acted on by the very sample that first sees it, so the latency is the sampling
/// period of the control loop (`TICK_MS`) plus at most one loop turn, under the 150 ms gate.
#[test]
fn a_hold_cause_withholds_grants_on_the_sample_that_sees_it() {
    let mut controller = FlowControl::new(FlowConfig::default());
    controller.on_sample(&LoadSample::default(), 0, 0);
    assert_eq!(controller.state().state, FlowStateKind::Running);
    controller.on_sample(&LoadSample { compatibility_blocked: true, ..LoadSample::default() }, TICK_MS, 0);
    assert_eq!(controller.state().state, FlowStateKind::Held);
    const { assert!(TICK_MS < 150) };
}

/// PG23 for every hold cause: grants are withheld by the first sample whose cause is in force. The causes
/// that are debounced by design (queue 200 ms above the high mark, memory 2 s over budget) hold on the first
/// sample after their own persistence time, never later.
#[test]
fn every_hold_cause_withholds_grants_on_its_first_sample_in_force() {
    let cfg = FlowConfig::default();
    let idle = LoadSample::default();
    let immediate: [(&str, LoadSample); 5] = [
        ("user pause", LoadSample { user_paused: true, ..idle }),
        ("compatibility", LoadSample { compatibility_blocked: true, ..idle }),
        ("recovering", LoadSample { simulator_recovering: true, ..idle }),
        ("refinement backlog", LoadSample { critical_refine_late: true, ..idle }),
        ("lag", LoadSample { lag_ms: cfg.lag_hold_ms + 1.0, ..idle }),
    ];
    for (name, sample) in immediate {
        let mut controller = FlowControl::new(cfg);
        controller.on_sample(&idle, 0, 0);
        controller.on_sample(&sample, TICK_MS, 0);
        assert_eq!(controller.state().state, FlowStateKind::Held, "{name}");
    }
    let debounced: [(&str, LoadSample, u64); 2] = [
        ("queue", LoadSample { queue_fill: 0.9, ..idle }, 200),
        ("memory", LoadSample { over_budget: true, budget_ratio: 1.2, ..idle }, 2000),
    ];
    for (name, sample, persist_ms) in debounced {
        let mut controller = FlowControl::new(cfg);
        controller.on_sample(&idle, 0, 0);
        let mut held_at = None;
        for t in (0..=persist_ms + 2 * TICK_MS).step_by(TICK_MS as usize) {
            controller.on_sample(&sample, t, 0);
            if controller.state().state == FlowStateKind::Held {
                held_at = Some(t);
                break;
            }
        }
        let held_at = held_at.unwrap_or_else(|| panic!("{name} never held"));
        assert!(held_at <= persist_ms + TICK_MS, "{name} held at {held_at} ms, persistence {persist_ms} ms");
    }
}

#[test]
fn a_slow_probe_gets_longer_windows_for_the_same_travel() {
    let window = |probe_feed_um_s| {
        let mut controller = FlowControl::new(FlowConfig::default());
        let sample = LoadSample { probe_pending: true, probe_feed_um_s, ..LoadSample::default() };
        controller.on_sample(&sample, TICK_MS, 0);
        controller.state().window_us
    };
    assert_eq!(window(20_000), 50);
    assert_eq!(window(2_000), 500);
    assert_eq!(window(500), FlowConfig::default().window_nominal_us);
    assert_eq!(window(0), 50);
}
