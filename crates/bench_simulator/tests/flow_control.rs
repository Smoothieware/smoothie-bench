//! Flow controller state machine (plan 12 AR-19, spec 12.11): each cause and transition, hysteresis, window
//! shrink and growth, priorities, the ring clamp, the Held rate limit, "Resume now" and its expiry, with a
//! fake clock (milliseconds passed in).
use bench_simulator::flow_control::{
    next_ceiling, suggestions, FlowConfig, FlowControl, GrantSink, LoadSample, RecordingGrantSink,
    MIN_HELD_MS, TICK_MS,
};
use bench_types::resolution::{FlowCause, FlowStateKind};

fn idle() -> LoadSample {
    LoadSample::default()
}

fn lag(ms: f64) -> LoadSample {
    LoadSample { lag_ms: ms, ..idle() }
}

/// Feeds `sample` every tick from `*now` for `ticks` ticks; returns the last state kind.
fn feed(flow: &mut FlowControl, sample: &LoadSample, now: &mut u64, ticks: u32) -> FlowStateKind {
    let mut kind = flow.state().state;
    for _ in 0..ticks {
        *now += TICK_MS;
        kind = flow.on_sample(sample, *now, *now).flow.state;
    }
    kind
}

#[test]
fn lag_throttles_then_holds_then_releases_through_throttled() {
    let mut flow = FlowControl::new(FlowConfig::default());
    let mut now = 0;
    assert_eq!(feed(&mut flow, &idle(), &mut now, 3), FlowStateKind::Running);
    assert_eq!(feed(&mut flow, &lag(300.0), &mut now, 1), FlowStateKind::Throttled);
    assert!(flow.state().window_us < 1000, "the window shrinks: {}", flow.state().window_us);
    assert_eq!(flow.state().primary, Some(FlowCause::SimulationLag));
    assert_eq!(feed(&mut flow, &lag(600.0), &mut now, 1), FlowStateKind::Held);
    assert_eq!(flow.state().window_us, 0, "no grant while Held");
    // Between release and hold marks: stays Held (hysteresis).
    assert_eq!(feed(&mut flow, &lag(200.0), &mut now, 5), FlowStateKind::Held);
    // Below the release mark: Throttled at the minimum window, then grows back to Running.
    assert_eq!(feed(&mut flow, &lag(50.0), &mut now, 1), FlowStateKind::Throttled);
    assert_eq!(flow.state().window_us, 250);
    let mut windows = vec![flow.state().window_us];
    let mut kind = FlowStateKind::Throttled;
    for _ in 0..20 {
        kind = feed(&mut flow, &idle(), &mut now, 1);
        windows.push(flow.state().window_us);
    }
    assert_eq!(kind, FlowStateKind::Running);
    assert!(windows.windows(2).all(|w| w[1] >= w[0]), "growth is monotone: {windows:?}");
    assert_eq!(flow.state().window_us, 1000);
}

#[test]
fn shrinking_below_the_minimum_window_holds() {
    let mut flow = FlowControl::new(FlowConfig::default());
    let mut now = 0;
    // 1000 -> 500 -> 250 -> 125 (< 250): Held.
    let kinds: Vec<FlowStateKind> = (0..3).map(|_| feed(&mut flow, &lag(300.0), &mut now, 1)).collect();
    assert_eq!(kinds, [FlowStateKind::Throttled, FlowStateKind::Throttled, FlowStateKind::Held]);
}

#[test]
fn no_flapping_on_a_sawtooth_load() {
    let mut flow = FlowControl::new(FlowConfig::default());
    let mut now = 0;
    let mut changes = 0;
    let mut last = flow.state().state;
    for k in 0..200 {
        // Sawtooth between 120 and 280 ms: crosses the throttle mark but never the release mark.
        let sample = lag(120.0 + f64::from(k % 9) * 20.0);
        let kind = feed(&mut flow, &sample, &mut now, 1);
        if kind != last {
            changes += 1;
            last = kind;
        }
    }
    assert!(changes <= 3, "{changes} state changes");
}

