//! `record` / `replay` / `hash` subcommands on a recording written by the test (plan 02 step 2.11).
use bench_ingest::sbrec::{entry, Meta, Writer};
use bench_wire::bytes::{put16, put32, put64};
use bench_wire::state::{encode_state, AxisTotals, FullState};
use bench_wire::{put_record, record_kind as k};
use std::process::Command;

fn write_recording(name: &str, cut: Option<usize>) -> String {
    let dir = std::env::temp_dir().join(format!("sb-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let meta = Meta {
        created: "2026-11-22 10:00:00".into(),
        bench_version: "t".into(),
        machine_id: "m".into(),
        note: String::new(),
        ..Default::default()
    };
    let mut w = Writer::new(Vec::new(), &meta).unwrap();
    let mut hello = Vec::new();
    put16(&mut hello, 2);
    put32(&mut hello, 1);
    put64(&mut hello, 0);
    put32(&mut hello, 65536);
    hello.push(0);
    let mut a = Vec::new();
    put_record(&mut a, k::HELLO, 0, 1, 0, &hello);
    put_record(&mut a, k::DECLARE, 0, 1, 0, b"R\nA x alpha PA0 PA1 0 80\n");
    let mut steps = Vec::new();
    for i in 0..1600u64 {
        put_record(&mut steps, k::STEP, 0, 1, 100 + i * 10, &[1]);
    }
    let body = encode_state(
        &FullState {
            axes: vec![AxisTotals { axis: 0, position: 1600, up: 1600, down: 0 }],
            ..FullState::default()
        },
        2,
    );
    let mut p = Vec::new();
    put16(&mut p, body.len() as u16);
    p.extend_from_slice(&body);
    let mut st = Vec::new();
    put_record(&mut st, k::STATE, 0, 1, 20_000, &p);
    w.append(entry::GENERATION_START, 0, 1, 0, None, b"{}").unwrap();
    for pk in [&a, &steps, &st] {
        w.append(entry::FROM_FIRMWARE, 0, 1, 0, bench_ingest::sbrec::packet_time(pk), pk).unwrap();
    }
    let mut bytes = w.finish().unwrap();
    if let Some(c) = cut {
        bytes.truncate(bytes.len() - c);
    }
    std::fs::write(&path, bytes).unwrap();
    path.to_str().unwrap().to_string()
}

fn cli(args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_smoothie-bench-cli")).args(args).output().unwrap();
    (out.status.code().unwrap(), String::from_utf8(out.stdout).unwrap())
}

#[test]
fn replay_summary_counts_steps_and_keyframes() {
    let f = write_recording("a.sbrec", None);
    let (code, out) = cli(&["replay", &f, "--mode", "fast"]);
    assert_eq!(code, 0);
    let summary: serde_json::Value = serde_json::from_str(out.lines().last().unwrap()).unwrap();
    assert_eq!(summary["type"], "summary");
    assert_eq!(summary["steps_up_down_per_actuator"]["0"], serde_json::json!([1600, 0]));
    assert_eq!((summary["keyframes_verified"].as_u64(), summary["warnings"].as_u64()), (Some(1), Some(0)));
    let (_, hash) = cli(&["hash", &f]);
    assert_eq!(hash.trim(), summary["hash"].as_str().unwrap());
}

#[test]
fn inspect_log_and_exit_codes() {
    let f = write_recording("b.sbrec", None);
    let (code, out) = cli(&["record-inspect", &f]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(out.lines().next().unwrap()).unwrap();
    assert_eq!(
        (v["entries"].as_u64(), v["footer"].as_bool(), v["truncated"].as_bool()),
        (Some(4), Some(true), Some(false))
    );
    let (_, log) = cli(&["record-log", &f]);
    assert!(log.contains("step a0 +") && log.lines().count() > 1600);
    // a file cut inside its footer is still fully readable; one cut into the entries is reported with code 3
    let cut = write_recording("c.sbrec", Some(60));
    let (code, _) = cli(&["replay", &cut]);
    assert_eq!(code, 3);
    let (code, _) = cli(&["replay", "/nonexistent.sbrec"]);
    assert_eq!(code, 1);
    let (code, _) = cli(&["replay", &f, "--mode", "bogus"]);
    assert_eq!(code, 2);
}
