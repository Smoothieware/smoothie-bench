//! Plan 00 milestone M3 fixture with the real firmware: the generated `mill_3axis_300` card runs a face-mill and
//! pocket program (relative moves from the power-on position, 6 mm flat end mill) and the record stream is
//! printed as a zstd-compressed `.sbrec` (`FIXTURE_SBREC_ZST fw_face_pocket <hex>`) for
//! `fixtures/streams/fw_face_pocket.sbrec.zst`. Ignored by default (needs the real firmware); run with
//! `--ignored --nocapture`.
//!
//! Program, in G-code coordinates relative to the start (all moves `G91`):
//! - spindle on (`M3 S100`, full duty), 3 s dwell for spin-up;
//! - face 0.5 mm below a stock top placed 1 mm under the start: four rows along X from -4 to 16 at
//!   Y = -5, -1, 3, 7, Z = -1.5;
//! - pocket 2 mm deeper: plunge at (4, -2) to Z = -3.5, one lap of the square (4..8, -2..2);
//! - retract, spindle off, back to the start.
//!
//! With a 12 x 12 x 5 mm stock from (0, -6, -6) to (12, 6, -1) the analytic removal is the faced layer
//! (12 x 12 x 0.5 = 72 mm³) plus the pocket, the square swept by the 3 mm radius disc
//! (16 + 16 x 3 + 9 pi = 92.274 mm²) times 2 mm: 256.549 mm³ in total.
mod live;

use bench_ingest::rawrec;
use bench_ingest::sbrec::{self, Meta};
use bench_wire::{put_record, record_kind, Record};
use live::{boot, card_root, counts, definition, finish, generated_card, last_state, run_until_quiet};
use std::fmt::Write as _;

/// The program's lines, in order.
pub const PROGRAM: &[&str] = &[
    "G21",
    "G91",
    "M3 S100",
    "G4 S3",
    "G0 X-4 Y-5",
    "G1 Z-1.5 F300",
    "G1 X20 F600",
    "G1 Y4",
    "G1 X-20",
    "G1 Y4",
    "G1 X20",
    "G1 Y4",
    "G1 X-20",
    "G0 Z1.5",
    "G0 X8 Y-9",
    "G1 Z-3.5 F100",
    "G1 X4 F300",
    "G1 Y4",
    "G1 X-4",
    "G1 Y-4",
    "G0 Z3.5",
    "M5",
    "G0 X-4 Y2",
    "M400",
];

/// Boot records before `start` (`Hello`, declarations, last full state) then everything from `start` on,
/// without `Pace` records.
fn from_boot(log: &[Record], start: usize) -> Vec<Record> {
    let mut out: Vec<Record> = log[..start]
        .iter()
        .filter(|r| r.kind == record_kind::HELLO || r.kind == record_kind::DECLARE)
        .cloned()
        .collect();
    if let Some(state) = log[..start].iter().rev().find(|r| r.kind == record_kind::STATE) {
        out.push(state.clone());
    }
    out.extend(log[start..].iter().filter(|r| r.kind != record_kind::PACE).cloned());
    out
}

#[test]
#[ignore = "needs the real firmware"]
fn face_pocket_fixture() {
    let def = definition("mill_3axis_300");
    let files = generated_card(&def, &|c: String| c);
    let root = card_root("gen-face-pocket", &files);
    let mut b = boot(&root, 0xface);
    let start = b.fleet.channels[0].log.len();
    let answers = b.fleet.ws_commands(0, PROGRAM);
    run_until_quiet(&mut b, 120_000_000, 3_000_000);
    println!("FACE POCKET CONSOLE {answers:?}");
    let log = finish(b);
    let program = from_boot(&log, start);
    let state = last_state(&program).expect("a full state after the program");
    // Back at the start: every axis moved out and back by the same number of steps.
    for axis in state.axes.iter().filter(|a| a.axis < 3) {
        assert_eq!(axis.up, axis.down, "axis {} returns to the start: {state:?}", axis.axis);
        assert!(axis.up > 0, "axis {} moved: {state:?}", axis.axis);
    }
    // X: 4 + 4 x 20 + 8 + 4 + 4 + 4 = 104 mm of travel = 41600 steps at 400 steps/mm.
    let x = state.axes.iter().find(|a| a.axis == 0).expect("X");
    assert_eq!(x.up + x.down, 41_600, "X travel: {state:?}");
    assert_eq!(counts(&program)[usize::from(record_kind::DROPPED)], 0);

    let mut raw = Vec::new();
    for r in &program {
        let mut one = Vec::new();
        put_record(&mut one, r.kind, r.index, r.route, r.time_us, &r.payload);
        raw.extend_from_slice(&u32::try_from(one.len()).unwrap().to_le_bytes());
        raw.extend_from_slice(&one);
    }
    let meta = Meta {
        created: String::new(),
        bench_version: env!("CARGO_PKG_VERSION").into(),
        machine_id: "mill_3axis_300".into(),
        note: "fw_face_pocket: face 0.5 mm + square pocket 2 mm, 6 mm flat end mill".into(),
        ..Default::default()
    };
    let recording = rawrec::convert(&raw, Vec::new(), &meta).expect("convert");
    sbrec::parse(&recording).expect("the converted recording parses");
    let compressed = sbrec::compress(&recording, 19).expect("zstd");
    println!(
        "SIZES raw {} sbrec {} zst {} records {} counts {:?}",
        raw.len(),
        recording.len(),
        compressed.len(),
        program.len(),
        counts(&program)
    );
    assert!(compressed.len() < 200 * 1024, "{} bytes exceeds the 200 KB fixture limit", compressed.len());
    let hex = compressed.iter().fold(String::new(), |mut acc, b| {
        let _ = write!(acc, "{b:02x}");
        acc
    });
    println!("FIXTURE_SBREC_ZST fw_face_pocket {hex}");
}
