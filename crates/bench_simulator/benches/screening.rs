//! Screening overhead bench (plan 12 AR-12 acceptance: "screening overhead under 5% of segment processing").
//!
//! The worst case for level-independent safety checks: the real-firmware face-and-pocket program replayed in
//! Optimized mode while the stock cell stays coarse (no resolution-manager tick, so every collision check in
//! the stock confirms at level 0 through the confirmation cache). Two stock placements: the M3 one (top 1 mm
//! under the start tip) and the raised one of the I6 test (top 0.5 mm above it, a rapid through material).
//!
//! `screening_overhead_<placement>` = time in the coarse-cell confirmation path divided by the rest of the
//! replay (segment processing: machine model, segmentation, mill process and edits), gate 0.05. It is a ratio
//! of two times measured in the same run, so it is gated on any host; absolute times print as `info` lines
//! next to the Full-mode replay of the same placement. One JSONL line per figure; exit 1 on a failed gate.
#![allow(missing_docs)]
#[path = "../tests/support/mill_replay.rs"]
mod mill_replay;

use bench_workpiece::engine::SCREENING;
use std::sync::atomic::Ordering;

fn info(bench: &str, value: f64, unit: &str) {
    println!(r#"{{"type":"info","bench":"{bench}","value":{value:.4},"unit":"{unit}"}}"#);
}

#[allow(clippy::cast_precision_loss)]
fn main() {
    let events = mill_replay::events();
    let mut failed = false;
    for (placement, top) in [("m3_stock", -1.0), ("raised_stock", 0.5)] {
        let full = mill_replay::run(&events, "full", top, 4);
        info(&format!("replay_full_{placement}"), full.wall.as_secs_f64() * 1e3, "ms");
        let counters = |name: &str| match name {
            "checks" => SCREENING.checks.load(Ordering::Relaxed),
            "nanos" => SCREENING.nanos.load(Ordering::Relaxed),
            "hull_clears" => SCREENING.hull_clears.load(Ordering::Relaxed),
            "stale_clears" => SCREENING.stale_clears.load(Ordering::Relaxed),
            "updates" => SCREENING.updates.load(Ordering::Relaxed),
            "ceiling_clears" => SCREENING.ceiling_clears.load(Ordering::Relaxed),
            "ops_replayed" => SCREENING.ops_replayed.load(Ordering::Relaxed),
            _ => SCREENING.blocks_built.load(Ordering::Relaxed),
        };
        let names = [
            "checks",
            "nanos",
            "hull_clears",
            "stale_clears",
            "updates",
            "ceiling_clears",
            "ops_replayed",
            "blocks_built",
        ];
        let before: Vec<u64> = names.iter().map(|n| counters(n)).collect();
        let result_hash = |warnings: &[(String, String)]| {
            warnings.iter().flat_map(|(c, m)| c.bytes().chain(m.bytes())).fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
                (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
            })
        };
        println!(
            r#"{{"type":"result_hash","bench":"full_{placement}","checksum":"{:016x}","warnings":{},"warnings_hash":"{:016x}"}}"#,
            full.checksum,
            full.warnings.len(),
            result_hash(&full.warnings)
        );
        let optimized = mill_replay::run(&events, "optimized", top, 4);
        println!(
            r#"{{"type":"result_hash","bench":"optimized_{placement}","checksum":"{:016x}","warnings":{},"warnings_hash":"{:016x}"}}"#,
            optimized.checksum,
            optimized.warnings.len(),
            result_hash(
                &optimized.warnings.iter().filter(|(code, _)| code != "MILL_REPORTS_BATCHED").cloned().collect::<Vec<_>>()
            )
        );
        let delta: Vec<u64> = names.iter().zip(&before).map(|(n, b)| counters(n) - b).collect();
        assert!(optimized.levels.0.iter().chain(&optimized.levels.1).all(|l| *l > 0), "cell stays coarse");
        // Optimized resolution may batch runs of collinear cuts and says so once (`MILL_REPORTS_BATCHED`).
        let without_note: Vec<_> =
            optimized.warnings.iter().filter(|(code, _)| code != "MILL_REPORTS_BATCHED").cloned().collect();
        assert_eq!(without_note, full.warnings, "{placement}: same warnings in both modes");
        let wall_ns = optimized.wall.as_nanos() as f64;
        let screening_ns = delta[1] as f64;
        info(&format!("replay_optimized_{placement}"), wall_ns / 1e6, "ms");
        info(&format!("screening_time_{placement}"), screening_ns / 1e6, "ms");
        for (name, value) in names.iter().zip(&delta) {
            if *name != "nanos" {
                info(&format!("screening_{name}_{placement}"), *value as f64, "count");
            }
        }
        let overhead = screening_ns / (wall_ns - screening_ns).max(1.0);
        let pass = overhead <= 0.05;
        failed |= !pass;
        println!(
            r#"{{"type":"result","bench":"screening_overhead_{placement}","value":{overhead:.4},"unit":"ratio","gate":0.05,"pass":{pass},"gated":true}}"#
        );
    }
    if failed {
        std::process::exit(1);
    }
}