#[test]
fn queue_marks_need_200_ms() {
    let mut flow = FlowControl::new(FlowConfig::default());
    let full = LoadSample { queue_fill: 0.8, ..idle() };
    let mut now = 0;
    assert_eq!(flow.on_sample(&full, now, now).flow.state, FlowStateKind::Running, "not yet 200 ms");
    now += 100;
    assert_eq!(flow.on_sample(&full, now, now).flow.state, FlowStateKind::Running);
    now += 100;
    assert_eq!(flow.on_sample(&full, now, now).flow.state, FlowStateKind::Held);
    assert_eq!(flow.state().primary, Some(FlowCause::QueueHighWater));
}

#[test]
fn memory_budget_throttles_after_1_s_and_holds_after_2_s() {
    let mut flow = FlowControl::new(FlowConfig::default());
    let over = LoadSample { over_budget: true, budget_ratio: 1.2, ..idle() };
    let mut now = 0;
    assert_eq!(feed(&mut flow, &over, &mut now, 9), FlowStateKind::Running);
    assert_eq!(feed(&mut flow, &over, &mut now, 2), FlowStateKind::Throttled);
    assert_eq!(feed(&mut flow, &over, &mut now, 10), FlowStateKind::Held);
    assert_eq!(flow.state().primary, Some(FlowCause::MemoryBudget));
    let fitting = LoadSample { budget_ratio: 0.95, ..idle() };
    assert_eq!(feed(&mut flow, &fitting, &mut now, 3), FlowStateKind::Held, "not under 90 % yet");
    let under = LoadSample { budget_ratio: 0.5, ..idle() };
    assert_ne!(feed(&mut flow, &under, &mut now, 1), FlowStateKind::Held);
}

#[test]
fn user_pause_outranks_load_and_held_lasts_300_ms() {
    let mut flow = FlowControl::new(FlowConfig::default());
    let mut now = 0;
    let both = LoadSample { user_paused: true, lag_ms: 900.0, ..idle() };
    assert_eq!(feed(&mut flow, &both, &mut now, 1), FlowStateKind::Held);
    assert_eq!(flow.state().primary, Some(FlowCause::UserPause));
    assert_eq!(flow.state().others, vec![FlowCause::SimulationLag]);
    // A short pause: Held for at least 300 ms.
    let mut paused = FlowControl::new(FlowConfig::default());
    let start = 1000;
    paused.on_sample(&LoadSample { user_paused: true, ..idle() }, start, start);
    assert_eq!(paused.on_sample(&idle(), start + 100, start + 100).flow.state, FlowStateKind::Held);
    assert_ne!(
        paused.on_sample(&idle(), start + MIN_HELD_MS, start + MIN_HELD_MS).flow.state,
        FlowStateKind::Held
    );
}

#[test]
fn resume_now_lifts_load_causes_until_it_expires() {
    let cfg = FlowConfig { override_ms: 1000, ..FlowConfig::default() };
    let mut flow = FlowControl::new(cfg);
    let mut now = 0;
    assert_eq!(feed(&mut flow, &lag(900.0), &mut now, 1), FlowStateKind::Held);
    flow.force_resume(now);
    assert_ne!(feed(&mut flow, &lag(900.0), &mut now, 5), FlowStateKind::Held, "lifted");
    assert_eq!(feed(&mut flow, &lag(900.0), &mut now, 6), FlowStateKind::Held, "expired");
    // Resume now never lifts a user pause.
    flow.force_resume(now);
    let paused = LoadSample { user_paused: true, ..idle() };
    assert_eq!(feed(&mut flow, &paused, &mut now, 1), FlowStateKind::Held);
}

#[test]
fn without_resume_automatically_a_load_hold_waits_for_the_user() {
    let cfg = FlowConfig { resume_automatically: false, ..FlowConfig::default() };
    let mut flow = FlowControl::new(cfg);
    let mut now = 0;
    assert_eq!(feed(&mut flow, &lag(900.0), &mut now, 1), FlowStateKind::Held);
    assert_eq!(feed(&mut flow, &idle(), &mut now, 10), FlowStateKind::Held, "released, still waiting");
    flow.force_resume(now);
    assert_ne!(feed(&mut flow, &idle(), &mut now, 1), FlowStateKind::Held);
}

