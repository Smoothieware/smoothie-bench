//! I9 soak (plan 12 AR-27): 30 simulated minutes of a random camera walk and random pins over a 300 x 300 x 50
//! stock with a 256 MB budget. The resident memory never exceeds the budget plus slack, the refinement queue
//! stays bounded, and the run prints its peak memory and counts (one JSON line, for the verification report).
use bench_simulator::resolution_host::ResolutionHost;
use bench_types::resolution::{
    FlowStatus, PinRequest, ResolutionCommand, ResolutionMode, ResolutionPolicy, ViewCamera, ViewHint,
    ViewportPx,
};
use bench_types::{NullLogger, SimTime};
use bench_workpiece::ops::{InitialShape, WorkpieceConfig};
use bench_workpiece::types::MaterialId;
use bench_workpiece::TriDexelWorkpiece;
use glam::DVec3;
use std::time::Duration;

/// A small deterministic PRNG (xorshift64*), so the walk is the same on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        #[allow(clippy::cast_precision_loss)]
        let unit = (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1_u64 << 53) as f64;
        unit
    }
}

#[test]
#[ignore = "soak: 30 simulated minutes, run on demand with --release"]
fn a_30_minute_random_walk_stays_within_the_budget() {
    const BUDGET_MB: u32 = 256;
    const TICK_MS: u64 = 500;
    const MINUTES: u64 = 30;
    let mut cfg = WorkpieceConfig::new(
        "soak",
        DVec3::ZERO,
        DVec3::new(300.0, 300.0, 50.0),
        0.1,
        InitialShape::Block { material: MaterialId(1) },
    );
    cfg.resolution_mode = ResolutionMode::Optimized;
    cfg.background_level = 4;
    let mut wp = TriDexelWorkpiece::create(cfg, 1).expect("workpiece");
    let policy =
        ResolutionPolicy { full_pitch_mm: 0.1, memory_budget_mb: BUDGET_MB, ..ResolutionPolicy::default() };
    let mut host = ResolutionHost::new(policy.clone(), 2);
    host.attach(Some(&wp), policy);
    let logger = NullLogger;
    let mut rng = Rng(0x5EED_1234_ABCD_0001);
    let (mut peak, mut peak_in_flight, mut over_ticks, mut pins) = (0_u64, 0_usize, 0_u64, 0_u32);
    let ticks = MINUTES * 60_000 / TICK_MS;
    for tick in 0..ticks {
        let now = (tick + 1) * TICK_MS;
        // The camera moves every second: a random target on the stock, seen from 60 to 600 mm away.
        if tick % 2 == 0 {
            let target = [rng.next() * 300.0, rng.next() * 300.0, 50.0];
            let distance = 60.0 + rng.next() * 540.0;
            let hint = ViewHint {
                client_id: "soak".into(),
                camera: ViewCamera::Perspective {
                    position: [target[0], target[1] - distance * 0.5, 50.0 + distance],
                    target,
                    up: [0.0, 0.0, 1.0],
                    fov_y_deg: 45.0,
                },
                viewport_px: ViewportPx { width: 1600, height: 900 },
                frame: "part".into(),
                focus_point: None,
                seq: tick,
            };
            host.command(&ResolutionCommand::ViewHint { hint }, Some(&mut wp), now, SimTime(0))
                .expect("hint");
        }
        // A random pin of one 20 mm box every minute, removed a minute later.
        if tick % 120 == 0 {
            if pins > 0 {
                let id = format!("pin{}", pins - 1);
                host.command(&ResolutionCommand::Unpin { pin_id: id }, Some(&mut wp), now, SimTime(0))
                    .expect("unpin");
            }
            let (x, y) = (rng.next() * 280.0, rng.next() * 280.0);
            let request = PinRequest { min: [x, y, 30.0], max: [x + 20.0, y + 20.0, 50.0], level: 1 };
            let pin_id = format!("pin{pins}");
            host.command(&ResolutionCommand::Pin { pin_id, request }, Some(&mut wp), now, SimTime(0))
                .expect("pin");
            pins += 1;
        }
        let out = host.tick(&mut wp, now, SimTime(0), &logger);
        over_ticks += u64::from(out.over_budget);
        let stats = host.stats(&wp, "soak", FlowStatus::default(), Vec::new(), now, 0);
        peak = peak.max(stats.memory_bytes);
        peak_in_flight = peak_in_flight.max(host.in_flight());
        std::thread::sleep(Duration::from_micros(300));
    }
    let stats = host.stats(&wp, "soak", FlowStatus::default(), Vec::new(), ticks * TICK_MS, 0);
    println!(
        r#"{{"type":"result","test":"resolution_soak","simulated_minutes":{MINUTES},"peak_memory_bytes":{peak},"budget_bytes":{},"over_budget_ticks":{over_ticks},"peak_in_flight":{peak_in_flight},"refined":{},"stale":{},"failed":{},"pins":{pins}}}"#,
        u64::from(BUDGET_MB) * 1_000_000,
        stats.refine_counts[0],
        stats.refine_counts[1],
        stats.refine_counts[2],
    );
    // Slack: one refinement per worker may land after the plan that fit (two cells of about 4 MB each).
    let slack = 16_000_000;
    assert!(peak <= u64::from(BUDGET_MB) * 1_000_000 + slack, "peak {peak} bytes over the budget plus slack");
    assert!(peak_in_flight <= 16, "the refinement queue stays bounded: {peak_in_flight}");
    assert_eq!(stats.refine_counts[2], 0, "no refinement failed");
    assert!(stats.refine_counts[0] > 0, "the walk refined cells");
}
