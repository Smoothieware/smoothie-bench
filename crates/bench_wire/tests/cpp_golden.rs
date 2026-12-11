//! C++ compatibility: the firmware's own `bench_wire.h` writes one packet per record kind (compiled here with the
//! system `g++`, which the ni-build job runs on ni-vm); the bytes must equal what the Rust codec produces and the
//! committed `fixtures/wire/*.bin`. With `--nocapture` the test prints `GOLDEN <name> <hex>` lines for refreshing them.
use bench_wire::body::{HelloBody, PaceReport};
use bench_wire::bytes::{put16, put32, put64, put_svarint};
use bench_wire::state::{decode_state, encode_state, AxisTotals, ChannelState, FullState, PwmState};
use bench_wire::{parse_records, put_record, record_kind, ROUTE_BENCH, ROUTE_LOG};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn state() -> FullState {
    let mut pins = [0u8; 22];
    pins[0] = 0x05;
    FullState {
        axes: vec![
            AxisTotals { axis: 0, position: 100, up: 150, down: 50 },
            AxisTotals { axis: 1, position: -20, up: 0, down: 20 },
        ],
        pins,
        channels: vec![ChannelState { centi: 2500, heater: 1 }],
        pwm: vec![PwmState { channel: 0, duty: 32768, frequency: 1000 }],
    }
}

/// (file name, kind, index, payload) — identical to `firmware/tests/bench_wire_golden.cpp`.
fn expected() -> Vec<(&'static str, u8, u8, Vec<u8>)> {
    let mut temp = Vec::new();
    put32(&mut temp, 2500);
    let mut diff = Vec::new();
    put16(&mut diff, 0b101);
    put_svarint(&mut diff, 5);
    put_svarint(&mut diff, -3);
    let body = encode_state(&state(), 2);
    let mut state_payload = Vec::new();
    put16(&mut state_payload, body.len() as u16);
    state_payload.extend_from_slice(&body);
    let mut dropped = Vec::new();
    put32(&mut dropped, 3);
    let mut pace = Vec::new();
    put64(&mut pace, 5_000_000);
    pace.push(1);
    put32(&mut pace, 12);
    let mut hello = Vec::new();
    put16(&mut hello, 2);
    put32(&mut hello, 7);
    put64(&mut hello, 123_456);
    put32(&mut hello, 65_536);
    hello.push(9);
    hello.extend_from_slice(b"build-xyz");
    vec![
        ("step", record_kind::STEP, 0, vec![1]),
        ("pin", record_kind::PIN, 7, vec![1]),
        ("temp", record_kind::TEMP, 1, temp),
        ("diff", record_kind::DIFF, 0, diff),
        ("state", record_kind::STATE, 0, state_payload),
        ("dropped", record_kind::DROPPED, 0, dropped),
        ("declare", record_kind::DECLARE, 0, b"R\nA x alpha PA0 PA1 0 80\n".to_vec()),
        ("duty", record_kind::DUTY, 2, vec![0, 0x00, 0x80, 0xe8, 0x03, 0]),
        ("tool", record_kind::TOOL, 0, vec![3, 1]),
        ("input", record_kind::INPUT, 5, vec![2]),
        ("pace", record_kind::PACE, 0, pace),
        ("hello", record_kind::HELLO, 0, hello),
    ]
}

fn rust_packet(kind: u8, index: u8, payload: &[u8]) -> Vec<u8> {
    let mut batch = Vec::new();
    put_record(&mut batch, kind, index, ROUTE_BENCH | ROUTE_LOG, 1_234_500 + u64::from(kind), payload);
    batch
}

#[test]
fn rust_codec_matches_the_firmware_header_and_committed_golden_files() {
    let out = std::env::temp_dir().join(format!("sb-golden-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let binary = out.join("bench-wire-golden");
    let source = root().join("firmware/tests/bench_wire_golden.cpp");
    let include = root().join("firmware/host");
    let compile = Command::new("g++")
        .args(["-std=c++17", "-Wall", "-Wextra", "-Werror", "-I"])
        .arg(&include)
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("g++ must be installed (it runs on ni-vm inside the ni-build job)");
    assert!(compile.status.success(), "compile: {}", String::from_utf8_lossy(&compile.stderr));
    let run = Command::new(&binary).arg(&out).output().unwrap();
    assert!(run.status.success(), "run: {}", String::from_utf8_lossy(&run.stderr));
    for (name, kind, index, payload) in expected() {
        let cpp = std::fs::read(out.join(format!("{name}.bin"))).unwrap();
        let hex: String = cpp.iter().fold(String::new(), |mut acc, b| {
            let _ = write!(acc, "{b:02x}");
            acc
        });
        println!("GOLDEN {name} {hex}");
        assert_eq!(cpp, rust_packet(kind, index, &payload), "{name}: Rust bytes differ from the C++ bytes");
        let records = parse_records(&cpp).unwrap_or_else(|| panic!("{name}: does not parse"));
        assert_eq!(records.len(), 1, "{name}");
        let record = &records[0];
        assert_eq!(
            (record.kind, record.index, record.route),
            (kind, index, ROUTE_BENCH | ROUTE_LOG),
            "{name}"
        );
        assert_eq!(record.time_us, 1_234_500 + u64::from(kind), "{name}");
        assert_eq!(record.payload, payload, "{name}");
        let committed = root().join("fixtures/wire").join(format!("{name}.bin"));
        if committed.exists() {
            assert_eq!(std::fs::read(&committed).unwrap(), cpp, "{name}: committed golden file differs");
        }
        match name {
            "state" => assert_eq!(decode_state(&record.payload[2..], 2), Some(state()), "state fields"),
            "hello" => {
                let hello = HelloBody::parse(&record.payload).unwrap();
                assert_eq!((hello.format, hello.generation, hello.boot_sim_time_us), (2, 7, 123_456));
                assert_eq!((hello.ring_capacity, hello.build_id.as_str()), (65_536, "build-xyz"));
            }
            "pace" => {
                let report = PaceReport::parse(&record.payload).unwrap();
                assert_eq!((report.limit_us, report.held, report.ring_occupancy), (5_000_000, true, 12));
            }
            _ => {}
        }
    }
    let _ = std::fs::remove_dir_all(&out);
}
