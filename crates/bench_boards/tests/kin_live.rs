//! Plan 03 steps 3.15, 3.16 and 3.19 item 1: one record fixture per further SmoothieV2 arm solution from the real
//! firmware, printed as `FIXTURE_SBREC_ZST <name> <hex>`. Each card is generated from its machine definition; the program
//! is relative to the power-on position (no homing; `must_be_homed = false`). Ignored by default (needs the real firmware); run with
//! `--ignored --nocapture --test-threads=1`.
mod live;

use bench_config::{parse_definition, MachineDefinition};
use bench_ingest::rawrec;
use bench_ingest::sbrec::{self, Meta};
use bench_wire::{put_record, record_kind, Record};
use live::{boot, card_root, counts, definition, finish, generated_card, last_state, run_until_quiet};
use std::fmt::Write as _;

/// A rectangle of `2 · x` by `2 · y` around the start, then `z` mm in Z; ends at the start in X and Y.
fn program(x: f64, y: f64, z: f64) -> Vec<String> {
    let mut p: Vec<String> = vec!["G21".into(), "G91".into()];
    for (dx, dy) in
        [(x, 0.0), (0.0, y), (-2.0 * x, 0.0), (0.0, -2.0 * y), (2.0 * x, 0.0), (0.0, y), (-x, 0.0)]
    {
        p.push(format!("G1 X{dx} Y{dy} F3000"));
    }
    p.extend([format!("G1 Z{z} F600"), "M400".into(), "M114".into()]);
    p
}

/// Boot records before `start` (`Hello`, declarations, last full state) then everything from `start` on,
/// without `Pace` records.
fn from_boot(log: &[Record], start: usize) -> Vec<Record> {
    let boot = |r: &&Record| r.kind == record_kind::HELLO || r.kind == record_kind::DECLARE;
    let mut out: Vec<Record> = log[..start].iter().filter(boot).cloned().collect();
    if let Some(state) = log[..start].iter().rev().find(|r| r.kind == record_kind::STATE) {
        out.push(state.clone());
    }
    out.extend(log[start..].iter().filter(|r| r.kind != record_kind::PACE).cloned());
    out
}

fn capture(name: &str, def: &MachineDefinition, program: &[String], salt: u64) {
    // The firmware refuses unhomed moves on deltas (`must_be_homed`); these captures do not home.
    let files = generated_card(def, &|config: String| {
        config.replace("[motion control]\n", "[motion control]\nmust_be_homed = false\n")
    });
    println!("{name} CONFIG {}", files[0].1);
    let mut b = boot(&card_root(name, &files), salt);
    let start = b.fleet.channels[0].log.len();
    let lines: Vec<&str> = program.iter().map(String::as_str).collect();
    let answers = b.fleet.ws_commands(0, &lines);
    run_until_quiet(&mut b, 120_000_000, 3_000_000);
    println!("{name} CONSOLE {answers:?}");
    let log = from_boot(&finish(b), start);
    println!("{name} STATE {:?}", last_state(&log).expect("a full state after the program"));
    assert_eq!(counts(&log)[usize::from(record_kind::DROPPED)], 0);
    assert!(counts(&log)[usize::from(record_kind::STEP)] > 100, "STEP records: the program moved");
    save_compressed(name, def, &log);
}

/// The log as a zstd-compressed recording under the 200 KB fixture limit.
fn save_compressed(name: &str, def: &MachineDefinition, log: &[Record]) {
    let mut raw = Vec::new();
    for r in log {
        let mut one = Vec::new();
        put_record(&mut one, r.kind, r.index, r.route, r.time_us, &r.payload);
        raw.extend_from_slice(&u32::try_from(one.len()).unwrap().to_le_bytes());
        raw.extend_from_slice(&one);
    }
    let meta = Meta {
        created: String::new(),
        bench_version: env!("CARGO_PKG_VERSION").into(),
        machine_id: def.machine_id.as_str().into(),
        note: format!("{name}: relative moves from the power-on position"),
        ..Default::default()
    };
    let recording = rawrec::convert(&raw, Vec::new(), &meta).expect("convert");
    sbrec::parse(&recording).expect("the converted recording parses");
    let compressed = sbrec::compress(&recording, 19).expect("zstd");
    println!("SIZES {name} raw {} zst {} counts {:?}", raw.len(), compressed.len(), counts(log));
    assert!(compressed.len() < 200 * 1024, "{} bytes exceeds the fixture limit", compressed.len());
    let hex = compressed.iter().fold(String::new(), |mut acc, b| {
        let _ = write!(acc, "{b:02x}");
        acc
    });
    println!("FIXTURE_SBREC_ZST {name} {hex}");
}

fn fixture_machine(text: &str) -> MachineDefinition {
    parse_definition(text).expect("fixture machine parses")
}

#[test]
#[ignore = "needs the real firmware"]
fn linear_delta_fixture() {
    capture("kin_linear_delta", &definition("delta_printer_r120"), &program(15.0, 10.0, -5.0), 0xde1);
}

#[test]
#[ignore = "needs the real firmware"]
fn rotary_delta_fixture() {
    let def = fixture_machine(include_str!("../../../fixtures/machines/kin_rotary_delta.toml"));
    capture("kin_rotary_delta", &def, &program(10.0, 8.0, 5.0), 0xde2);
}

#[test]
#[ignore = "needs the real firmware"]
fn morgan_fixture() {
    let def = fixture_machine(include_str!("../../../fixtures/machines/kin_morgan.toml"));
    capture("kin_morgan", &def, &program(10.0, 8.0, 5.0), 0x5ca);
}

#[test]
#[ignore = "needs the real firmware"]
fn corexz_fixture() {
    let def = fixture_machine(include_str!("../../../fixtures/machines/kin_corexz.toml"));
    capture("kin_corexz", &def, &program(5.0, 4.0, 3.0), 0xc02);
}

/// Plan 03 step 3.17: tilt to A15 C30, cut a pocket outline there, one move that changes X, Y, A and C together
/// (and back), then return to the start.
#[test]
#[ignore = "needs the real firmware"]
fn five_axis_tilted_pocket_fixture() {
    let program: Vec<String> = [
        "G21",
        "G91",
        "M3 S100",
        "G4 S3",
        "G1 A15 C30 F600",
        "G1 Z-1 F300",
        "G1 X6 F600",
        "G1 Y4",
        "G1 X-6",
        "G1 Y-4",
        "G1 X5 Y-3 A-5 C20 F600",
        "G1 X-5 Y3 A5 C-20",
        "G1 Z1 F300",
        "G1 A-15 C-30 F600",
        "M5",
        "M400",
        "M114",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    capture("kin_five_axis", &definition("mill_5axis_trunnion"), &program, 0x5a);
}