#[test]
fn repeated_holds_raise_the_rate_warning_and_ring_drops_halve_the_window() {
    let mut flow = FlowControl::new(FlowConfig::default());
    let mut now = 0;
    let mut raised = Vec::new();
    for _ in 0..12 {
        now += TICK_MS;
        raised.extend(flow.on_sample(&LoadSample { user_paused: true, ..idle() }, now, now).raised);
        now += MIN_HELD_MS;
        flow.on_sample(&idle(), now, now);
    }
    assert!(raised.contains(&"FLOW_HELD_REPEATED"), "{raised:?}");
    assert!(flow.held_entries_last_minute(now) > 10);
    let mut ring = FlowControl::new(FlowConfig::default());
    let decision = ring.on_sample(&LoadSample { dropped_records: 5, ..idle() }, 100, 100);
    assert!(decision.raised.contains(&"FLOW_RING_DROPPED"));
    assert_eq!(ring.window_max_us(), 500);
    assert_eq!(FlowConfig::ring_window_us(4096, 2.0, 0.5), Some(1024));
    let clamped = FlowControl::new(FlowConfig { window_max_us: Some(400), ..FlowConfig::default() });
    assert_eq!(clamped.state().window_us, 400);
    assert_eq!(flow.history().len(), 12, "one record per Held period");
}

#[test]
fn grants_follow_the_window_and_stop_while_held() {
    // I10 (Part A form): a ceiling never passes processed + target, nothing is granted at target 0, and the
    // Held transition is decided on the sample that sees the load (latency one tick, 100 ms < 150 ms).
    let mut sink = RecordingGrantSink::default();
    let mut flow = FlowControl::new(FlowConfig::default());
    let (mut processed, mut granted) = (0u64, 0u64);
    let mut now = 0;
    let mut held_at = None;
    for step in 0..40u64 {
        now += TICK_MS;
        let sample = if step >= 20 { lag(800.0) } else { idle() };
        let decision = flow.on_sample(&sample, now, now);
        if decision.flow.state == FlowStateKind::Held && held_at.is_none() {
            held_at = Some(now);
        }
        if let Some(ceiling) = next_ceiling(processed, granted, decision.flow.window_us) {
            assert!(ceiling <= processed + decision.flow.window_us);
            sink.grant("board0", ceiling).expect("grant");
            granted = ceiling;
        }
        processed = granted; // the board runs to its ceiling
    }
    let load_at = 21 * TICK_MS;
    assert_eq!(held_at, Some(load_at), "Held on the first loaded sample");
    let after: Vec<u64> = sink.grants.iter().map(|g| g.1).filter(|c| *c > granted).collect();
    assert!(after.is_empty());
    let last_before = sink.grants.last().map(|g| g.1).expect("grants");
    assert!(sink.grants.windows(2).all(|w| w[1].1 > w[0].1), "ceilings rise");
    assert_eq!(last_before, granted);
    assert_eq!(suggestions(Some(FlowCause::SimulationLag), true)[0], "switch_to_optimized");
    assert_eq!(suggestions(Some(FlowCause::UserPause), false), vec!["resume".to_owned()]);
}

#[test]
fn raising_the_nominal_window_is_not_reported_as_a_slowdown() {
    let mut flow = FlowControl::new(FlowConfig::default());
    let mut now = 0;
    assert_eq!(feed(&mut flow, &idle(), &mut now, 2), FlowStateKind::Running);
    flow.set_config(FlowConfig { window_nominal_us: 1_000_000, ..FlowConfig::default() });
    let mut window = flow.state().window_us;
    for _ in 0..60 {
        now += TICK_MS;
        let decision = flow.on_sample(&idle(), now, now);
        assert_eq!(decision.flow.state, FlowStateKind::Running);
        assert!(decision.raised.is_empty(), "no warning: {:?}", decision.raised);
        assert!(decision.flow.window_us >= window, "the window never shrinks");
        window = decision.flow.window_us;
    }
    assert_eq!(window, 1_000_000);
}

#[test]
fn a_throttled_window_stays_small_when_settings_change() {
    let mut flow = FlowControl::new(FlowConfig::default());
    let mut now = 0;
    assert_eq!(feed(&mut flow, &lag(300.0), &mut now, 1), FlowStateKind::Throttled);
    let shrunk = flow.state().window_us;
    flow.set_config(FlowConfig { window_nominal_us: 1_000_000, ..FlowConfig::default() });
    assert_eq!(feed(&mut flow, &lag(300.0), &mut now, 0), FlowStateKind::Throttled);
    assert!(flow.state().window_us <= shrunk);
}
